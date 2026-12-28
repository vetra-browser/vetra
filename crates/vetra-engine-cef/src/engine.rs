use crate::app::{
    PumpWakeSlot, new_app, new_browser_process_handler, notify_pump_schedule_cef,
    notify_pump_wake_host, notify_pump_wake_ui,
};
use crate::handlers;
use crate::handlers::navigation::{new_visitor, split_navigation_history};
use crate::state::{
    EngineOp, SharedState, TAB_SWITCH_HIDE_GRACE, host_should_hold_win32_focus,
    plan_window_visibility_sync, queue_ensure_tab_loaded_for, queue_stop_load,
    should_defer_unload_close,
};
use crate::win32::{
    HostFocusSnapshot, browser_child_hwnd_usize, configure_child_window_style,
    current_active_registered_host_hwnd, evacuate_focus_from_hwnd,
    evacuate_focus_from_inactive_browser, focus_parent_window, hide_browser_window, hide_hwnd,
    is_browser_window_self_visible, is_hwnd_self_visible, keep_browser_window_underneath,
    keep_hwnd_underneath, reconcile_main_thread_claimed_focus, reconcile_win32_host_focus,
    reparent_browser_window, show_browser_window_top,
};
use cef::args::Args;
use cef::rc::Rc;
use cef::{
    Browser, BrowserSettings, CefString, ImplBrowser, ImplBrowserHost, ImplFrame,
    ImplJsdialogCallback, ImplRequestContext, ImplRunContextMenuCallback, ImplTask, ImplUrlrequest,
    Rect, RequestContext, RequestContextSettings, RuntimeStyle, Settings, Task, ThreadId,
    Urlrequest, WindowInfo, WrapTask, api_hash, browser_host_create_browser, do_message_loop_work,
    initialize, post_delayed_task, post_task, request_context_create_context,
    request_context_get_global_context, shutdown, wrap_task,
};
use raw_window_handle::RawWindowHandle;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tracing::{debug, info, warn};
use vetra_core::{
    JsDialogResponse, PageSaveFormat, PermissionDecision, SitePermission, SitePermissions, TabId,
};
use vetra_engine::{
    EngineBuildInfo, EngineContextCommand, EngineError, EngineEvent, EngineHostId,
    PermissionPromptResponse, PumpWakeSignal, ViewportRect, WebEngine,
};

pub(crate) const fn use_multi_threaded_message_loop() -> bool {
    cfg!(any(target_os = "windows", target_os = "linux"))
}

#[derive(Default)]
struct CefUiResources {
    anonymous_request_context: Option<RequestContext>,
    active_favicon_requests: HashMap<u64, (bool, Urlrequest)>,
    active_suggest_requests: HashMap<EngineHostId, (u64, bool, Urlrequest)>,
    next_favicon_request_id: u64,
}

struct CefRuntime {
    initialized: AtomicBool,
    multi_threaded: bool,
    host_handle: Mutex<Option<RawWindowHandle>>,
    pump_wake: PumpWakeSlot,
    ui_resources: Mutex<CefUiResources>,
    shared: Arc<Mutex<SharedState>>,
    ui_pump_scheduled: AtomicBool,
    shutdown_done: AtomicBool,
}

wrap_task! {
    struct CefUiPumpTask {
        runtime: Arc<CefRuntime>,
    }

    impl Task {
        fn execute(&self) {
            self.runtime.run_ui_pump_turn();
        }
    }
}

wrap_task! {
    struct CefUiShutdownTask {
        runtime: Arc<CefRuntime>,
    }

    impl Task {
        fn execute(&self) {
            self.runtime.begin_shutdown_on_ui_thread();
        }
    }
}

wrap_task! {
    struct CefUiShutdownPollTask {
        runtime: Arc<CefRuntime>,
    }

    impl Task {
        fn execute(&self) {
            self.runtime.poll_shutdown_on_ui_thread();
        }
    }
}

pub struct CefEngine {
    runtime: Arc<CefRuntime>,
}

impl CefEngine {
    pub fn new(cache_dir: Option<&std::path::Path>) -> Result<Self, EngineError> {
        Self::new_with_sandbox(cache_dir, std::ptr::null_mut())
    }

    pub fn new_with_sandbox(
        cache_dir: Option<&std::path::Path>,
        sandbox_info: *mut u8,
    ) -> Result<Self, EngineError> {
        let _ = api_hash(cef::sys::CEF_API_VERSION_LAST, 0);
        let args = Args::new();
        let disable_sandbox_env = std::env::var("VETRA_NO_SANDBOX").as_deref() == Ok("1");
        let use_sandbox = if disable_sandbox_env {
            false
        } else if cfg!(target_os = "windows") {
            !sandbox_info.is_null()
        } else {
            true
        };
        let multi_threaded = use_multi_threaded_message_loop();
        let mut settings = Settings {
            no_sandbox: i32::from(!use_sandbox),
            external_message_pump: i32::from(!multi_threaded),
            multi_threaded_message_loop: i32::from(multi_threaded),
            ..Default::default()
        };

        if let Some(dir) = cache_dir {
            let _ = std::fs::create_dir_all(dir);
            let path_str = dir.to_string_lossy();
            settings.root_cache_path = CefString::from(path_str.as_ref());
        }

        let pump_wake: PumpWakeSlot = Arc::new(Mutex::new(HashMap::new()));
        let bph = new_browser_process_handler(pump_wake.clone());
        let mut app = new_app(Some(bph));
        let cef_sandbox_ptr = if use_sandbox {
            sandbox_info
        } else {
            std::ptr::null_mut()
        };
        let ok = initialize(
            Some(args.as_main_args()),
            Some(&settings),
            Some(&mut app),
            cef_sandbox_ptr,
        );
        if ok == 0 {
            let exit_code = cef::get_exit_code();
            let already_running = exit_code
                == cef::sys::cef_resultcode_t::CEF_RESULT_CODE_NORMAL_EXIT_PROCESS_NOTIFIED as i32
                || exit_code == cef::sys::cef_resultcode_t::CEF_RESULT_CODE_PROFILE_IN_USE as i32;
            if already_running {
                return Err(EngineError::AlreadyRunning);
            }
            return Err(EngineError::Init(format!(
                "cef::initialize returned 0 (exit_code={exit_code}; check CEF binaries/resources in PATH or target dir)"
            )));
        }

        let loop_mode = if multi_threaded {
            "multi-threaded message loop"
        } else {
            "external message pump"
        };
        if use_sandbox {
            info!(
                sandbox = true,
                multi_threaded, "CEF initialized ({loop_mode}, native child window mode)"
            );
        } else {
            warn!(
                sandbox = false,
                multi_threaded,
                "CEF initialized without OS sandbox ({loop_mode}; launch via vetra.exe bootstrap for sandbox)"
            );
        }

        #[allow(clippy::arc_with_non_send_sync)]
        let shared = Arc::new(Mutex::new(SharedState::new()));
        #[allow(clippy::arc_with_non_send_sync)]
        let runtime = Arc::new(CefRuntime {
            initialized: AtomicBool::new(true),
            multi_threaded,
            host_handle: Mutex::new(None),
            pump_wake,
            ui_resources: Mutex::new(CefUiResources::default()),
            shared,
            ui_pump_scheduled: AtomicBool::new(false),
            shutdown_done: AtomicBool::new(false),
        });

        if multi_threaded {
            let weak_runtime = Arc::downgrade(&runtime);
            #[allow(clippy::arc_with_non_send_sync)]
            let scheduler: crate::state::UiWorkScheduler = Arc::new(move || {
                if let Some(rt) = weak_runtime.upgrade() {
                    rt.schedule_ui_pump();
                }
            });
            runtime
                .shared
                .lock()
                .expect("cef state lock")
                .ui_work_scheduler = Some(scheduler);
            runtime.schedule_ui_pump();
        }

        Ok(Self { runtime })
    }

    pub(crate) fn raw_handle_to_cef(
        handle: RawWindowHandle,
    ) -> Result<cef::sys::cef_window_handle_t, EngineError> {
        CefRuntime::raw_handle_to_cef(handle)
    }
}

impl CefRuntime {
    pub(crate) fn raw_handle_to_cef(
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

    fn has_immediate_ui_work(&self) -> bool {
        let now = std::time::Instant::now();
        let state = self.shared.lock().expect("cef state lock");
        !state.pending_ops.is_empty()
            || !state.pending_detached_browsers.is_empty()
            || !state.pending_cancel_context_menus.is_empty()
            || !state.pending_approve_before_unload.is_empty()
            || !state.pending_cancel_js_dialogs.is_empty()
            || !state.pending_dismiss_permission_prompts.is_empty()
            || !state.completed_favicon_request_ids.is_empty()
            || !state.completed_suggest_request_hosts.is_empty()
            || state.pending_drop_anonymous_ctx
            || {
                #[cfg(target_os = "windows")]
                {
                    !state.pending_destroy_hwnds.is_empty()
                }
                #[cfg(not(target_os = "windows"))]
                {
                    false
                }
            }
            || state
                .pending_hide_until
                .values()
                .any(|&deadline| now >= deadline)
            || state.hosts.values().any(|host| {
                host.pending_hide_until
                    .values()
                    .any(|&deadline| now >= deadline)
            })
    }

    fn schedule_ui_pump(self: &Arc<Self>) {
        if !self.multi_threaded {
            notify_pump_wake_ui(&self.pump_wake);
            return;
        }
        if !self.initialized.load(Ordering::Acquire) {
            let mut task = CefUiShutdownPollTask::new(Arc::clone(self));
            let _ = post_task(ThreadId::UI, Some(&mut task));
            return;
        }
        if self
            .ui_pump_scheduled
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let mut task = CefUiPumpTask::new(Arc::clone(self));
            if post_task(ThreadId::UI, Some(&mut task)) == 0 {
                self.ui_pump_scheduled.store(false, Ordering::Release);
            }
        }
    }

    fn schedule_ui_pump_for(self: &Arc<Self>, host_id: EngineHostId) {
        if self.multi_threaded {
            self.schedule_ui_pump();
        } else {
            notify_pump_wake_host(&self.pump_wake, host_id);
        }
    }

    fn schedule_delayed_ui_work(self: &Arc<Self>, delay_ms: i64) {
        let clamped_ms = delay_ms.max(1);
        if self.multi_threaded {
            if self.initialized.load(Ordering::Acquire) {
                let mut task = CefUiPumpTask::new(Arc::clone(self));
                let _ = post_delayed_task(ThreadId::UI, Some(&mut task), clamped_ms);
            }
        } else {
            notify_pump_schedule_cef(&self.pump_wake, clamped_ms);
        }
    }

    fn run_ui_pump_turn(self: &Arc<Self>) {
        self.ui_pump_scheduled.store(false, Ordering::Release);
        if !self.initialized.load(Ordering::Acquire) {
            return;
        }
        #[cfg(target_os = "windows")]
        crate::win32::ensure_cef_thread_mouse_gesture_hook(
            Arc::downgrade(&self.shared),
            self.pump_wake.clone(),
        );
        let pre_focus_hosts = self.collect_host_focus_snapshots();
        let pre_active_host = current_active_registered_host_hwnd(&pre_focus_hosts);
        self.flush_pending_ops();
        if crate::win32::take_recent_ctrl_wheel() {
            self.reconcile_ctrl_wheel_zoom_changes();
        }
        if self.has_expired_pending_hides(std::time::Instant::now()) {
            self.sync_windows_now();
        }
        self.flush_pending_destroys();
        let post_focus_hosts = self.collect_host_focus_snapshots();
        reconcile_win32_host_focus(pre_active_host, &post_focus_hosts);
        if self.has_immediate_ui_work() {
            self.schedule_ui_pump();
        }
    }

    fn begin_shutdown_on_ui_thread(self: &Arc<Self>) {
        crate::win32::uninstall_mouse_gesture_hook();
        let (
            browsers,
            stale_cbs,
            stale_js_dlgs,
            stale_perms,
            stale_ctx_menus,
            stale_regs,
            stale_downloads,
        ): (
            Vec<Browser>,
            Vec<_>,
            Vec<_>,
            Vec<_>,
            Vec<_>,
            Vec<_>,
            Vec<cef::DownloadItemCallback>,
        ) = {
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
            state.muted_tabs.clear();
            state.media_deferred_tabs.clear();
            state.js_dialog_counts.clear();
            state.suppressed_js_dialog_tabs.clear();
            state.pending_hide_until.clear();
            state.pending_closes.clear();
            state.pending_user_closes.clear();
            state.last_context_link_text.clear();
            state.completed_favicon_request_ids.clear();
            state.completed_suggest_request_hosts.clear();
            state.pending_drop_anonymous_ctx = false;
            let regs = state
                .pending_devtools_registrations
                .drain()
                .map(|(_, reg)| reg)
                .collect();
            let mut ctx_menus = std::mem::take(&mut state.pending_cancel_context_menus);
            ctx_menus.extend(state.active_context_menus.drain().map(|(_, m)| m));
            let dl_cbs: Vec<cef::DownloadItemCallback> = state
                .active_downloads
                .drain()
                .filter_map(|(_, d)| d.callback)
                .collect();
            #[cfg(target_os = "windows")]
            {
                let approved: Vec<usize> = state
                    .pending_approved_close_hwnds
                    .drain()
                    .map(|(_, (_, hwnd))| hwnd)
                    .collect();
                state.pending_destroy_hwnds.extend(approved);
            }
            let mut perms = std::mem::take(&mut state.pending_dismiss_permission_prompts);
            perms.append(&mut state.pending_permission_prompts);
            let mut cbs = std::mem::take(&mut state.pending_approve_before_unload);
            cbs.extend(
                state
                    .pending_before_unload_callbacks
                    .drain()
                    .map(|(_, cb)| cb),
            );
            let mut js_dlgs = std::mem::take(&mut state.pending_cancel_js_dialogs);
            js_dlgs.extend(state.pending_js_dialogs.drain().map(|(_, d)| d));
            let mut all_browsers = std::mem::take(&mut state.pending_detached_browsers);
            all_browsers.extend(state.browsers.values().cloned());
            (all_browsers, cbs, js_dlgs, perms, ctx_menus, regs, dl_cbs)
        };
        drop(stale_regs);
        for cb in stale_downloads {
            cef::ImplDownloadItemCallback::cancel(&cb);
        }
        let (in_flight_fav_reqs, in_flight_suggest_reqs) = {
            let mut res = self.ui_resources.lock().expect("cef ui resources lock");
            let favs: Vec<Urlrequest> = res
                .active_favicon_requests
                .drain()
                .map(|(_, (_, req))| req)
                .collect();
            let suggests: Vec<Urlrequest> = res
                .active_suggest_requests
                .drain()
                .map(|(_, (_, _, req))| req)
                .collect();
            (favs, suggests)
        };
        for req in in_flight_fav_reqs {
            req.cancel();
        }
        for req in in_flight_suggest_reqs {
            req.cancel();
        }
        for perm in stale_perms {
            handlers::permission::dismiss_pending_permission_callback(perm);
        }
        for menu in stale_ctx_menus {
            menu.callback.cancel();
        }
        for dlg in stale_js_dlgs {
            dlg.callback.cont(0, None);
        }
        for cb in stale_cbs {
            cb.cont(1, None);
        }
        for browser in browsers {
            if let Some(host) = browser.host() {
                host.close_browser(1);
            }
        }
        self.poll_shutdown_on_ui_thread();
    }

    fn poll_shutdown_on_ui_thread(self: &Arc<Self>) {
        if self.shutdown_done.load(Ordering::Acquire) {
            return;
        }
        self.flush_pending_destroys();
        let all_closed = {
            let state = self.shared.lock().expect("cef state lock");
            state.live_cef_browser_count == 0 && state.browsers.is_empty()
        };
        if all_closed {
            let anon_ctx = self
                .ui_resources
                .lock()
                .expect("cef ui resources lock")
                .anonymous_request_context
                .take();
            drop(anon_ctx);
            {
                let mut state = self.shared.lock().expect("cef state lock");
                state.browsers.clear();
            }
            self.shutdown_done.store(true, Ordering::Release);
        } else {
            let mut task = CefUiShutdownPollTask::new(Arc::clone(self));
            let _ = post_delayed_task(ThreadId::UI, Some(&mut task), 10);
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
                .or_else(|| *self.host_handle.lock().expect("cef host handle lock"))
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

    fn collect_host_focus_snapshots(&self) -> Vec<HostFocusSnapshot> {
        let state = self.shared.lock().expect("cef state lock");
        state
            .hosts
            .values()
            .filter_map(|host| {
                let handle = host.handle?;
                let parent_cef = Self::raw_handle_to_cef(handle).ok()?;
                let host_hwnd = parent_cef.0 as usize;
                if host_hwnd == 0 {
                    return None;
                }
                let active_browser_hwnd = host
                    .active_tab
                    .and_then(|id| state.browsers.get(&id))
                    .and_then(browser_child_hwnd_usize);
                Some(HostFocusSnapshot {
                    host_hwnd,
                    host_claims_focus: host_should_hold_win32_focus(
                        host.active_tab,
                        host.chrome_claims_focus,
                    ),
                    active_browser_hwnd,
                })
            })
            .collect()
    }

    fn sync_windows_now(self: &Arc<Self>) {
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

    fn sync_host_windows_now(self: &Arc<Self>, host_id: EngineHostId) {
        let (host_handle, viewport, viewport_changed, active, snapshot, approved_close_hwnds) = {
            let mut state = self.shared.lock().expect("cef state lock");
            let Some(host) = state.hosts.get_mut(&host_id) else {
                return;
            };
            let handle = host.handle;
            let vp = host.viewport;
            let vp_changed = host.last_synced_viewport != vp;
            host.last_synced_viewport = vp;
            let act = host.active_tab;
            let list: Vec<_> = state
                .browsers
                .iter()
                .filter(|(id, _)| state.tab_hosts.get(id).copied() == Some(host_id))
                .map(|(&id, b)| (id, b.clone()))
                .collect();
            #[cfg(target_os = "windows")]
            let approved: Vec<_> = state
                .pending_approved_close_hwnds
                .iter()
                .filter(|&(_, &(hid, _))| hid == host_id)
                .map(|(&id, &(_, hwnd))| (id, hwnd))
                .collect();
            #[cfg(not(target_os = "windows"))]
            let approved = Vec::new();
            (handle, vp, vp_changed, act, list, approved)
        };
        if !self.multi_threaded
            && let Some(handle) = host_handle
            && let Ok(parent_cef) = Self::raw_handle_to_cef(handle)
        {
            crate::win32::ensure_mouse_gesture_hook(
                parent_cef,
                Arc::downgrade(&self.shared),
                self.pump_wake.clone(),
            );
        }
        tracing::debug!(
            ?host_id,
            ?viewport,
            ?active,
            count = snapshot.len(),
            "cef sync_windows_now"
        );

        let mut live_tabs = Vec::with_capacity(snapshot.len() + approved_close_hwnds.len());
        let mut by_id = HashMap::with_capacity(snapshot.len());
        for (id, browser) in snapshot {
            let vis = is_browser_window_self_visible(&browser);
            live_tabs.push((id, vis));
            by_id.insert(id, browser);
        }
        let mut closing_hwnd_by_id = HashMap::with_capacity(approved_close_hwnds.len());
        for (id, hwnd) in approved_close_hwnds {
            if !by_id.contains_key(&id) {
                let vis = is_hwnd_self_visible(hwnd);
                live_tabs.push((id, vis));
                closing_hwnd_by_id.insert(id, hwnd);
            }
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

        let parent_handle = self.parent_cef_handle_for(host_id).ok();

        // 1. Show & raise the active tab to `HWND_TOP` FIRST so there is never an uncovered gap.
        if let Some(top_id) = plan.show_top
            && let Some(browser) = by_id.get(&top_id)
        {
            self.apply_tab_zoom_now(top_id, None);
            show_browser_window_top(browser, viewport);
        }

        // 2. Keep outgoing live tabs unclipped underneath while the incoming tab's GPU DComp
        //    surface commits, evacuating keyboard focus so stray keys cannot hit the old tab.
        for under_id in &plan.keep_underneath {
            if let Some(browser) = by_id.get(under_id) {
                evacuate_focus_from_inactive_browser(parent_handle, browser);
                keep_browser_window_underneath(browser, viewport, viewport_changed);
            } else if let Some(&hwnd) = closing_hwnd_by_id.get(under_id) {
                evacuate_focus_from_hwnd(parent_handle, hwnd);
                keep_hwnd_underneath(hwnd, viewport, viewport_changed);
            }
        }

        // 3. Hide tabs whose grace window expired (or all tabs immediately when switching to an
        //    internal `vetra://` page or opening a brand-new tab). If a hidden tab was deferred by
        //    `unload_tab_now`, finalize its CEF browser teardown now that it is no longer visible.
        for hide_id in &plan.hide_now {
            if let Some(browser) = by_id.get(hide_id) {
                evacuate_focus_from_inactive_browser(parent_handle, browser);
                hide_browser_window(browser);
            } else if let Some(&hwnd) = closing_hwnd_by_id.get(hide_id) {
                evacuate_focus_from_hwnd(parent_handle, hwnd);
                hide_hwnd(hwnd);
                let mut state = self.shared.lock().expect("cef state lock");
                state.pending_closes.remove(hide_id);
                state.tab_hosts.remove(hide_id);
                #[cfg(target_os = "windows")]
                if let Some((_, raw)) = state.pending_approved_close_hwnds.remove(hide_id) {
                    state.pending_destroy_hwnds.push(raw);
                }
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
            self.schedule_delayed_ui_work(delay_ms);
        }
    }

    fn create_browser_now(&self, host_id: EngineHostId, tab_id: TabId, initial_url: &str) {
        let (viewport, is_active, is_anonymous, defer_media) = {
            let state = self.shared.lock().expect("cef state lock");
            if state.browsers.contains_key(&tab_id) || !state.pending_creates.contains(&tab_id) {
                return;
            }
            let Some(host) = state.hosts.get(&host_id) else {
                return;
            };
            (
                host.viewport,
                host.active_tab == Some(tab_id),
                host.is_anonymous,
                state.media_deferred_tabs.contains(&tab_id),
            )
        };

        let Ok(parent) = self.parent_cef_handle_for(host_id) else {
            warn!(
                ?host_id,
                ?tab_id,
                "Cannot create CEF browser before host window is attached"
            );
            let mut state = self.shared.lock().expect("cef state lock");
            state.tab_loads.remove(&tab_id);
            state.media_deferred_tabs.remove(&tab_id);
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
        configure_child_window_style(&mut window_info, is_active);
        window_info.runtime_style = RuntimeStyle::ALLOY;
        let mut client = handlers::new_client(tab_id, self.shared.clone(), self.pump_wake.clone());
        let url = CefString::from(initial_url);
        let browser_settings = BrowserSettings::default();
        let mut request_ctx = if is_anonymous {
            let existing = self
                .ui_resources
                .lock()
                .expect("cef ui resources lock")
                .anonymous_request_context
                .clone();
            if existing.is_some() {
                existing
            } else {
                let settings = RequestContextSettings::default();
                let created_ctx = request_context_create_context(Some(&settings), None);
                if let Some(ref ctx) = created_ctx {
                    debug!("Created shared in-memory CEF RequestContext for anonymous windows");
                    let mut res = self.ui_resources.lock().expect("cef ui resources lock");
                    if res.anonymous_request_context.is_none() {
                        res.anonymous_request_context = Some(ctx.clone());
                    }
                    res.anonymous_request_context.clone()
                } else {
                    warn!("request_context_create_context returned None for anonymous window");
                    None
                }
            }
        } else {
            None
        };

        let mut extra_info = handlers::media::build_browser_extra_info(defer_media);
        let created = browser_host_create_browser(
            Some(&window_info),
            Some(&mut client),
            Some(&url),
            Some(&browser_settings),
            extra_info.as_mut(),
            request_ctx.as_mut(),
        );
        if created == 0 {
            warn!(?tab_id, "browser_host_create_browser returned 0");
            let mut state = self.shared.lock().expect("cef state lock");
            state.tab_loads.remove(&tab_id);
            state.media_deferred_tabs.remove(&tab_id);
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
        let (
            candidate,
            recreating,
            stale_cb,
            stale_js_dlg,
            stale_perms,
            stale_ctx_menu,
            stale_regs,
        ) = {
            let mut state = self.shared.lock().expect("cef state lock");
            state.pending_unloads.remove(&tab_id);
            state.pending_user_closes.remove(&tab_id);
            let stale_cb = state.pending_before_unload_callbacks.remove(&tab_id);
            let stale_js_dlg = state.pending_js_dialogs.remove(&tab_id);
            let stale_perms = state.take_tab_permission_prompts(tab_id);
            let stale_ctx_menu = state.active_context_menus.remove(&tab_id);
            state.last_context_link_text.remove(&tab_id);
            let stale_regs = state.take_tab_devtools_registrations(tab_id);
            let recreating = state.pending_creates.contains(&tab_id);
            if !recreating {
                state.pending_creates.remove(&tab_id);
                state.pending_reload_ignore_cache.remove(&tab_id);
                state.pending_navigations.remove(&tab_id);
                state.favicon_generations.remove(&tab_id);
                state.tab_loads.remove(&tab_id);
                state.fullscreen_tabs.remove(&tab_id);
                state.media_deferred_tabs.remove(&tab_id);
                state.js_dialog_counts.remove(&tab_id);
                state.suppressed_js_dialog_tabs.remove(&tab_id);
                state.clear_tab_media_state(tab_id);
            }
            (
                state.browsers.get(&tab_id).cloned(),
                recreating,
                stale_cb,
                stale_js_dlg,
                stale_perms,
                stale_ctx_menu,
                stale_regs,
            )
        };
        drop(stale_regs);
        for perm in stale_perms {
            handlers::permission::dismiss_pending_permission_callback(perm);
        }
        if let Some(menu) = stale_ctx_menu {
            menu.callback.cancel();
        }
        if let Some(dlg) = stale_js_dlg {
            dlg.callback.cont(0, None);
        }
        if let Some(cb) = stale_cb {
            cb.cont(1, None);
        }
        let Some(browser) = candidate else {
            #[cfg(target_os = "windows")]
            {
                let approved_hwnd = {
                    let state = self.shared.lock().expect("cef state lock");
                    state.pending_approved_close_hwnds.get(&tab_id).copied()
                };
                if let Some((hid, hwnd)) = approved_hwnd {
                    let self_visible = is_hwnd_self_visible(hwnd);
                    let deferred = {
                        let mut state = self.shared.lock().expect("cef state lock");
                        let host_active = state.hosts.get(&hid).and_then(|h| h.active_tab);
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
                            state.tab_hosts.remove(&tab_id);
                            state.pending_approved_close_hwnds.remove(&tab_id);
                            state.pending_destroy_hwnds.push(hwnd);
                            false
                        }
                    };
                    if deferred {
                        debug!(
                            ?tab_id,
                            "Deferring approved close HWND destruction until incoming live tab completes overlap handoff"
                        );
                        return true;
                    }
                    return false;
                }
            }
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
                #[cfg(target_os = "windows")]
                if let Some((_, hwnd)) = state.pending_approved_close_hwnds.remove(&tab_id) {
                    state.pending_destroy_hwnds.push(hwnd);
                }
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

    fn cancel_pending_js_dialog_for_tab(&self, tab_id: TabId) {
        let removed = {
            let mut state = self.shared.lock().expect("cef state lock");
            let dlg = state.pending_js_dialogs.remove(&tab_id);
            if let Some(ref pending) = dlg {
                state.push_event_for_tab(
                    tab_id,
                    EngineEvent::JsDialogDismissed {
                        tab_id,
                        request_id: pending.request_id,
                    },
                );
            }
            dlg
        };
        if let Some(dlg) = removed {
            dlg.callback.cont(0, None);
            notify_pump_wake_ui(&self.pump_wake);
        }
    }

    fn try_close_tab_now(&self, tab_id: TabId) {
        let (browser, emit_immediate, already_closing, stale_js_dlg) = {
            let mut state = self.shared.lock().expect("cef state lock");
            if state.shutting_down {
                return;
            }
            if let Some(browser) = state.browsers.get(&tab_id).cloned() {
                let inserted = state.pending_user_closes.insert(tab_id);
                let js_dlg = state.pending_js_dialogs.remove(&tab_id);
                if let Some(ref pending) = js_dlg {
                    state.push_event_for_tab(
                        tab_id,
                        EngineEvent::JsDialogDismissed {
                            tab_id,
                            request_id: pending.request_id,
                        },
                    );
                }
                (Some(browser), false, !inserted, js_dlg)
            } else {
                state.pending_creates.remove(&tab_id);
                state.pending_navigations.remove(&tab_id);
                state.favicon_generations.remove(&tab_id);
                state.tab_loads.remove(&tab_id);
                state.fullscreen_tabs.remove(&tab_id);
                state.media_deferred_tabs.remove(&tab_id);
                state.js_dialog_counts.remove(&tab_id);
                state.suppressed_js_dialog_tabs.remove(&tab_id);
                state.clear_tab_media_state(tab_id);
                state.remove_tab_from_hide_queues(tab_id);
                state.pending_user_closes.remove(&tab_id);
                let js_dlg = state.pending_js_dialogs.remove(&tab_id);
                state.push_event_for_tab(tab_id, EngineEvent::TabCloseApproved { tab_id });
                (None, true, false, js_dlg)
            }
        };
        if let Some(dlg) = stale_js_dlg {
            // `pending_user_closes` is already recorded above, so any immediate `while (true) alert()`
            // re-entry on V8 wakeup will be synchronously suppressed inside `on_jsdialog`.
            dlg.callback.cont(0, None);
            notify_pump_wake_ui(&self.pump_wake);
        }
        if emit_immediate {
            notify_pump_wake_ui(&self.pump_wake);
            return;
        }
        if already_closing {
            debug!(?tab_id, "Tab close request already pending beforeunload");
            return;
        }
        if let Some(browser) = browser
            && let Some(host) = browser.host()
        {
            debug!(?tab_id, "Requesting CEF try_close_browser");
            let _ = host.try_close_browser();
        }
    }

    fn respond_js_dialog_now(&self, tab_id: TabId, request_id: u64, response: JsDialogResponse) {
        let pending = {
            let mut state = self.shared.lock().expect("cef state lock");
            if response.suppress_additional {
                state.suppressed_js_dialog_tabs.insert(tab_id);
            }
            if state
                .pending_js_dialogs
                .get(&tab_id)
                .is_some_and(|p| p.request_id == request_id)
            {
                state.pending_js_dialogs.remove(&tab_id)
            } else {
                None
            }
        };
        if let Some(pending) = pending {
            debug!(
                ?tab_id,
                request_id,
                confirmed = response.confirmed,
                suppress = response.suppress_additional,
                "Responding to CEF JS dialog"
            );
            handlers::js_dialog::resolve_pending_js_dialog_callback(pending, &response);
        }
    }

    fn respond_before_unload_now(&self, tab_id: TabId, proceed: bool) {
        let cb = {
            let mut state = self.shared.lock().expect("cef state lock");
            if !proceed {
                state.pending_user_closes.remove(&tab_id);
            }
            state.pending_before_unload_callbacks.remove(&tab_id)
        };
        if let Some(cb) = cb {
            debug!(?tab_id, proceed, "Responding to CEF beforeunload dialog");
            cb.cont(i32::from(proceed), None);
        }
    }

    fn cancel_close_tab_now(&self, tab_id: TabId) {
        let cb = {
            let mut state = self.shared.lock().expect("cef state lock");
            state.pending_user_closes.remove(&tab_id);
            #[cfg(target_os = "windows")]
            {
                state.pending_approved_close_hwnds.remove(&tab_id);
            }
            state.pending_before_unload_callbacks.remove(&tab_id)
        };
        if let Some(cb) = cb {
            debug!(?tab_id, "Cancelling pending CEF beforeunload dialog");
            cb.cont(0, None);
        }
    }

    fn apply_tab_zoom_now(&self, tab_id: TabId, explicit_percent: Option<u16>) {
        let browser = {
            let state = self.shared.lock().expect("cef state lock");
            if state.shutting_down || state.pending_closes.contains(&tab_id) {
                return;
            }
            state.browsers.get(&tab_id).cloned()
        };
        if let Some(browser) = browser {
            sync_browser_zoom_for_url(&self.shared, tab_id, &browser, None, explicit_percent, true);
        }
    }

    fn reconcile_all_tab_zooms_now(&self, anonymous: bool) {
        let tab_ids: Vec<TabId> = {
            let state = self.shared.lock().expect("cef state lock");
            state
                .browsers
                .keys()
                .copied()
                .filter(|&tid| state.is_tab_anonymous(tid) == anonymous)
                .collect()
        };
        for tab_id in tab_ids {
            self.apply_tab_zoom_now(tab_id, None);
        }
    }

    fn reconcile_ctrl_wheel_zoom_changes(&self) {
        let active_tabs: Vec<(TabId, Browser, bool)> = {
            let state = self.shared.lock().expect("cef state lock");
            if state.shutting_down {
                return;
            }
            state
                .hosts
                .values()
                .filter_map(|h| {
                    let tid = h.active_tab?;
                    let b = state.browsers.get(&tid)?.clone();
                    Some((tid, b, h.is_anonymous))
                })
                .collect()
        };
        for (tab_id, browser, is_anon) in active_tabs {
            let Some(host) = browser.host() else {
                continue;
            };
            let (vis_url, vis_disp) =
                crate::handlers::navigation::inspect_visible_navigation_urls(Some(&browser));
            let live_url =
                crate::handlers::navigation::resolve_navigation_entry_url(&vis_url, &vis_disp);
            let Some(origin) = vetra_core::resolve_zoom_origin(&live_url) else {
                continue;
            };
            let live_pct = vetra_core::cef_level_to_zoom_percent(host.zoom_level());
            let mut emitted = false;
            {
                let mut state = self.shared.lock().expect("cef state lock");
                let expected = if is_anon {
                    state
                        .anonymous_site_permissions
                        .effective_zoom_percent(Some(&origin))
                } else {
                    state.site_permissions.effective_zoom_percent(Some(&origin))
                };
                if live_pct != expected {
                    if is_anon {
                        state
                            .anonymous_site_permissions
                            .apply_interactive_site_zoom(&origin, live_pct);
                    } else {
                        state
                            .site_permissions
                            .apply_interactive_site_zoom(&origin, live_pct);
                    }
                    state.push_event_for_tab(
                        tab_id,
                        EngineEvent::ZoomChanged {
                            tab_id,
                            zoom_percent: live_pct,
                        },
                    );
                    emitted = true;
                }
            }
            if emitted {
                notify_pump_wake_ui(&self.pump_wake);
            }
        }
    }

    fn flush_pending_ops(self: &Arc<Self>) {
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
                    if let Ok(parent) = self.parent_cef_handle_for(host_id) {
                        focus_parent_window(parent);
                    }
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
                    self.cancel_pending_js_dialog_for_tab(tab_id);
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
                        let (vis_url, vis_disp) =
                            handlers::navigation::inspect_visible_navigation_urls(Some(&browser));
                        let cur_url =
                            handlers::navigation::resolve_navigation_entry_url(&vis_url, &vis_disp);
                        if let (Some(cur_orig), Some(next_orig)) = (
                            vetra_core::resolve_zoom_origin(&cur_url),
                            vetra_core::resolve_zoom_origin(&url),
                        ) && origins_share_chromium_host_zoom_bucket(&cur_orig, &next_orig)
                        {
                            sync_browser_zoom_for_url(
                                &self.shared,
                                tab_id,
                                &browser,
                                Some(&url),
                                None,
                                true,
                            );
                        }
                        let cef_url = CefString::from(url.as_str());
                        frame.load_url(Some(&cef_url));
                    }
                }
                EngineOp::GoBack { tab_id } => {
                    self.cancel_pending_js_dialog_for_tab(tab_id);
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
                    self.cancel_pending_js_dialog_for_tab(tab_id);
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
                    self.cancel_pending_js_dialog_for_tab(tab_id);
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
                EngineOp::ReloadIgnoreCache { tab_id } => {
                    self.cancel_pending_js_dialog_for_tab(tab_id);
                    let browser = {
                        let mut state = self.shared.lock().expect("cef state lock");
                        let live = state.browsers.get(&tab_id).cloned();
                        if live.is_none() && state.pending_creates.contains(&tab_id) {
                            state.pending_reload_ignore_cache.insert(tab_id);
                        }
                        live
                    };
                    if let Some(browser) = browser {
                        browser.reload_ignore_cache();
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
                        let mut visitor = new_visitor(collected.clone());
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
                    if delta != 0 {
                        self.cancel_pending_js_dialog_for_tab(tab_id);
                    }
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
                EngineOp::TransferTab {
                    tab_id,
                    from_host,
                    target_host,
                } => {
                    self.transfer_tab_now(tab_id, from_host, target_host);
                    needs_sync = true;
                }
                EngineOp::TryCloseTab { tab_id } => {
                    self.try_close_tab_now(tab_id);
                }
                EngineOp::RespondBeforeUnload { tab_id, proceed } => {
                    self.respond_before_unload_now(tab_id, proceed);
                }
                EngineOp::CancelCloseTab { tab_id } => {
                    self.cancel_close_tab_now(tab_id);
                }
                EngineOp::SetAudioMuted { tab_id, muted } => {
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
                        debug!(?tab_id, muted, "Setting CEF browser audio muted state");
                        host.set_audio_muted(i32::from(muted));
                    }
                }
                EngineOp::ApplyTabZoom {
                    tab_id,
                    explicit_percent,
                } => {
                    self.apply_tab_zoom_now(tab_id, explicit_percent);
                }
                EngineOp::ReleaseDeferredMedia { tab_id } => {
                    let browser = {
                        let state = self.shared.lock().expect("cef state lock");
                        if state.media_deferred_tabs.contains(&tab_id) {
                            None
                        } else {
                            state.browsers.get(&tab_id).cloned()
                        }
                    };
                    if let Some(browser) = browser {
                        debug!(?tab_id, "Releasing deferred media playback on tab");
                        handlers::media::send_release_deferred_media_to_browser(&browser);
                    }
                }
                EngineOp::ExecuteContextMenuCommand {
                    tab_id,
                    menu_id,
                    command,
                } => {
                    crate::page_ops::execute_context_menu_command_now(
                        &self.shared,
                        &self.pump_wake,
                        tab_id,
                        menu_id,
                        command,
                    );
                }
                EngineOp::DismissContextMenu { tab_id, menu_id } => {
                    crate::page_ops::dismiss_context_menu_now(&self.shared, tab_id, menu_id);
                }
                EngineOp::SavePage {
                    tab_id,
                    path,
                    format,
                } => {
                    crate::page_ops::save_page_now(&self.shared, tab_id, path, format);
                }
                EngineOp::PauseDownload { cef_download_id } => {
                    let cb = {
                        let state = self.shared.lock().expect("cef state lock");
                        state
                            .active_downloads
                            .get(&cef_download_id)
                            .and_then(|d| d.callback.clone())
                    };
                    if let Some(cb) = cb {
                        cef::ImplDownloadItemCallback::pause(&cb);
                    }
                }
                EngineOp::ResumeDownload { cef_download_id } => {
                    let cb = {
                        let state = self.shared.lock().expect("cef state lock");
                        state
                            .active_downloads
                            .get(&cef_download_id)
                            .and_then(|d| d.callback.clone())
                    };
                    if let Some(cb) = cb {
                        cef::ImplDownloadItemCallback::resume(&cb);
                    }
                }
                EngineOp::CancelDownload { cef_download_id } => {
                    let cb = {
                        let state = self.shared.lock().expect("cef state lock");
                        state
                            .active_downloads
                            .get(&cef_download_id)
                            .and_then(|d| d.callback.clone())
                    };
                    if let Some(cb) = cb {
                        cef::ImplDownloadItemCallback::cancel(&cb);
                    }
                }
                EngineOp::StartDownload { tab_id, url } => {
                    let browser = {
                        let state = self.shared.lock().expect("cef state lock");
                        state.browsers.get(&tab_id).cloned()
                    };
                    if let Some(browser) = browser
                        && let Some(host) = browser.host()
                    {
                        let cef_url = CefString::from(url.as_str());
                        host.start_download(Some(&cef_url));
                    }
                }
                EngineOp::FetchStandaloneFavicon {
                    is_anonymous,
                    cache_url,
                    candidate_urls,
                } => {
                    let mut anon_ctx = if is_anonymous {
                        let existing = self
                            .ui_resources
                            .lock()
                            .expect("cef ui resources lock")
                            .anonymous_request_context
                            .clone();
                        if existing.is_some() {
                            existing
                        } else {
                            let settings = RequestContextSettings::default();
                            let created = request_context_create_context(Some(&settings), None);
                            let mut res = self.ui_resources.lock().expect("cef ui resources lock");
                            if res.anonymous_request_context.is_none() {
                                res.anonymous_request_context = created;
                            }
                            res.anonymous_request_context.clone()
                        }
                    } else {
                        None
                    };
                    if is_anonymous && anon_ctx.is_none() {
                        let _ = handlers::favicon_fetch::complete_standalone_favicon_attempt(
                            &self.shared,
                            true,
                            &cache_url,
                            false,
                            0,
                            Vec::new(),
                            Vec::new(),
                        );
                        notify_pump_wake_ui(&self.pump_wake);
                    } else {
                        let mut res = self.ui_resources.lock().expect("cef ui resources lock");
                        let CefUiResources {
                            active_favicon_requests,
                            next_favicon_request_id,
                            ..
                        } = &mut *res;
                        handlers::favicon_fetch::start_standalone_favicon_request(
                            active_favicon_requests,
                            next_favicon_request_id,
                            &self.shared,
                            &self.pump_wake,
                            handlers::favicon_fetch::StandaloneFaviconRequestSpec {
                                is_anonymous,
                                cache_url,
                                candidate_urls,
                            },
                            anon_ctx.as_mut(),
                        );
                    }
                }
                EngineOp::FetchSearchSuggestions {
                    host_id,
                    request_id,
                    is_anonymous,
                    url,
                } => {
                    let mut anon_ctx = if is_anonymous {
                        let existing = self
                            .ui_resources
                            .lock()
                            .expect("cef ui resources lock")
                            .anonymous_request_context
                            .clone();
                        if existing.is_some() {
                            existing
                        } else {
                            let settings = RequestContextSettings::default();
                            let created = request_context_create_context(Some(&settings), None);
                            let mut res = self.ui_resources.lock().expect("cef ui resources lock");
                            if res.anonymous_request_context.is_none() {
                                res.anonymous_request_context = created;
                            }
                            res.anonymous_request_context.clone()
                        }
                    } else {
                        None
                    };
                    if is_anonymous && anon_ctx.is_none() {
                        if handlers::search_suggest::complete_search_suggestions_request(
                            &self.shared,
                            host_id,
                            request_id,
                            true,
                            false,
                            0,
                            Vec::new(),
                        ) {
                            notify_pump_wake_host(&self.pump_wake, host_id);
                        }
                    } else {
                        let mut res = self.ui_resources.lock().expect("cef ui resources lock");
                        handlers::search_suggest::start_search_suggestions_request(
                            &mut res.active_suggest_requests,
                            &self.shared,
                            &self.pump_wake,
                            handlers::search_suggest::SearchSuggestionsRequestSpec {
                                host_id,
                                request_id,
                                is_anonymous,
                                url,
                            },
                            anon_ctx.as_mut(),
                        );
                    }
                }
                EngineOp::CancelSearchSuggestions { host_id } => {
                    let old_req = self
                        .ui_resources
                        .lock()
                        .expect("cef ui resources lock")
                        .active_suggest_requests
                        .remove(&host_id)
                        .map(|(_, _, req)| req);
                    if let Some(req) = old_req {
                        req.cancel();
                    }
                }
                EngineOp::RespondPermissionPrompt {
                    tab_id,
                    request_id,
                    response,
                } => {
                    let pending = {
                        let mut state = self.shared.lock().expect("cef state lock");
                        state
                            .pending_permission_prompts
                            .iter()
                            .position(|p| p.tab_id == tab_id && p.request_id == request_id)
                            .map(|idx| state.pending_permission_prompts.remove(idx))
                    };
                    if let Some(pending) = pending {
                        debug!(
                            ?tab_id,
                            request_id,
                            ?response,
                            "Resolving CEF permission prompt callback"
                        );
                        handlers::permission::resolve_pending_permission_callback(
                            pending, response,
                        );
                    }
                }
                EngineOp::RespondJsDialog {
                    tab_id,
                    request_id,
                    response,
                } => {
                    self.respond_js_dialog_now(tab_id, request_id, response);
                }
                EngineOp::SyncSitePermission {
                    anonymous,
                    origin,
                    permission,
                    decision,
                } => {
                    self.apply_content_setting_now(
                        anonymous,
                        origin.as_deref(),
                        permission,
                        decision,
                    );
                }
                EngineOp::SyncAllSitePermissions {
                    anonymous,
                    permissions,
                } => {
                    if !anonymous {
                        // Keep Chromium's silent built-in popup blocker open so non-gesture
                        // `window.open()` reaches `LifeSpanHandler::on_before_popup`, where Vetra
                        // enforces `SitePermission::Popups` and reports blocked popups to the UI.
                        if let Some(ctx) = request_context_get_global_context() {
                            ctx.set_content_setting(
                                None,
                                None,
                                cef::ContentSettingTypes::POPUPS,
                                cef::ContentSettingValues::ALLOW,
                            );
                        }
                        for (&perm, &policy) in &permissions.defaults {
                            let val = if policy.to_decision() == perm.factory_default() {
                                None
                            } else {
                                Some(policy.to_decision())
                            };
                            self.apply_content_setting_now(false, None, perm, val);
                        }
                    }
                    for (origin, perms) in &permissions.sites {
                        for (&perm, &decision) in perms {
                            self.apply_content_setting_now(
                                anonymous,
                                Some(origin.as_str()),
                                perm,
                                Some(decision),
                            );
                        }
                    }
                    self.reconcile_all_tab_zooms_now(anonymous);
                }
            }
        }
        if needs_sync {
            self.sync_windows_now();
        }
    }

    fn transfer_tab_now(
        &self,
        tab_id: TabId,
        from_host: Option<EngineHostId>,
        target_host: EngineHostId,
    ) {
        let (browser, old_parent_raw, new_parent_raw, target_vp, show_active) = {
            let mut state = self.shared.lock().expect("cef state lock");
            state.remove_tab_from_hide_queues(tab_id);
            let old_parent = from_host.and_then(|hid| {
                if hid == target_host {
                    None
                } else {
                    state.hosts.get(&hid).and_then(|h| h.handle)
                }
            });
            state.tab_hosts.insert(tab_id, target_host);
            let (new_parent, vp, is_active) = state
                .hosts
                .get(&target_host)
                .map(|h| (h.handle, h.viewport, h.active_tab == Some(tab_id)))
                .unwrap_or((None, ViewportRect::default(), false));
            let browser = state.browsers.get(&tab_id).cloned();
            if browser.is_none() && state.pending_creates.contains(&tab_id) {
                state.pending_reparent_tabs.insert(tab_id);
            }
            (browser, old_parent, new_parent, vp, is_active)
        };
        let Some(browser) = browser else {
            debug!(?tab_id, ?target_host, "TransferTab queued for non-live tab");
            return;
        };
        let old_parent = old_parent_raw.and_then(|h| Self::raw_handle_to_cef(h).ok());
        let Some(new_parent) = new_parent_raw.and_then(|h| Self::raw_handle_to_cef(h).ok()) else {
            debug!(
                ?tab_id,
                ?target_host,
                "TransferTab deferred: target host has no attached window handle"
            );
            return;
        };
        evacuate_focus_from_inactive_browser(old_parent, &browser);
        reparent_browser_window(&browser, new_parent, target_vp, show_active);
        debug!(
            ?tab_id,
            ?target_host,
            show_active,
            "Transferred live CEF browser window to target host"
        );
    }

    fn apply_content_setting_now(
        &self,
        anonymous: bool,
        origin: Option<&str>,
        permission: SitePermission,
        decision: Option<PermissionDecision>,
    ) {
        if permission == SitePermission::Popups {
            // Popup policy is enforced authoritatively in `VetraLifeSpanHandler::on_before_popup`
            // using `SharedState::{site_permissions, anonymous_site_permissions}` so blocked
            // popups can be surfaced in the address bar and opened manually.
            return;
        }
        let Some(content_type) =
            handlers::permission::site_permission_to_content_setting_type(permission)
        else {
            return;
        };
        if anonymous && origin.is_none() {
            // CEF docs: setting global defaults (NULL URLs) is unsupported on incognito contexts.
            return;
        }
        let value = handlers::permission::decision_to_content_setting_value(decision);
        let origin_cef = origin.map(CefString::from);
        if anonymous {
            let anon_ctx = self
                .ui_resources
                .lock()
                .expect("cef ui resources lock")
                .anonymous_request_context
                .clone();
            if let Some(ref ctx) = anon_ctx {
                ctx.set_content_setting(
                    origin_cef.as_ref(),
                    origin_cef.as_ref(),
                    content_type,
                    value,
                );
            }
        } else if let Some(ctx) = request_context_get_global_context() {
            ctx.set_content_setting(
                origin_cef.as_ref(),
                origin_cef.as_ref(),
                content_type,
                value,
            );
        }
    }

    fn flush_pending_destroys(&self) {
        let (
            closing_browsers,
            stale_cbs,
            stale_js_dlgs,
            stale_perms,
            stale_ctx_menus,
            completed_fav_ids,
            completed_suggest_hosts,
            drop_anonymous_ctx,
            shutting_down,
            hwnds,
        ) = {
            let mut state = self.shared.lock().expect("cef state lock");
            let drop_anon = std::mem::take(&mut state.pending_drop_anonymous_ctx)
                && !state.hosts.values().any(|h| h.is_anonymous);
            #[cfg(target_os = "windows")]
            let hwnds = std::mem::take(&mut state.pending_destroy_hwnds);
            #[cfg(not(target_os = "windows"))]
            let hwnds: Vec<usize> = Vec::new();
            (
                std::mem::take(&mut state.pending_detached_browsers),
                std::mem::take(&mut state.pending_approve_before_unload),
                std::mem::take(&mut state.pending_cancel_js_dialogs),
                std::mem::take(&mut state.pending_dismiss_permission_prompts),
                std::mem::take(&mut state.pending_cancel_context_menus),
                std::mem::take(&mut state.completed_favicon_request_ids),
                std::mem::take(&mut state.completed_suggest_request_hosts),
                drop_anon,
                state.shutting_down,
                hwnds,
            )
        };
        if !completed_fav_ids.is_empty() || !completed_suggest_hosts.is_empty() {
            let mut res = self.ui_resources.lock().expect("cef ui resources lock");
            for req_id in completed_fav_ids {
                res.active_favicon_requests.remove(&req_id);
            }
            for (host_id, req_id) in completed_suggest_hosts {
                if res
                    .active_suggest_requests
                    .get(&host_id)
                    .is_some_and(|(active_id, _, _)| *active_id == req_id)
                {
                    res.active_suggest_requests.remove(&host_id);
                }
            }
        }
        if drop_anonymous_ctx {
            let anon_reqs: Vec<Urlrequest> = {
                let mut res = self.ui_resources.lock().expect("cef ui resources lock");
                let ids: Vec<u64> = res
                    .active_favicon_requests
                    .iter()
                    .filter_map(|(&id, (is_anon, _))| (*is_anon).then_some(id))
                    .collect();
                let mut reqs: Vec<Urlrequest> = ids
                    .into_iter()
                    .filter_map(|id| res.active_favicon_requests.remove(&id).map(|(_, r)| r))
                    .collect();
                let hosts: Vec<EngineHostId> = res
                    .active_suggest_requests
                    .iter()
                    .filter_map(|(&hid, (_, is_anon, _))| (*is_anon).then_some(hid))
                    .collect();
                for hid in hosts {
                    if let Some((_, _, r)) = res.active_suggest_requests.remove(&hid) {
                        reqs.push(r);
                    }
                }
                reqs
            };
            for req in anon_reqs {
                req.cancel();
            }
        }
        for perm in stale_perms {
            handlers::permission::dismiss_pending_permission_callback(perm);
        }
        for menu in stale_ctx_menus {
            menu.callback.cancel();
        }
        for dlg in stale_js_dlgs {
            dlg.callback.cont(0, None);
        }
        for cb in stale_cbs {
            cb.cont(1, None);
        }
        for browser in closing_browsers {
            if !shutting_down {
                hide_browser_window(&browser);
            }
            if let Some(host) = browser.host() {
                host.close_browser(1);
            }
        }
        #[cfg(target_os = "windows")]
        crate::win32::destroy_child_hwnds(hwnds);
        #[cfg(not(target_os = "windows"))]
        let _ = hwnds;
        if drop_anonymous_ctx {
            let ctx = self
                .ui_resources
                .lock()
                .expect("cef ui resources lock")
                .anonymous_request_context
                .take();
            if let Some(ctx) = ctx {
                drop(ctx);
                debug!(
                    "Dropped shared in-memory CEF RequestContext after closing last anonymous window"
                );
            }
        }
    }
}

pub(crate) fn origins_share_chromium_host_zoom_bucket(origin_a: &str, origin_b: &str) -> bool {
    fn scheme_and_host(origin: &str) -> Option<(&str, &str)> {
        let (scheme, rest) = origin.split_once("://")?;
        let host = if rest.starts_with('[') {
            let close = rest.find(']')?;
            &rest[..=close]
        } else {
            rest.split(':').next().unwrap_or(rest)
        };
        (!scheme.is_empty() && !host.is_empty()).then_some((scheme, host))
    }
    match (scheme_and_host(origin_a), scheme_and_host(origin_b)) {
        (Some((sa, ha)), Some((sb, hb))) => {
            sa.eq_ignore_ascii_case(sb) && ha.eq_ignore_ascii_case(hb)
        }
        _ => false,
    }
}

pub(crate) fn sync_browser_zoom_for_url(
    shared: &Mutex<SharedState>,
    tab_id: TabId,
    browser: &Browser,
    url_hint: Option<&str>,
    explicit_percent: Option<u16>,
    force_apply: bool,
) {
    let hinted_origin = url_hint.and_then(vetra_core::resolve_zoom_origin);
    let live_origin = hinted_origin.or_else(|| {
        let (vis_url, vis_disp) =
            crate::handlers::navigation::inspect_visible_navigation_urls(Some(browser));
        let live_url =
            crate::handlers::navigation::resolve_navigation_entry_url(&vis_url, &vis_disp);
        vetra_core::resolve_zoom_origin(&live_url)
    });
    if live_origin.is_none() && explicit_percent.is_none() {
        return;
    }
    let target_pct = {
        let state = shared.lock().expect("cef state lock");
        if state.shutting_down || state.pending_closes.contains(&tab_id) {
            return;
        }
        match explicit_percent {
            Some(pct) => vetra_core::clamp_page_zoom_percent(pct),
            None => {
                let is_anon = state.is_tab_anonymous(tab_id);
                let store = if is_anon {
                    &state.anonymous_site_permissions
                } else {
                    &state.site_permissions
                };
                store.effective_zoom_percent(live_origin.as_deref())
            }
        }
    };
    let Some(host) = browser.host() else {
        return;
    };
    let target_level = vetra_core::zoom_percent_to_cef_level(target_pct);
    let current_level = host.zoom_level();
    if force_apply || (current_level - target_level).abs() > 1e-4 {
        debug!(
            ?tab_id,
            origin = ?live_origin,
            target_pct,
            target_level,
            force_apply,
            "Applying CEF browser page zoom"
        );
        host.set_zoom_level(target_level);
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
            *self
                .runtime
                .host_handle
                .lock()
                .expect("cef host handle lock") = Some(handle);
        }
        if self.runtime.multi_threaded {
            crate::win32::ensure_main_thread_bg_test_hook();
        }
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            let host = state.hosts.entry(host_id).or_default();
            host.handle = Some(handle);
            host.viewport = viewport;
            state.pending_ops.push(EngineOp::SyncWindows);
        }
        self.runtime.schedule_ui_pump_for(host_id);
        Ok(())
    }

    fn set_host_anonymous(&self, host_id: EngineHostId, anonymous: bool) {
        let mut state = self.runtime.shared.lock().expect("cef state lock");
        state.hosts.entry(host_id).or_default().is_anonymous = anonymous;
    }

    fn detach_host(&self, host_id: EngineHostId) -> Result<(), EngineError> {
        let stale_regs = self
            .runtime
            .shared
            .lock()
            .expect("cef state lock")
            .detach_host_state(host_id);
        drop(stale_regs);
        self.runtime
            .pump_wake
            .lock()
            .expect("pump wake slot lock")
            .remove(&host_id);
        self.runtime.schedule_ui_pump_for(EngineHostId(0));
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
        if queue_ensure_tab_loaded_for(&self.runtime.shared, host_id, tab_id, initial_url) {
            self.runtime.schedule_ui_pump_for(host_id);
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
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            let _ = state.activate_tab_on_host(host_id, tab_id);
        }
        self.runtime.schedule_ui_pump_for(host_id);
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
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            let host = state.hosts.entry(host_id).or_default();
            if host.viewport == rect {
                return Ok(());
            }
            host.viewport = rect;
            state.pending_ops.push(EngineOp::SyncWindows);
        }
        self.runtime.schedule_ui_pump_for(host_id);
        Ok(())
    }

    fn navigate(&self, tab_id: TabId, url: &str) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::Navigate {
                tab_id,
                url: url.to_string(),
            });
        }
        self.runtime.schedule_ui_pump();
        Ok(())
    }

    fn go_back(&self, tab_id: TabId) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::GoBack { tab_id });
        }
        self.runtime.schedule_ui_pump();
        Ok(())
    }

    fn go_forward(&self, tab_id: TabId) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::GoForward { tab_id });
        }
        self.runtime.schedule_ui_pump();
        Ok(())
    }

    fn reload(&self, tab_id: TabId) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::Reload { tab_id });
        }
        self.runtime.schedule_ui_pump();
        Ok(())
    }

    fn reload_ignore_cache(&self, tab_id: TabId) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state
                .pending_ops
                .push(EngineOp::ReloadIgnoreCache { tab_id });
        }
        self.runtime.schedule_ui_pump();
        Ok(())
    }

    fn stop_load(&self, tab_id: TabId) -> Result<(), EngineError> {
        if queue_stop_load(&self.runtime.shared, tab_id) {
            self.runtime.schedule_ui_pump();
        }
        Ok(())
    }

    fn request_history(&self, tab_id: TabId) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::RequestHistory { tab_id });
        }
        self.runtime.schedule_ui_pump();
        Ok(())
    }

    fn go_to_history_delta(&self, tab_id: TabId, delta: isize) -> Result<(), EngineError> {
        if delta == 0 {
            return Ok(());
        }
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state
                .pending_ops
                .push(EngineOp::GoToHistoryDelta { tab_id, delta });
        }
        self.runtime.schedule_ui_pump();
        Ok(())
    }

    fn unload_tab(&self, tab_id: TabId) -> Result<(), EngineError> {
        let host_id = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_creates.remove(&tab_id);
            state.pending_reload_ignore_cache.remove(&tab_id);
            if state.browsers.contains_key(&tab_id) {
                state.pending_unloads.insert(tab_id);
            }
            state.pending_navigations.remove(&tab_id);
            state.tab_loads.remove(&tab_id);
            state.fullscreen_tabs.remove(&tab_id);
            state.media_deferred_tabs.remove(&tab_id);
            state.remove_tab_from_hide_queues(tab_id);
            state.pending_ops.push(EngineOp::UnloadTab { tab_id });
            state.tab_hosts.get(&tab_id).copied()
        };
        if let Some(hid) = host_id {
            self.runtime.schedule_ui_pump_for(hid);
        } else {
            self.runtime.schedule_ui_pump();
        }
        Ok(())
    }

    fn transfer_tab(&self, tab_id: TabId, target_host: EngineHostId) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            let prev_host = state.tab_hosts.insert(tab_id, target_host);
            if let Some(prev_id) = prev_host
                && prev_id != target_host
                && let Some(prev) = state.hosts.get_mut(&prev_id)
                && prev.active_tab == Some(tab_id)
            {
                prev.active_tab = None;
            }
            if state
                .hosts
                .get(&target_host)
                .is_some_and(|h| h.active_tab == Some(tab_id))
                && state.media_deferred_tabs.remove(&tab_id)
            {
                state
                    .pending_ops
                    .push(EngineOp::ReleaseDeferredMedia { tab_id });
            }
            state.remove_tab_from_hide_queues(tab_id);
            state.pending_ops.push(EngineOp::TransferTab {
                tab_id,
                from_host: prev_host,
                target_host,
            });
        }
        self.runtime.schedule_ui_pump_for(target_host);
        Ok(())
    }

    fn request_close_tab(&self, tab_id: TabId) -> Result<(), EngineError> {
        let host_id = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::TryCloseTab { tab_id });
            state.tab_hosts.get(&tab_id).copied()
        };
        if let Some(hid) = host_id {
            self.runtime.schedule_ui_pump_for(hid);
        } else {
            self.runtime.schedule_ui_pump();
        }
        Ok(())
    }

    fn respond_before_unload(&self, tab_id: TabId, proceed: bool) -> Result<(), EngineError> {
        let host_id = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state
                .pending_ops
                .push(EngineOp::RespondBeforeUnload { tab_id, proceed });
            state.tab_hosts.get(&tab_id).copied()
        };
        if let Some(hid) = host_id {
            self.runtime.schedule_ui_pump_for(hid);
        } else {
            self.runtime.schedule_ui_pump();
        }
        Ok(())
    }

    fn respond_permission_prompt(
        &self,
        tab_id: TabId,
        request_id: u64,
        response: PermissionPromptResponse,
    ) -> Result<(), EngineError> {
        let host_id = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::RespondPermissionPrompt {
                tab_id,
                request_id,
                response,
            });
            state.tab_hosts.get(&tab_id).copied()
        };
        if let Some(hid) = host_id {
            self.runtime.schedule_ui_pump_for(hid);
        } else {
            self.runtime.schedule_ui_pump();
        }
        Ok(())
    }

    fn sync_site_permission(
        &self,
        anonymous: bool,
        origin: Option<&str>,
        permission: SitePermission,
        decision: Option<PermissionDecision>,
    ) {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            let store = if anonymous {
                &mut state.anonymous_site_permissions
            } else {
                &mut state.site_permissions
            };
            match (origin, decision) {
                (Some(orig), dec) => {
                    store.set_site_override(orig, permission, dec);
                }
                (None, Some(dec)) => {
                    store.set_default_policy(
                        permission,
                        vetra_core::DefaultPermissionPolicy::from_decision(dec),
                    );
                }
                (None, None) => {
                    store.set_default_policy(
                        permission,
                        vetra_core::DefaultPermissionPolicy::from_decision(
                            permission.factory_default(),
                        ),
                    );
                }
            }
            state.pending_ops.push(EngineOp::SyncSitePermission {
                anonymous,
                origin: origin.map(str::to_string),
                permission,
                decision,
            });
        }
        self.runtime.schedule_ui_pump();
    }

    fn sync_all_site_permissions(&self, anonymous: bool, permissions: &SitePermissions) {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            if anonymous {
                state.anonymous_site_permissions = permissions.clone();
            } else {
                state.site_permissions = permissions.clone();
            }
            state.pending_ops.push(EngineOp::SyncAllSitePermissions {
                anonymous,
                permissions: permissions.clone(),
            });
        }
        self.runtime.schedule_ui_pump();
    }

    fn cancel_close_tab(&self, tab_id: TabId) {
        let host_id = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::CancelCloseTab { tab_id });
            state.tab_hosts.get(&tab_id).copied()
        };
        if let Some(hid) = host_id {
            self.runtime.schedule_ui_pump_for(hid);
        } else {
            self.runtime.schedule_ui_pump();
        }
    }

    fn focus_host(&self) -> Result<(), EngineError> {
        self.focus_host_for(EngineHostId(0))
    }

    fn focus_host_for(&self, host_id: EngineHostId) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::FocusHost { host_id });
        }
        self.runtime.schedule_ui_pump_for(host_id);
        Ok(())
    }

    fn set_host_keyboard_focus_claimed(&self, claimed: bool) {
        self.set_host_keyboard_focus_claimed_for(EngineHostId(0), claimed);
    }

    fn set_host_keyboard_focus_claimed_for(&self, host_id: EngineHostId, claimed: bool) {
        let newly_claimed = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            let host = state.hosts.entry(host_id).or_default();
            let was_claimed = host.chrome_claims_focus;
            host.chrome_claims_focus = claimed;
            if claimed && !was_claimed {
                state.pending_ops.push(EngineOp::FocusHost { host_id });
                true
            } else {
                false
            }
        };
        if newly_claimed {
            self.runtime.schedule_ui_pump_for(host_id);
        }
    }

    fn set_tab_audio_muted(&self, tab_id: TabId, muted: bool) -> Result<(), EngineError> {
        let host_id = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            if muted {
                state.muted_tabs.insert(tab_id);
            } else {
                state.muted_tabs.remove(&tab_id);
            }
            state
                .pending_ops
                .push(EngineOp::SetAudioMuted { tab_id, muted });
            state.tab_hosts.get(&tab_id).copied()
        };
        if let Some(hid) = host_id {
            self.runtime.schedule_ui_pump_for(hid);
        } else {
            self.runtime.schedule_ui_pump();
        }
        Ok(())
    }

    fn set_tab_zoom(&self, tab_id: TabId, zoom_percent: u16) -> Result<(), EngineError> {
        let clamped = vetra_core::clamp_page_zoom_percent(zoom_percent);
        let host_id = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::ApplyTabZoom {
                tab_id,
                explicit_percent: Some(clamped),
            });
            state.tab_hosts.get(&tab_id).copied()
        };
        if let Some(hid) = host_id {
            self.runtime.schedule_ui_pump_for(hid);
        } else {
            self.runtime.schedule_ui_pump();
        }
        Ok(())
    }

    fn set_defer_background_tab_media(&self, enabled: bool) {
        let released = self
            .runtime
            .shared
            .lock()
            .expect("cef state lock")
            .set_defer_background_tab_media_policy(enabled);
        if released > 0 {
            self.runtime.schedule_ui_pump();
        }
    }

    fn exit_fullscreen(&self, tab_id: TabId, will_cause_resize: bool) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::ExitFullscreen {
                tab_id,
                will_cause_resize,
            });
        }
        self.runtime.schedule_ui_pump();
        Ok(())
    }

    fn execute_context_menu_command(
        &self,
        tab_id: TabId,
        menu_id: u64,
        command: EngineContextCommand,
    ) -> Result<(), EngineError> {
        let host_id = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::ExecuteContextMenuCommand {
                tab_id,
                menu_id,
                command,
            });
            state.tab_hosts.get(&tab_id).copied()
        };
        if let Some(hid) = host_id {
            self.runtime.schedule_ui_pump_for(hid);
        } else {
            self.runtime.schedule_ui_pump();
        }
        Ok(())
    }

    fn dismiss_context_menu(&self, tab_id: TabId, menu_id: u64) {
        let host_id = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state
                .pending_ops
                .push(EngineOp::DismissContextMenu { tab_id, menu_id });
            state.tab_hosts.get(&tab_id).copied()
        };
        if let Some(hid) = host_id {
            self.runtime.schedule_ui_pump_for(hid);
        } else {
            self.runtime.schedule_ui_pump();
        }
    }

    fn respond_js_dialog(
        &self,
        tab_id: TabId,
        request_id: u64,
        response: JsDialogResponse,
    ) -> Result<(), EngineError> {
        let host_id = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::RespondJsDialog {
                tab_id,
                request_id,
                response,
            });
            state.tab_hosts.get(&tab_id).copied()
        };
        if let Some(hid) = host_id {
            self.runtime.schedule_ui_pump_for(hid);
        } else {
            self.runtime.schedule_ui_pump();
        }
        Ok(())
    }

    fn save_page(
        &self,
        tab_id: TabId,
        path: PathBuf,
        format: PageSaveFormat,
    ) -> Result<(), EngineError> {
        let host_id = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::SavePage {
                tab_id,
                path,
                format,
            });
            state.tab_hosts.get(&tab_id).copied()
        };
        if let Some(hid) = host_id {
            self.runtime.schedule_ui_pump_for(hid);
        } else {
            self.runtime.schedule_ui_pump();
        }
        Ok(())
    }

    fn set_download_preferences(&self, download_dir: Option<PathBuf>, ask_where_to_save: bool) {
        let mut state = self.runtime.shared.lock().expect("cef state lock");
        state.download_dir = download_dir;
        state.ask_where_to_save_downloads = ask_where_to_save;
    }

    fn pause_download(&self, cef_download_id: u32) {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state
                .pending_ops
                .push(EngineOp::PauseDownload { cef_download_id });
        }
        self.runtime.schedule_ui_pump();
    }

    fn resume_download(&self, cef_download_id: u32) {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state
                .pending_ops
                .push(EngineOp::ResumeDownload { cef_download_id });
        }
        self.runtime.schedule_ui_pump();
    }

    fn cancel_download(&self, cef_download_id: u32) {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state
                .pending_ops
                .push(EngineOp::CancelDownload { cef_download_id });
        }
        self.runtime.schedule_ui_pump();
    }

    fn start_download(&self, tab_id: TabId, url: &str) -> Result<(), EngineError> {
        let host_id = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::StartDownload {
                tab_id,
                url: url.to_string(),
            });
            state.tab_hosts.get(&tab_id).copied()
        };
        if let Some(hid) = host_id {
            self.runtime.schedule_ui_pump_for(hid);
        } else {
            self.runtime.schedule_ui_pump();
        }
        Ok(())
    }

    fn fetch_standalone_favicon_for(
        &self,
        host_id: EngineHostId,
        cache_url: &str,
        candidate_urls: &[&str],
    ) -> Result<(), EngineError> {
        let urls: Vec<String> = candidate_urls
            .iter()
            .map(|u| u.trim().to_string())
            .filter(|u| !u.is_empty())
            .collect();
        if urls.is_empty() {
            return Ok(());
        }
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            if state.shutting_down {
                return Ok(());
            }
            let is_anonymous = state
                .hosts
                .get(&host_id)
                .is_some_and(|host| host.is_anonymous);
            state.pending_ops.push(EngineOp::FetchStandaloneFavicon {
                is_anonymous,
                cache_url: cache_url.to_string(),
                candidate_urls: urls,
            });
        }
        self.runtime.schedule_ui_pump_for(host_id);
        Ok(())
    }

    fn fetch_search_suggestions_for(
        &self,
        host_id: EngineHostId,
        request_id: u64,
        url: &str,
    ) -> Result<(), EngineError> {
        let trimmed = url.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            if state.shutting_down {
                return Ok(());
            }
            let is_anonymous = state
                .hosts
                .get(&host_id)
                .is_some_and(|host| host.is_anonymous);
            state.pending_ops.push(EngineOp::FetchSearchSuggestions {
                host_id,
                request_id,
                is_anonymous,
                url: trimmed.to_string(),
            });
        }
        self.runtime.schedule_ui_pump_for(host_id);
        Ok(())
    }

    fn cancel_search_suggestions_for(&self, host_id: EngineHostId) {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            if state.shutting_down {
                return;
            }
            state
                .pending_ops
                .push(EngineOp::CancelSearchSuggestions { host_id });
        }
        self.runtime.schedule_ui_pump_for(host_id);
    }

    fn set_intercepted_shortcuts(&self, shortcuts: &[String]) -> Result<(), EngineError> {
        let normalized: HashSet<String> = shortcuts
            .iter()
            .filter_map(|s| vetra_core::normalize_shortcut(s))
            .collect();
        let mut state = self.runtime.shared.lock().expect("cef state lock");
        state.intercepted_shortcuts = normalized;
        Ok(())
    }

    fn set_pump_wake_signal(&self, signal: Option<Arc<PumpWakeSignal>>) {
        self.set_pump_wake_signal_for(EngineHostId(0), signal);
    }

    fn set_pump_wake_signal_for(&self, host_id: EngineHostId, signal: Option<Arc<PumpWakeSignal>>) {
        let has_pending = !self
            .runtime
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
        let mut slot = self.runtime.pump_wake.lock().expect("pump wake slot lock");
        if let Some(sig) = signal {
            slot.insert(host_id, sig);
        } else {
            slot.remove(&host_id);
        }
    }

    fn set_tab_id_allocator(&self, allocator: Arc<std::sync::atomic::AtomicU64>) {
        self.runtime
            .shared
            .lock()
            .expect("cef state lock")
            .tab_id_allocator = Some(allocator);
    }

    fn tick(&self) {
        if !self.runtime.initialized.load(Ordering::Acquire) {
            return;
        }
        if self.runtime.multi_threaded {
            if self.runtime.has_immediate_ui_work() {
                self.runtime.schedule_ui_pump();
            }
            let focus_hosts = self.runtime.collect_host_focus_snapshots();
            reconcile_main_thread_claimed_focus(&focus_hosts);
            return;
        }
        const MAX_CEF_WORK_DRAIN_ITERS: usize = 32;
        const MAX_CEF_WORK_DRAIN_BUDGET: std::time::Duration = std::time::Duration::from_millis(6);

        let wake_sigs: Vec<Arc<PumpWakeSignal>> = self
            .runtime
            .pump_wake
            .lock()
            .expect("pump wake slot lock")
            .values()
            .cloned()
            .collect();
        for sig in &wake_sigs {
            sig.begin_tick();
        }
        let pre_focus_hosts = self.runtime.collect_host_focus_snapshots();
        let pre_active_host = current_active_registered_host_hwnd(&pre_focus_hosts);
        self.runtime.flush_pending_ops();
        if self
            .runtime
            .has_expired_pending_hides(std::time::Instant::now())
        {
            self.runtime.sync_windows_now();
        }
        self.runtime.flush_pending_destroys();
        let drain_start = std::time::Instant::now();
        let mut drained = 0usize;
        {
            let _key_guard = crate::win32::CefMessageLoopKeyGuard::enter();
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
            self.runtime.flush_pending_ops();
            if crate::win32::take_recent_ctrl_wheel() {
                self.runtime.reconcile_ctrl_wheel_zoom_changes();
            }
            if self
                .runtime
                .has_expired_pending_hides(std::time::Instant::now())
            {
                self.runtime.sync_windows_now();
            }
            self.runtime.flush_pending_destroys();
            let post_focus_hosts = self.runtime.collect_host_focus_snapshots();
            reconcile_win32_host_focus(pre_active_host, &post_focus_hosts);
        }
        for sig in &wake_sigs {
            sig.end_tick();
        }
    }

    fn drain_events(&self) -> Vec<EngineEvent> {
        self.drain_events_for(EngineHostId(0))
    }

    fn drain_events_for(&self, host_id: EngineHostId) -> Vec<EngineEvent> {
        let mut state = self.runtime.shared.lock().expect("cef state lock");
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
        if !self.runtime.initialized.swap(false, Ordering::AcqRel) {
            return;
        }
        self.runtime
            .pump_wake
            .lock()
            .expect("pump wake slot lock")
            .clear();
        crate::win32::uninstall_mouse_gesture_hook();
        if self.runtime.multi_threaded {
            info!("Shutting down CEF engine (multi-threaded message loop)");
            {
                let mut state = self.runtime.shared.lock().expect("cef state lock");
                state.shutting_down = true;
            }
            let mut task = CefUiShutdownTask::new(Arc::clone(&self.runtime));
            if post_task(ThreadId::UI, Some(&mut task)) != 0 {
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
                while !self.runtime.shutdown_done.load(Ordering::Acquire) {
                    if std::time::Instant::now() >= deadline {
                        warn!("Timed out waiting for CEF UI thread shutdown drain");
                        break;
                    }
                    #[cfg(target_os = "windows")]
                    crate::win32::pump_main_thread_messages_once();
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
            }
            {
                let mut state = self.runtime.shared.lock().expect("cef state lock");
                state.ui_work_scheduler = None;
                state.browsers.clear();
            }
            shutdown();
            info!("CEF engine shutdown complete");
            return;
        }

        info!("Shutting down CEF engine");
        let (
            browsers,
            stale_cbs,
            stale_js_dlgs,
            stale_perms,
            stale_ctx_menus,
            stale_regs,
            stale_downloads,
        ): (
            Vec<Browser>,
            Vec<_>,
            Vec<_>,
            Vec<_>,
            Vec<_>,
            Vec<_>,
            Vec<cef::DownloadItemCallback>,
        ) = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.shutting_down = true;
            state.hosts.clear();
            state.tab_hosts.clear();
            state.pending_ops.clear();
            state.pending_creates.clear();
            state.pending_navigations.clear();
            state.favicon_generations.clear();
            state.tab_loads.clear();
            state.fullscreen_tabs.clear();
            state.muted_tabs.clear();
            state.media_deferred_tabs.clear();
            state.js_dialog_counts.clear();
            state.suppressed_js_dialog_tabs.clear();
            state.pending_hide_until.clear();
            state.pending_closes.clear();
            state.pending_user_closes.clear();
            state.last_context_link_text.clear();
            state.completed_favicon_request_ids.clear();
            state.completed_suggest_request_hosts.clear();
            state.pending_drop_anonymous_ctx = false;
            let regs = state
                .pending_devtools_registrations
                .drain()
                .map(|(_, reg)| reg)
                .collect();
            let mut ctx_menus = std::mem::take(&mut state.pending_cancel_context_menus);
            ctx_menus.extend(state.active_context_menus.drain().map(|(_, m)| m));
            let dl_cbs: Vec<cef::DownloadItemCallback> = state
                .active_downloads
                .drain()
                .filter_map(|(_, d)| d.callback)
                .collect();
            #[cfg(target_os = "windows")]
            {
                let approved: Vec<usize> = state
                    .pending_approved_close_hwnds
                    .drain()
                    .map(|(_, (_, hwnd))| hwnd)
                    .collect();
                state.pending_destroy_hwnds.extend(approved);
            }
            let mut perms = std::mem::take(&mut state.pending_dismiss_permission_prompts);
            perms.append(&mut state.pending_permission_prompts);
            let mut cbs = std::mem::take(&mut state.pending_approve_before_unload);
            cbs.extend(
                state
                    .pending_before_unload_callbacks
                    .drain()
                    .map(|(_, cb)| cb),
            );
            let mut js_dlgs = std::mem::take(&mut state.pending_cancel_js_dialogs);
            js_dlgs.extend(state.pending_js_dialogs.drain().map(|(_, d)| d));
            let mut all_browsers = std::mem::take(&mut state.pending_detached_browsers);
            all_browsers.extend(state.browsers.values().cloned());
            (all_browsers, cbs, js_dlgs, perms, ctx_menus, regs, dl_cbs)
        };
        drop(stale_regs);
        for cb in stale_downloads {
            cef::ImplDownloadItemCallback::cancel(&cb);
        }
        let (in_flight_fav_reqs, in_flight_suggest_reqs) = {
            let mut res = self
                .runtime
                .ui_resources
                .lock()
                .expect("cef ui resources lock");
            let favs: Vec<Urlrequest> = res
                .active_favicon_requests
                .drain()
                .map(|(_, (_, req))| req)
                .collect();
            let suggests: Vec<Urlrequest> = res
                .active_suggest_requests
                .drain()
                .map(|(_, (_, _, req))| req)
                .collect();
            (favs, suggests)
        };
        for req in in_flight_fav_reqs {
            req.cancel();
        }
        for req in in_flight_suggest_reqs {
            req.cancel();
        }
        for perm in stale_perms {
            handlers::permission::dismiss_pending_permission_callback(perm);
        }
        for menu in stale_ctx_menus {
            menu.callback.cancel();
        }
        for dlg in stale_js_dlgs {
            dlg.callback.cont(0, None);
        }
        for cb in stale_cbs {
            cb.cont(1, None);
        }
        for browser in browsers {
            if let Some(host) = browser.host() {
                host.close_browser(1);
            }
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
        while std::time::Instant::now() < deadline {
            self.runtime.flush_pending_destroys();
            do_message_loop_work();
            let all_closed = {
                let state = self.runtime.shared.lock().expect("cef state lock");
                state.live_cef_browser_count == 0 && state.browsers.is_empty()
            };
            if all_closed {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        self.runtime.flush_pending_destroys();
        do_message_loop_work();
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.browsers.clear();
        }
        let anon_ctx = self
            .runtime
            .ui_resources
            .lock()
            .expect("cef ui resources lock")
            .anonymous_request_context
            .take();
        drop(anon_ctx);
        shutdown();
        info!("CEF engine shutdown complete");
    }
}

impl Drop for CefEngine {
    fn drop(&mut self) {
        self.shutdown();
    }
}
