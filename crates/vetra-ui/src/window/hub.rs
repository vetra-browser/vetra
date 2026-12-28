use super::*;

pub struct AppConfig {
    pub theme_path: PathBuf,
    pub script_path: PathBuf,
    pub settings_path: PathBuf,
    pub session_path: PathBuf,
    pub app_version: String,
    pub initial_urls: Vec<String>,
}

const NEW_WINDOW_CASCADE_PX: f32 = 28.0;
pub(super) const IDLE_PUMP_INTERVAL: Duration = Duration::from_millis(16);
pub(super) const FAST_ANIMATION_PUMP_INTERVAL: Duration = Duration::from_millis(4);
pub(super) const UI_ANIMATION_BOOST_HOLD: Duration = Duration::from_millis(600);
pub(super) const PERIODIC_SESSION_STAGE_INTERVAL: Duration = Duration::from_millis(250);
const CURSOR_POLL_MIN_INTERVAL: Duration = Duration::from_millis(12);

pub(super) fn resolve_pump_max_interval(
    any_window_animating: bool,
    has_active_close_batch: bool,
    boost_until: Option<Instant>,
    now: Instant,
) -> Duration {
    if any_window_animating
        || has_active_close_batch
        || boost_until.is_some_and(|until| now < until)
    {
        FAST_ANIMATION_PUMP_INTERVAL
    } else {
        IDLE_PUMP_INTERVAL
    }
}

pub(super) fn should_stage_periodic_session_snapshot(
    last_staged_at: Option<Instant>,
    now: Instant,
    had_session_events: bool,
) -> bool {
    had_session_events
        || last_staged_at.is_none_or(|prev| {
            now.saturating_duration_since(prev) >= PERIODIC_SESSION_STAGE_INTERVAL
        })
}

pub(super) fn push_unique_paint_target(
    out: &mut Vec<(usize, bool)>,
    hwnd_raw: usize,
    force_flush: bool,
) {
    if hwnd_raw == 0 {
        return;
    }
    if let Some(existing) = out.iter_mut().find(|(h, _)| *h == hwnd_raw) {
        existing.1 |= force_flush;
    } else {
        out.push((hwnd_raw, force_flush));
    }
}

struct CoalescedWriterState<T> {
    pending: Option<T>,
    writer_armed: bool,
}

/// Coalesces off-thread file writes (`session.cfg`, `favicons.cache`, `history.cfg`) so
/// periodic disk flushes never stall the GPUI main thread, while `flush_now` serializes
/// with any in-flight background write on window close or exit.
pub(super) struct CoalescedBackgroundWriter<T: Send + 'static> {
    path: PathBuf,
    label: &'static str,
    write_fn: fn(&T, &Path) -> std::io::Result<()>,
    state: Mutex<CoalescedWriterState<T>>,
    write_lock: Mutex<()>,
}

impl<T: Send + 'static> CoalescedBackgroundWriter<T> {
    pub(super) fn new(
        path: PathBuf,
        label: &'static str,
        write_fn: fn(&T, &Path) -> std::io::Result<()>,
    ) -> Arc<Self> {
        Arc::new(Self {
            path,
            label,
            write_fn,
            state: Mutex::new(CoalescedWriterState {
                pending: None,
                writer_armed: false,
            }),
            write_lock: Mutex::new(()),
        })
    }

    pub(super) fn stage_for_background_write(&self, value: T) -> bool {
        let Ok(mut guard) = self.state.lock() else {
            return false;
        };
        guard.pending = Some(value);
        if guard.writer_armed {
            false
        } else {
            guard.writer_armed = true;
            true
        }
    }

    pub(super) fn drain_pending_writes(&self) {
        let Ok(_serial) = self.write_lock.lock() else {
            return;
        };
        loop {
            let next = {
                let Ok(mut guard) = self.state.lock() else {
                    return;
                };
                let Some(next) = guard.pending.take() else {
                    guard.writer_armed = false;
                    return;
                };
                next
            };
            if let Err(err) = (self.write_fn)(&next, &self.path) {
                warn!(
                    %err,
                    path = %self.path.display(),
                    "Failed to save {}",
                    self.label
                );
            }
        }
    }

    pub(super) fn spawn_background_write(
        self: &Arc<Self>,
        value: T,
        executor: &gpui::BackgroundExecutor,
    ) {
        if self.stage_for_background_write(value) {
            let writer = self.clone();
            executor
                .spawn(async move {
                    writer.drain_pending_writes();
                })
                .detach();
        }
    }

    pub(super) fn flush_now(&self, latest: Option<T>) {
        if let Some(value) = latest
            && let Ok(mut guard) = self.state.lock()
        {
            guard.pending = Some(value);
            guard.writer_armed = true;
        }
        self.drain_pending_writes();
    }
}

#[derive(Default)]
struct SettingsPersistenceState {
    pending: Option<AppSettings>,
    writer_armed: bool,
    last_written_raw: Option<String>,
}

/// Coalesces off-thread `settings.cfg` writes so `write_atomic` never stalls Frame 0 of UI
/// animations on the main thread, while tagging own written bytes so `notify` file-watcher
/// callbacks neither revert rapid clicks nor log duplicate `"Hot-reloaded settings.cfg"` echoes.
pub(super) struct SettingsPersistence {
    path: PathBuf,
    state: Mutex<SettingsPersistenceState>,
    write_lock: Mutex<()>,
}

impl SettingsPersistence {
    pub(super) fn new(path: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            path,
            state: Mutex::new(SettingsPersistenceState::default()),
            write_lock: Mutex::new(()),
        })
    }

    /// Stages `settings` for background persistence. Returns `true` when the caller should
    /// spawn a background drain worker (at most one active drain loop is armed at a time).
    pub(super) fn stage_for_background_write(&self, settings: AppSettings) -> bool {
        let Ok(mut guard) = self.state.lock() else {
            return false;
        };
        guard.pending = Some(settings);
        if guard.writer_armed {
            false
        } else {
            guard.writer_armed = true;
            true
        }
    }

    pub(super) fn drain_pending_writes(&self) {
        let Ok(_serial) = self.write_lock.lock() else {
            return;
        };
        loop {
            let next = {
                let Ok(mut guard) = self.state.lock() else {
                    return;
                };
                let Some(next) = guard.pending.take() else {
                    guard.writer_armed = false;
                    return;
                };
                guard.last_written_raw = Some(next.serialize());
                next
            };
            if let Err(err) = next.save_to_file(&self.path) {
                warn!(%err, path = %self.path.display(), "Failed to save settings");
            }
        }
    }

    pub(super) fn flush_now(&self, latest: Option<AppSettings>) {
        if let Some(settings) = latest
            && let Ok(mut guard) = self.state.lock()
        {
            guard.pending = Some(settings);
            guard.writer_armed = true;
        }
        self.drain_pending_writes();
    }

    /// Parses `raw_on_disk` only when it came from an external edit rather than an in-flight
    /// or just-completed write issued by Vetra itself.
    pub(super) fn parse_if_external_change(&self, raw_on_disk: &str) -> Option<AppSettings> {
        if raw_on_disk.trim().is_empty() {
            return None;
        }
        let Ok(guard) = self.state.lock() else {
            return Some(AppSettings::parse(raw_on_disk));
        };
        if guard.writer_armed || guard.pending.is_some() {
            return None;
        }
        if guard.last_written_raw.as_deref() == Some(raw_on_disk) {
            return None;
        }
        drop(guard);
        Some(AppSettings::parse(raw_on_disk))
    }
}

#[derive(Debug, Clone)]
pub(super) enum RecentlyClosedEntry {
    Tab(ClosedTab),
    Window(SavedWindowSession),
}

fn is_only_blank_new_tab_window(snapshot: &SavedWindowSession) -> bool {
    if snapshot.tabs.is_empty() {
        return true;
    }
    if snapshot.tabs.len() > 1 {
        return false;
    }
    let t = &snapshot.tabs[0];
    let is_blank_new_tab =
        InternalPage::parse(&t.url) == Some(InternalPage::NewTab) && t.history.len() <= 1;
    let is_empty = t.url.trim().is_empty() && t.history.is_empty();
    is_blank_new_tab || is_empty
}

#[derive(Debug, Default)]
pub(super) struct RecentlyClosedStack {
    entries: Vec<RecentlyClosedEntry>,
}

impl RecentlyClosedStack {
    pub(super) fn push_tab(&mut self, tab: ClosedTab) {
        if self.entries.len() >= MAX_CLOSED_TABS {
            self.entries.remove(0);
        }
        self.entries.push(RecentlyClosedEntry::Tab(tab));
    }

    pub(super) fn push_window(&mut self, snapshot: SavedWindowSession) {
        if is_only_blank_new_tab_window(&snapshot) {
            return;
        }
        if self.entries.len() >= MAX_CLOSED_TABS {
            self.entries.remove(0);
        }
        self.entries.push(RecentlyClosedEntry::Window(snapshot));
    }

    pub(super) fn pop(&mut self) -> Option<RecentlyClosedEntry> {
        self.entries.pop()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub(super) fn clear(&mut self) {
        self.entries.clear();
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }
}

pub(super) struct BrowserWindowEntry {
    pub(super) window_id: WindowId,
    pub(super) handle: WindowHandle<VetraWindow>,
    pub(super) host_id: EngineHostId,
    pub(super) hwnd_raw: usize,
    pub(super) snapshot: SavedWindowSession,
    pub(super) closed_via_last_tab: bool,
    pub(super) closed_via_tab_transfer: bool,
    pub(super) is_popup: bool,
    pub(super) is_anonymous: bool,
}

#[derive(Debug, Clone)]
pub(super) struct ExitAllBatch {
    pub(super) restart: bool,
    pub(super) waiting_host: Option<EngineHostId>,
    pub(super) remaining_hosts: std::collections::VecDeque<EngineHostId>,
    pub(super) approved_hosts: Vec<EngineHostId>,
}

pub(super) struct WindowHub {
    pub(super) shared_engine: Rc<dyn WebEngine>,
    pub(super) restart_requested: Arc<AtomicBool>,
    pub(super) shutdown_guard: Arc<Mutex<Option<vetra_core::ProfileShutdownGuard>>>,
    pub(super) unsaved_session: Arc<Mutex<Option<SavedSession>>>,
    pub(super) unsaved_favicons: Arc<Mutex<Option<FaviconCache>>>,
    pub(super) shared_history: Arc<Mutex<SharedHistoryStore>>,
    pub(super) shared_downloads: Arc<Mutex<SharedDownloadsStore>>,
    pub(super) anonymous_downloads: Arc<Mutex<SharedDownloadsStore>>,
    pub(super) settings_persistence: Arc<SettingsPersistence>,
    pub(super) background_executor: gpui::BackgroundExecutor,
    pub(super) session_writer: Arc<CoalescedBackgroundWriter<SavedSession>>,
    pub(super) favicons_writer: Arc<CoalescedBackgroundWriter<FaviconCache>>,
    pub(super) history_writer: Arc<CoalescedBackgroundWriter<BrowsingHistory>>,
    pub(super) pump_wake: Arc<PumpWakeSignal>,
    pub(super) ui_animation_boost_until: Option<Instant>,
    pub(super) config: AppConfig,
    pub(super) tab_id_allocator: Arc<AtomicU64>,
    pub(super) next_host_id: u64,
    pub(super) windows: Vec<BrowserWindowEntry>,
    pub(super) exiting_all: bool,
    pub(super) exit_all_batch: Option<ExitAllBatch>,
    pub(super) persist_tab_history: bool,
    pub(super) last_saved_session: SavedSession,
    pub(super) recently_closed: RecentlyClosedStack,
    pub(super) anonymous_recently_closed: RecentlyClosedStack,
    pub(super) permissions_path: PathBuf,
    pub(super) site_permissions: SitePermissions,
    pub(super) anonymous_site_permissions: SitePermissions,
    pub(super) transferred_js_dialogs: HashMap<TabId, PendingTabJsDialog>,
}

impl WindowHub {
    pub(super) fn acquire_shutdown_guard(&self) {
        let Some(dir) = self.config.session_path.parent() else {
            return;
        };
        if let Ok(mut slot) = self.shutdown_guard.lock()
            && slot.is_none()
        {
            *slot = vetra_core::ProfileShutdownGuard::acquire(dir);
        }
    }

    pub(super) fn bump_ui_animation_boost(&mut self, now: Instant) {
        let candidate = now + UI_ANIMATION_BOOST_HOLD;
        self.ui_animation_boost_until = Some(match self.ui_animation_boost_until {
            Some(prev) if prev > candidate => prev,
            _ => candidate,
        });
        self.pump_wake.wake_ui_now();
    }
    pub(super) fn alloc_host_id(&mut self) -> EngineHostId {
        let id = EngineHostId(self.next_host_id);
        self.next_host_id += 1;
        id
    }

    /// Returns the most recent regular (non-popup) window's placement so opening a new browser
    /// window from a compact popup (e.g. via `Ctrl+N`) inherits normal window dimensions instead
    /// of the popup's small size.
    pub(super) fn last_regular_window_placement(&self) -> Option<SavedWindowPlacement> {
        self.windows
            .iter()
            .rev()
            .find(|w| !w.is_popup)
            .and_then(|w| w.snapshot.window.clone())
            .or_else(|| {
                self.last_saved_session
                    .additional_windows
                    .last()
                    .and_then(|w| w.window.clone())
                    .or_else(|| self.last_saved_session.window.clone())
            })
    }

    pub(super) fn aggregate_session(&self) -> SavedSession {
        let persist = self.persist_tab_history;
        let regular_windows: Vec<&BrowserWindowEntry> = self
            .windows
            .iter()
            .filter(|w| !w.is_popup && !w.is_anonymous)
            .collect();
        let multi = regular_windows.len() > 1;
        let rank_by_hwnd: HashMap<usize, usize> = if multi {
            let hwnds: Vec<usize> = regular_windows.iter().map(|w| w.hwnd_raw).collect();
            sort_hwnds_by_z_order(&hwnds)
                .into_iter()
                .enumerate()
                .map(|(rank, hwnd)| (hwnd, rank))
                .collect()
        } else {
            HashMap::new()
        };
        SavedSession::from_windows(
            regular_windows
                .into_iter()
                .map(|entry| {
                    let mut snap = if persist {
                        entry.snapshot.clone()
                    } else {
                        entry.snapshot.clone().without_tab_history()
                    };
                    if let Some(ref mut placement) = snap.window {
                        if !multi {
                            placement.z_order = None;
                        } else if entry.hwnd_raw != 0 {
                            placement.z_order = rank_by_hwnd.get(&entry.hwnd_raw).copied();
                        }
                    }
                    snap
                })
                .collect(),
        )
    }

    pub(super) fn update_window_snapshot(
        &mut self,
        host_id: EngineHostId,
        mut snapshot: SavedWindowSession,
    ) {
        if !self.persist_tab_history {
            snapshot.clear_tab_history();
        }
        if let Some(entry) = self.windows.iter_mut().find(|w| w.host_id == host_id) {
            entry.snapshot = snapshot;
        }
    }

    pub(super) fn set_persist_tab_history(&mut self, persist: bool) {
        self.persist_tab_history = persist;
        if !persist {
            for entry in &mut self.windows {
                entry.snapshot.clear_tab_history();
            }
            if self.last_saved_session.has_tab_history() {
                let cleaned = if self.windows.is_empty() {
                    self.last_saved_session.clone().without_tab_history()
                } else {
                    self.aggregate_session()
                };
                self.save_session_now(cleaned);
            }
        }
    }

    pub(super) fn save_updated_snapshots(
        &mut self,
        snapshots: Vec<(EngineHostId, SavedWindowSession)>,
    ) {
        for (hid, snap) in snapshots {
            self.update_window_snapshot(hid, snap);
        }
        let session = self.aggregate_session();
        self.save_session_now(session);
    }

    pub(super) fn save_session_now(&mut self, session: SavedSession) {
        if let Ok(mut guard) = self.unsaved_session.lock() {
            *guard = None;
        }
        if session.all_windows().is_empty() {
            return;
        }
        if session != self.last_saved_session {
            self.session_writer.flush_now(Some(session.clone()));
            self.last_saved_session = session;
        }
    }

    pub(super) fn stage_session_background_write(&mut self, session: SavedSession) {
        if let Ok(mut guard) = self.unsaved_session.lock() {
            *guard = None;
        }
        if session.all_windows().is_empty() {
            return;
        }
        if session != self.last_saved_session {
            self.last_saved_session = session.clone();
            self.session_writer
                .spawn_background_write(session, &self.background_executor);
        }
    }

    pub(super) fn stage_aggregate_unsaved(&self, session: SavedSession) {
        if let Ok(mut guard) = self.unsaved_session.lock() {
            if self.exiting_all
                || session.all_windows().is_empty()
                || session == self.last_saved_session
            {
                *guard = None;
            } else {
                *guard = Some(session);
            }
        }
    }
}

pub(super) fn cascade_window_placement(
    base: Option<&SavedWindowPlacement>,
) -> Option<SavedWindowPlacement> {
    let base = base?;
    if base.maximized {
        return Some(base.clone().with_minimized(false).with_z_order(None));
    }
    SavedWindowPlacement::new(
        base.x + NEW_WINDOW_CASCADE_PX,
        base.y + NEW_WINDOW_CASCADE_PX,
        base.width,
        base.height,
        false,
        base.display_uuid.clone(),
    )
}

pub(super) fn plan_startup_window_order(
    items: &[(bool, Option<usize>)],
) -> (Option<usize>, Vec<usize>) {
    let mut non_minimized: Vec<(usize, usize)> = items
        .iter()
        .enumerate()
        .filter_map(|(idx, &(minimized, z_order))| {
            (!minimized).then_some((z_order.unwrap_or(usize::MAX), idx))
        })
        .collect();
    non_minimized.sort_by_key(|&(z, idx)| (z, idx));
    let ordered: Vec<usize> = non_minimized.into_iter().map(|(_, idx)| idx).collect();
    (ordered.first().copied(), ordered)
}

pub(super) fn plan_startup_insert_after(
    shown_non_minimized: &[((usize, usize), usize)],
    target_key: (usize, usize),
) -> Option<usize> {
    shown_non_minimized
        .iter()
        .filter(|&&(key, hwnd)| key < target_key && hwnd != 0)
        .max_by_key(|&&(key, _)| key)
        .map(|&(_, hwnd)| hwnd)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn open_browser_window(
    hub: Rc<RefCell<WindowHub>>,
    restored_window: Option<SavedWindowSession>,
    adopted_tab: Option<(Tab, bool)>,
    initial_urls: Vec<String>,
    resolved_initial_window: ResolvedInitialWindow,
    background_test: bool,
    persist_window_test: bool,
    focus_window: bool,
    paint_immediately: bool,
    focus_after_restart: bool,
    focus_address_bar: bool,
    is_popup_window: bool,
    is_anonymous: bool,
    defer_show: bool,
    cx: &mut App,
) -> gpui::Task<Option<usize>> {
    let (
        host_id,
        engine_for_window,
        restart_for_window,
        unsaved_fav_for_window,
        shared_history_for_window,
        tab_id_allocator,
        cfg,
        system_window_frame,
        initial_title,
    ) = {
        let mut inner = hub.borrow_mut();
        let host_id = inner.alloc_host_id();
        inner
            .shared_engine
            .set_host_anonymous(host_id, is_anonymous);
        let engine_for_window: Rc<dyn WebEngine> =
            Rc::new(HostEngine::new(inner.shared_engine.clone(), host_id));
        let initial_settings = AppSettings::load_from_file(&inner.config.settings_path);
        let initial_title = if is_anonymous {
            format_anonymous_window_title(initial_settings.language)
        } else {
            APP_NAME.to_string()
        };
        let cfg = AppConfig {
            theme_path: inner.config.theme_path.clone(),
            script_path: inner.config.script_path.clone(),
            settings_path: inner.config.settings_path.clone(),
            session_path: inner.config.session_path.clone(),
            app_version: inner.config.app_version.clone(),
            initial_urls,
        };
        (
            host_id,
            engine_for_window,
            inner.restart_requested.clone(),
            inner.unsaved_favicons.clone(),
            inner.shared_history.clone(),
            inner.tab_id_allocator.clone(),
            cfg,
            initial_settings.system_window_frame,
            initial_title,
        )
    };

    let initial_window_bounds = resolved_initial_window.window_bounds;
    let open_maximized = matches!(initial_window_bounds, WindowBounds::Maximized(_));
    let open_minimized = resolved_initial_window.minimized;
    let hub_for_view = hub.clone();
    let hub_for_register = hub.clone();
    let initial_snapshot = restored_window.clone().unwrap_or_default();

    info!(?host_id, is_anonymous, "Opening GPUI window");
    let open_task = cx.open_window(
        browser_window_options(
            resolved_initial_window,
            system_window_frame,
            background_test,
            focus_window,
            defer_show,
            initial_title,
        ),
        move |window, cx| {
            cx.new(|cx| {
                VetraWindow::new(
                    hub_for_view,
                    host_id,
                    tab_id_allocator,
                    restored_window,
                    adopted_tab,
                    is_popup_window,
                    is_anonymous,
                    engine_for_window,
                    restart_for_window,
                    unsaved_fav_for_window,
                    shared_history_for_window,
                    cfg,
                    window,
                    cx,
                )
            })
        },
    );
    cx.spawn(async move |cx| match open_task.await {
        Ok(handle) => {
            let window_id = handle.window_id();
            let (hwnd_raw, scale_factor) = handle
                .update(cx, |_, window, _| {
                    (raw_window_hwnd_usize(window), window.scale_factor())
                })
                .unwrap_or((0, 1.0));
            {
                let mut inner = hub_for_register.borrow_mut();
                let snapshot = if inner.persist_tab_history {
                    initial_snapshot
                } else {
                    initial_snapshot.without_tab_history()
                };
                inner.windows.push(BrowserWindowEntry {
                    window_id,
                    handle,
                    host_id,
                    hwnd_raw,
                    snapshot,
                    closed_via_last_tab: false,
                    closed_via_tab_transfer: false,
                    is_popup: is_popup_window,
                    is_anonymous,
                });
            }
            if is_anonymous && hwnd_raw != 0 {
                apply_anonymous_window_privacy(hwnd_raw);
            }
            if background_test {
                if persist_window_test {
                    apply_hidden_test_window_bounds(
                        hwnd_raw,
                        initial_window_bounds,
                        open_minimized,
                        scale_factor,
                    );
                    let _ = handle.update(cx, |view, window, cx| {
                        view.refresh_tracked_window_placement(window, cx);
                        view.stage_unsaved_session_snapshot(Instant::now());
                    });
                } else {
                    show_window_in_background_test_mode(hwnd_raw);
                }
            } else if open_minimized {
                if cfg!(target_os = "windows") {
                    ensure_initial_window_minimized(hwnd_raw, initial_window_bounds, scale_factor);
                } else {
                    let _ = handle.update(cx, |_, window, _| {
                        window.minimize_window();
                    });
                }
                let _ = handle.update(cx, |view, window, cx| {
                    view.refresh_tracked_window_placement(window, cx);
                    view.stage_unsaved_session_snapshot(Instant::now());
                });
            } else if defer_show {
                let _ = handle.update(cx, |view, window, cx| {
                    view.stage_unsaved_session_snapshot(Instant::now());
                    view.pending_paint_flush.store(true, Ordering::Release);
                    window.refresh();
                    cx.notify();
                });
            } else if open_maximized {
                ensure_initial_window_maximized(hwnd_raw, initial_window_bounds, scale_factor);
                let _ = handle.update(cx, |view, window, cx| {
                    view.refresh_tracked_window_placement(window, cx);
                    view.stage_unsaved_session_snapshot(Instant::now());
                    view.pending_paint_flush.store(true, Ordering::Release);
                    window.refresh();
                    cx.notify();
                });
            } else {
                let _ = handle.update(cx, |view, window, cx| {
                    view.stage_unsaved_session_snapshot(Instant::now());
                    view.pending_paint_flush.store(true, Ordering::Release);
                    window.refresh();
                    cx.notify();
                });
            }
            if focus_address_bar {
                let _ = handle.update(cx, |view, window, cx| {
                    view.focus_address_bar(window, cx);
                    cx.notify();
                });
            }
            if !defer_show && !background_test && !open_minimized && paint_immediately {
                flush_window_paint_now(hwnd_raw);
            }
            if !defer_show && !background_test && !open_minimized {
                if focus_after_restart {
                    let _ = handle.update(cx, |_, _, cx| {
                        cx.activate(true);
                    });
                    bring_restarted_window_to_front(hwnd_raw);
                } else if focus_window {
                    activate_browser_window(hwnd_raw);
                }
            }
            if !defer_show && !background_test && !open_minimized && focus_window {
                let _ = handle.update(cx, |view, window, cx| {
                    view.focus_handle.focus(window, cx);
                    if view.address.focused {
                        let _ = view.engine.focus_host();
                    }
                });
            }
            tracing::debug!(
                ?host_id,
                hwnd = hwnd_raw,
                open_maximized,
                open_minimized,
                focus_window,
                paint_immediately,
                focus_after_restart,
                "GPUI window opened"
            );
            info!(?host_id, "GPUI window opened");
            (hwnd_raw != 0).then_some(hwnd_raw)
        }
        Err(err) => {
            tracing::error!(%err, ?host_id, "Failed to open GPUI window");
            None
        }
    })
}

pub fn run_app(engine: Box<dyn WebEngine>, config: AppConfig) {
    // Keep a handle to the engine outside GPUI's run loop so `CefEngine::shutdown()`
    // never runs mid-loop and consumes GPUI's `WM_QUIT` message.
    let engine_rc: Rc<dyn WebEngine> = Rc::from(engine);
    let engine_for_app = engine_rc.clone();
    let quitting = Arc::new(AtomicBool::new(false));
    let quitting_for_app = quitting.clone();
    let restart_requested = Arc::new(AtomicBool::new(false));
    let restart_for_app = restart_requested.clone();
    let shutdown_guard: Arc<Mutex<Option<vetra_core::ProfileShutdownGuard>>> =
        Arc::new(Mutex::new(None));
    let shutdown_guard_for_app = shutdown_guard.clone();
    let unsaved_session: Arc<Mutex<Option<SavedSession>>> = Arc::new(Mutex::new(None));
    let unsaved_for_app = unsaved_session.clone();
    let session_path_after_run = config.session_path.clone();
    let unsaved_favicons: Arc<Mutex<Option<FaviconCache>>> = Arc::new(Mutex::new(None));
    let unsaved_favicons_for_app = unsaved_favicons.clone();
    let favicons_path_after_run = favicons_cache_path(&config.session_path);
    let history_path_after_run = history_file_path(&config.session_path);
    let initial_history_settings = AppSettings::load_from_file(&config.settings_path);
    let mut loaded_history = BrowsingHistory::load_from_file(&history_path_after_run);
    if initial_history_settings.history_retention != HistoryRetention::Never
        && loaded_history.apply_retention(
            initial_history_settings.history_retention,
            current_unix_ms(),
        ) > 0
    {
        let _ = loaded_history.save_to_file(&history_path_after_run);
    }
    let shared_history = Arc::new(Mutex::new(SharedHistoryStore::new(loaded_history)));
    let shared_history_for_app = shared_history.clone();
    let downloads_path_after_run = downloads_file_path(&config.session_path);
    let loaded_downloads = vetra_core::DownloadHistory::load_from_file(&downloads_path_after_run);
    let shared_downloads = Arc::new(Mutex::new(SharedDownloadsStore::new(loaded_downloads)));
    let shared_downloads_for_app = shared_downloads.clone();
    let anonymous_downloads = Arc::new(Mutex::new(SharedDownloadsStore::default()));
    engine_rc.set_download_preferences(
        initial_history_settings.downloads_dir.clone(),
        initial_history_settings.ask_where_to_save_downloads,
    );
    let settings_persistence = SettingsPersistence::new(config.settings_path.clone());
    let settings_persistence_for_app = settings_persistence.clone();
    let session_writer = CoalescedBackgroundWriter::new(
        session_path_after_run.clone(),
        "session",
        SavedSession::save_to_file,
    );
    let session_writer_for_app = session_writer.clone();
    let favicons_writer = CoalescedBackgroundWriter::new(
        favicons_path_after_run.clone(),
        "favicon cache",
        FaviconCache::save_to_file,
    );
    let favicons_writer_for_app = favicons_writer.clone();
    let history_writer = CoalescedBackgroundWriter::new(
        history_path_after_run.clone(),
        "browsing history",
        BrowsingHistory::save_to_file,
    );
    let history_writer_for_app = history_writer.clone();

    gpui_platform::application().run(move |cx: &mut App| {
        let background_test = is_background_test_mode();
        let persist_window_test = is_persist_window_test_mode();
        let initial_settings = AppSettings::load_from_file(&config.settings_path);
        let persist_tab_history = initial_settings.history_retention != HistoryRetention::Never;
        let mut existing_session =
            SavedSession::load_from_file(&config.session_path).unwrap_or_default();
        if !persist_tab_history && existing_session.has_tab_history() {
            existing_session.clear_tab_history();
            let _ = existing_session.save_to_file(&config.session_path);
        }
        let pump_wake = PumpWakeSignal::new();
        let tab_id_allocator = Arc::new(AtomicU64::new(1));
        engine_for_app.set_tab_id_allocator(tab_id_allocator.clone());
        let permissions_path = permissions_file_path(&config.session_path);
        let initial_site_permissions = SitePermissions::load_from_file(&permissions_path);
        engine_for_app.sync_all_site_permissions(false, &initial_site_permissions);
        let hub = Rc::new(RefCell::new(WindowHub {
            shared_engine: engine_for_app.clone(),
            restart_requested: restart_for_app.clone(),
            shutdown_guard: shutdown_guard_for_app,
            unsaved_session: unsaved_for_app.clone(),
            unsaved_favicons: unsaved_favicons_for_app.clone(),
            shared_history: shared_history_for_app.clone(),
            shared_downloads: shared_downloads_for_app.clone(),
            anonymous_downloads: anonymous_downloads.clone(),
            settings_persistence: settings_persistence_for_app.clone(),
            background_executor: cx.background_executor().clone(),
            session_writer: session_writer_for_app.clone(),
            favicons_writer: favicons_writer_for_app.clone(),
            history_writer: history_writer_for_app.clone(),
            pump_wake: pump_wake.clone(),
            ui_animation_boost_until: None,
            config: AppConfig {
                theme_path: config.theme_path.clone(),
                script_path: config.script_path.clone(),
                settings_path: config.settings_path.clone(),
                session_path: config.session_path.clone(),
                app_version: config.app_version.clone(),
                initial_urls: config.initial_urls.clone(),
            },
            tab_id_allocator,
            next_host_id: 1,
            windows: Vec::new(),
            exiting_all: false,
            exit_all_batch: None,
            persist_tab_history,
            last_saved_session: existing_session.clone(),
            recently_closed: RecentlyClosedStack::default(),
            anonymous_recently_closed: RecentlyClosedStack::default(),
            permissions_path,
            site_permissions: initial_site_permissions,
            anonymous_site_permissions: SitePermissions::default(),
            transferred_js_dialogs: HashMap::new(),
        }));

        let hub_for_close = hub.clone();
        let downloads_path_for_close = downloads_file_path(&config.session_path);
        let quitting_for_close = quitting_for_app.clone();
        let unsaved_fav_for_close = unsaved_favicons_for_app.clone();
        let shared_history_for_close = shared_history_for_app.clone();
        let shared_downloads_for_close = shared_downloads_for_app.clone();
        let settings_persist_for_close = settings_persistence_for_app.clone();
        let session_writer_for_close = session_writer_for_app.clone();
        let favicons_writer_for_close = favicons_writer_for_app.clone();
        let history_writer_for_close = history_writer_for_app.clone();
        cx.on_window_closed(move |cx, window_id| {
            let (removed, remaining_browser_windows, exiting_all, shared_engine) = {
                let mut inner = hub_for_close.borrow_mut();
                let Some(pos) = inner.windows.iter().position(|w| w.window_id == window_id) else {
                    return;
                };
                let entry = inner.windows.remove(pos);
                let exiting_all = inner.exiting_all;
                if entry.is_anonymous {
                    let remaining_anonymous =
                        inner.windows.iter().filter(|w| w.is_anonymous).count();
                    if remaining_anonymous == 0 {
                        inner.anonymous_recently_closed.clear();
                        inner.anonymous_site_permissions = SitePermissions::default();
                        if let Ok(mut guard) = inner.anonymous_downloads.lock() {
                            guard.clear_all();
                        }
                        inner
                            .shared_engine
                            .sync_all_site_permissions(true, &SitePermissions::default());
                    } else if !exiting_all
                        && !entry.is_popup
                        && !entry.closed_via_last_tab
                        && !entry.closed_via_tab_transfer
                    {
                        inner
                            .anonymous_recently_closed
                            .push_window(entry.snapshot.clone());
                    }
                } else if !exiting_all && !entry.is_popup {
                    let remaining_regular = inner
                        .windows
                        .iter()
                        .filter(|w| !w.is_popup && !w.is_anonymous)
                        .count();
                    if remaining_regular == 0 && entry.closed_via_last_tab {
                        let empty_session = SavedSession::from_windows(vec![SavedWindowSession {
                            tabs: Vec::new(),
                            active_index: 0,
                            window: entry.snapshot.window.clone(),
                        }]);
                        if let Ok(mut guard) = inner.unsaved_session.lock() {
                            *guard = None;
                        }
                        if empty_session != inner.last_saved_session {
                            match empty_session.save_to_file(&inner.config.session_path) {
                                Ok(()) => {
                                    inner.last_saved_session = empty_session;
                                }
                                Err(err) => {
                                    warn!(
                                        %err,
                                        path = %inner.config.session_path.display(),
                                        "Failed to clear session after closing last tab"
                                    );
                                }
                            }
                        }
                    } else {
                        let to_save = if remaining_regular == 0 {
                            let mut snap = if inner.persist_tab_history {
                                entry.snapshot.clone()
                            } else {
                                entry.snapshot.clone().without_tab_history()
                            };
                            if let Some(ref mut placement) = snap.window {
                                placement.z_order = None;
                            }
                            SavedSession::from_windows(vec![snap])
                        } else {
                            if !entry.closed_via_tab_transfer {
                                let closed_snap = if inner.persist_tab_history {
                                    entry.snapshot.clone()
                                } else {
                                    entry.snapshot.clone().without_tab_history()
                                };
                                inner.recently_closed.push_window(closed_snap);
                            }
                            inner.aggregate_session()
                        };
                        inner.save_session_now(to_save);
                    }
                }
                if inner.windows.is_empty() {
                    inner.acquire_shutdown_guard();
                }
                (
                    entry,
                    inner.windows.len(),
                    exiting_all,
                    inner.shared_engine.clone(),
                )
            };
            quiesce_removed_gpui_hwnd(removed.hwnd_raw);
            if remaining_browser_windows == 0 {
                hide_window_immediately_for_exit(removed.hwnd_raw);
            }
            let _ = shared_engine.detach_host(removed.host_id);
            info!(
                host_id = ?removed.host_id,
                remaining = remaining_browser_windows,
                exiting_all,
                "Browser window closed"
            );
            if remaining_browser_windows == 0 {
                settings_persist_for_close.flush_now(None);
                session_writer_for_close.flush_now(None);
                let pending_fav = unsaved_fav_for_close
                    .lock()
                    .ok()
                    .and_then(|mut guard| guard.take());
                favicons_writer_for_close.flush_now(pending_fav);
                let pending_history = shared_history_for_close
                    .lock()
                    .ok()
                    .and_then(|mut guard| guard.take_due_snapshot(Instant::now(), true));
                history_writer_for_close.flush_now(pending_history);
                flush_shared_downloads_slot(&shared_downloads_for_close, &downloads_path_for_close);
            }
            let quitting_flag = quitting_for_close.clone();
            cx.spawn(async move |cx| {
                // Execute detached CEF browser & child-HWND teardown outside `RefCell<App>` before
                // exiting the platform loop when the last browser window closed.
                shared_engine.tick();
                if remaining_browser_windows == 0 {
                    quitting_flag.store(true, Ordering::Release);
                    cx.update(|app| app.quit());
                }
            })
            .detach();
        })
        .detach();

        // Single shared engine/UI pump loop across all open browser windows.
        // Running one `engine.tick()` turn per wakeup (strictly outside GPUI's `App` borrow)
        // prevents `N` open windows from multiplying `do_message_loop_work()` calls by `N`,
        // and `update_non_minimized_windows` ensures every non-minimized window receives
        // `WM_PAINT` even when CEF burst ticks hit `gpui_platform_windows`'s 10ms task budget.
        engine_for_app.set_pump_wake_signal(Some(pump_wake.clone()));
        let engine_for_pump = engine_for_app.clone();
        let hub_for_pump = hub.clone();
        let quitting_for_pump = quitting_for_app.clone();
        cx.spawn(async move |cx| {
            let bg_executor = cx.background_executor().clone();
            let mut max_pump_interval = IDLE_PUMP_INTERVAL;
            let mut high_res_timer_guard: Option<HighResTimerGuard> = None;
            let mut cached_cursor_polls: HashMap<usize, (Instant, Option<ClientCursorPoll>)> =
                HashMap::new();
            loop {
                wait_for_next_pump_turn(&pump_wake, &bg_executor, max_pump_interval).await;
                if quitting_for_pump.load(Ordering::Acquire) {
                    break;
                }
                pump_wake.begin_tick();
                engine_for_pump.tick();
                pump_wake.end_tick();
                if quitting_for_pump.load(Ordering::Acquire) {
                    break;
                }
                type PumpWindowTarget = (
                    WindowHandle<VetraWindow>,
                    usize,
                    f32,
                    Arc<AtomicBool>,
                    Vec<usize>,
                );
                let (targets, any_animating, any_close_batch, boost_until): (
                    Vec<PumpWindowTarget>,
                    bool,
                    bool,
                    Option<Instant>,
                ) = cx.update(|app| {
                    let reduce_motion = app.reduce_motion();
                    let mut inner = hub_for_pump.borrow_mut();
                    let now = Instant::now();
                    if inner
                        .ui_animation_boost_until
                        .is_some_and(|until| now >= until)
                    {
                        inner.ui_animation_boost_until = None;
                    }
                    let boost_until = inner.ui_animation_boost_until;
                    let mut any_anim = false;
                    let mut any_batch = inner.exiting_all || inner.exit_all_batch.is_some();
                    let targets = inner
                        .windows
                        .iter()
                        .filter_map(|entry| {
                            entry
                                .handle
                                .read_with(app, |view, _| {
                                    if view.is_ui_animating(reduce_motion) {
                                        any_anim = true;
                                    }
                                    if view.active_close_batch.is_some()
                                        && view.active_before_unload_tab.is_none()
                                    {
                                        any_batch = true;
                                    }
                                    let mut popups =
                                        Vec::with_capacity(view.active_popup_hwnds.len() + 5);
                                    if view.customize_toolbar_bar_hwnd != 0 {
                                        popups.push(view.customize_toolbar_bar_hwnd);
                                    }
                                    if view.drag_ghost_hwnd != 0 {
                                        popups.push(view.drag_ghost_hwnd);
                                    }
                                    if view.close_confirm_hwnd != 0 {
                                        popups.push(view.close_confirm_hwnd);
                                    }
                                    if view.closing_confirm_hwnd != 0 {
                                        popups.push(view.closing_confirm_hwnd);
                                    }
                                    if view.js_dialogs.hwnd != 0 {
                                        popups.push(view.js_dialogs.hwnd);
                                    }
                                    if view.js_dialogs.closing_hwnd != 0 {
                                        popups.push(view.js_dialogs.closing_hwnd);
                                    }
                                    if view.page_context_menu.closing_hwnd != 0 {
                                        popups.push(view.page_context_menu.closing_hwnd);
                                    }
                                    if view.page_context_menu.closing_submenu_hwnd != 0 {
                                        popups.push(view.page_context_menu.closing_submenu_hwnd);
                                    }
                                    popups.extend(
                                        view.active_popup_hwnds.iter().copied().filter(|&h| h != 0),
                                    );
                                    (
                                        entry.handle,
                                        view.window_hwnd.load(Ordering::Relaxed),
                                        f32::from_bits(
                                            view.window_scale_bits.load(Ordering::Relaxed),
                                        ),
                                        view.pending_paint_flush.clone(),
                                        popups,
                                    )
                                })
                                .ok()
                        })
                        .collect();
                    (targets, any_anim, any_batch, boost_until)
                });
                let now_poll = Instant::now();
                max_pump_interval = resolve_pump_max_interval(
                    any_animating,
                    any_close_batch,
                    boost_until,
                    now_poll,
                );
                if max_pump_interval == FAST_ANIMATION_PUMP_INTERVAL {
                    if high_res_timer_guard.is_none() {
                        high_res_timer_guard = Some(HighResTimerGuard::acquire());
                    }
                } else {
                    high_res_timer_guard = None;
                }
                for &(handle, hwnd_raw, scale, _, _) in &targets {
                    if quitting_for_pump.load(Ordering::Acquire) {
                        break;
                    }
                    let leave_poll = match cached_cursor_polls.get(&hwnd_raw) {
                        Some(&(sampled_at, cached))
                            if now_poll.saturating_duration_since(sampled_at)
                                < CURSOR_POLL_MIN_INTERVAL =>
                        {
                            cached
                        }
                        _ => {
                            let fresh = poll_client_cursor_logical(hwnd_raw, scale);
                            if hwnd_raw != 0 {
                                cached_cursor_polls.insert(hwnd_raw, (now_poll, fresh));
                            }
                            fresh
                        }
                    };
                    cx.update(|app| {
                        let _ = handle.update(app, |view, window, cx| {
                            view.on_tick(leave_poll, window, cx);
                        });
                    });
                }
                if !quitting_for_pump.load(Ordering::Acquire) && !targets.is_empty() {
                    let mut windows_to_paint = Vec::with_capacity(targets.len() * 2);
                    for &(_, h, _, ref pending, ref popups) in &targets {
                        push_unique_paint_target(
                            &mut windows_to_paint,
                            h,
                            pending.load(Ordering::Acquire),
                        );
                        for &popup_hwnd in popups {
                            push_unique_paint_target(&mut windows_to_paint, popup_hwnd, false);
                        }
                    }
                    update_non_minimized_windows(&windows_to_paint);
                }
            }
            drop(high_res_timer_guard);
            engine_for_pump.set_pump_wake_signal(None);
        })
        .detach();

        let focus_after_restart =
            !background_test && std::env::var_os("VETRA_RESTART_FOCUS").is_some();
        let saved_windows = existing_session.all_windows();
        let windows_to_open: Vec<Option<SavedWindowSession>> =
            if initial_settings.restore_previous_tabs && !saved_windows.is_empty() {
                saved_windows.into_iter().map(Some).collect()
            } else {
                vec![None]
            };

        let mut windows_to_launch: std::collections::VecDeque<(
            Option<SavedWindowSession>,
            Vec<String>,
            ResolvedInitialWindow,
        )> = windows_to_open
            .into_iter()
            .enumerate()
            .map(|(idx, restored_win)| {
                let resolved_initial_window = if background_test && !persist_window_test {
                    ResolvedInitialWindow {
                        window_bounds: WindowBounds::Windowed(bounds(
                            point(px(-10_000.0), px(-10_000.0)),
                            size(px(DEFAULT_WINDOW_WIDTH), px(DEFAULT_WINDOW_HEIGHT)),
                        )),
                        display_id: None,
                        minimized: false,
                    }
                } else {
                    let placement = restored_win
                        .as_ref()
                        .and_then(|w| w.window.as_ref())
                        .or(existing_session.window.as_ref());
                    resolve_initial_window_for_app(placement, cx)
                };
                let urls = if idx == 0 {
                    config.initial_urls.clone()
                } else {
                    vec![InternalPage::NewTab.url().to_string()]
                };
                (restored_win, urls, resolved_initial_window)
            })
            .collect();

        let order_inputs: Vec<(bool, Option<usize>)> = windows_to_launch
            .iter()
            .map(|(restored_win, _, resolved)| {
                let saved_z = restored_win
                    .as_ref()
                    .and_then(|w| w.window.as_ref())
                    .and_then(|p| p.z_order);
                (resolved.minimized, saved_z)
            })
            .collect();
        let (top_launch_idx, _) = plan_startup_window_order(&order_inputs);
        let any_non_minimized = top_launch_idx.is_some();

        if let Some((first_win, first_urls, first_bounds)) = windows_to_launch.pop_front() {
            let is_multi_window = !windows_to_launch.is_empty();
            let first_minimized = first_bounds.minimized;
            let first_maximized = matches!(first_bounds.window_bounds, WindowBounds::Maximized(_));
            let first_z_order = first_win
                .as_ref()
                .and_then(|w| w.window.as_ref())
                .and_then(|p| p.z_order);
            let first_is_top = top_launch_idx == Some(0);
            let first_defer_show = is_multi_window && !background_test && !first_minimized;
            let first_task = open_browser_window(
                hub.clone(),
                first_win,
                None,
                first_urls,
                first_bounds,
                background_test,
                persist_window_test,
                first_is_top,
                first_is_top || !is_multi_window,
                focus_after_restart && !is_multi_window,
                false,
                false,
                false,
                first_defer_show,
                cx,
            );
            if !is_multi_window {
                first_task.detach();
            } else {
                cx.spawn(async move |cx| {
                    struct PendingStartupWindow {
                        order_idx: usize,
                        saved_z: Option<usize>,
                        hwnd: usize,
                        resolved: ResolvedInitialWindow,
                        is_maximized: bool,
                        is_top: bool,
                        defer_show: bool,
                    }

                    let mut pending_windows: Vec<PendingStartupWindow> = Vec::new();
                    let first_hwnd = first_task.await;
                    if !first_minimized && let Some(hwnd) = first_hwnd {
                        pending_windows.push(PendingStartupWindow {
                            order_idx: 0,
                            saved_z: first_z_order,
                            hwnd,
                            resolved: first_bounds,
                            is_maximized: first_maximized,
                            is_top: first_is_top,
                            defer_show: first_defer_show,
                        });
                    }
                    for (order_idx, (restored_win, urls, resolved_initial_window)) in
                        (1usize..).zip(windows_to_launch)
                    {
                        let is_minimized = resolved_initial_window.minimized;
                        let is_maximized = matches!(
                            resolved_initial_window.window_bounds,
                            WindowBounds::Maximized(_)
                        );
                        let saved_z = restored_win
                            .as_ref()
                            .and_then(|w| w.window.as_ref())
                            .and_then(|p| p.z_order);
                        let is_top = top_launch_idx == Some(order_idx);
                        let defer_show = !background_test && !is_minimized;
                        let next_task = cx.update(|app| {
                            open_browser_window(
                                hub.clone(),
                                restored_win,
                                None,
                                urls,
                                resolved_initial_window,
                                background_test,
                                persist_window_test,
                                is_top,
                                is_top,
                                false,
                                false,
                                false,
                                false,
                                defer_show,
                                app,
                            )
                        });
                        let next_hwnd = next_task.await;
                        if !is_minimized && let Some(hwnd) = next_hwnd {
                            pending_windows.push(PendingStartupWindow {
                                order_idx,
                                saved_z,
                                hwnd,
                                resolved: resolved_initial_window,
                                is_maximized,
                                is_top,
                                defer_show,
                            });
                        }
                    }
                    if !pending_windows.is_empty() {
                        // Snapshot `(hwnd, handle)` while releasing `hub.borrow()` immediately
                        // before any `handle.update(...)` or synchronous Win32 window message.
                        let handle_lookup: HashMap<usize, WindowHandle<VetraWindow>> = {
                            let guard = hub.borrow();
                            guard
                                .windows
                                .iter()
                                .map(|entry| (entry.hwnd_raw, entry.handle))
                                .collect()
                        };

                        let mut cloaked_hwnds: Vec<usize> = Vec::new();
                        let mut shown_non_minimized: Vec<((usize, usize), usize)> =
                            Vec::with_capacity(pending_windows.len());
                        let mut restack_entries: Vec<(usize, usize, usize)> =
                            Vec::with_capacity(pending_windows.len());
                        for item in &pending_windows {
                            let target_key = (item.saved_z.unwrap_or(usize::MAX), item.order_idx);
                            if !background_test && item.defer_show {
                                if !item.is_top {
                                    set_window_cloaked(item.hwnd, true);
                                    cloaked_hwnds.push(item.hwnd);
                                }
                                let insert_after =
                                    plan_startup_insert_after(&shown_non_minimized, target_key);
                                let scale_factor = handle_lookup
                                    .get(&item.hwnd)
                                    .and_then(|h| h.update(cx, |_, win, _| win.scale_factor()).ok())
                                    .unwrap_or(1.0);
                                show_initial_window_at_z_order(
                                    item.hwnd,
                                    item.resolved.window_bounds,
                                    scale_factor,
                                    item.is_maximized,
                                    insert_after,
                                    item.is_top && !focus_after_restart,
                                );
                                shown_non_minimized.push((target_key, item.hwnd));
                            }
                            restack_entries.push((target_key.0, item.order_idx, item.hwnd));
                        }

                        restack_entries.sort_by_key(|&(z, idx, _)| (z, idx));
                        let ordered_hwnds: Vec<usize> =
                            restack_entries.into_iter().map(|(_, _, h)| h).collect();
                        if !background_test {
                            if focus_after_restart {
                                cx.update(|app| app.activate(true));
                            }
                            apply_window_z_order(&ordered_hwnds, focus_after_restart);
                        }

                        let top_hwnd = ordered_hwnds.first().copied();
                        for &hwnd_raw in &ordered_hwnds {
                            if let Some(&handle) = handle_lookup.get(&hwnd_raw) {
                                let is_top_window = top_hwnd == Some(hwnd_raw);
                                let _ = handle.update(cx, |view, win, cx| {
                                    view.refresh_tracked_window_placement(win, cx);
                                    view.pending_paint_flush.store(true, Ordering::Release);
                                    view.stage_unsaved_session_snapshot(Instant::now());
                                    if is_top_window {
                                        view.focus_handle.focus(win, cx);
                                        if view.address.focused {
                                            let _ = view.engine.focus_host();
                                        }
                                    }
                                    win.refresh();
                                    cx.notify();
                                });
                            }
                        }
                        if !background_test {
                            if let Some(top) = top_hwnd {
                                flush_window_paint_now(top);
                            }
                            for hwnd_raw in cloaked_hwnds {
                                set_window_cloaked(hwnd_raw, false);
                            }
                            for &hwnd_raw in &ordered_hwnds {
                                if Some(hwnd_raw) != top_hwnd {
                                    flush_window_paint_now(hwnd_raw);
                                }
                            }
                        }
                    }
                })
                .detach();
            }
        }

        if !background_test && any_non_minimized {
            cx.activate(true);
        }
    });

    settings_persistence.flush_now(None);
    let pending_session = unsaved_session
        .lock()
        .ok()
        .and_then(|mut guard| guard.take())
        .filter(|s| !s.all_windows().is_empty());
    session_writer.flush_now(pending_session);
    let pending_favicons = unsaved_favicons
        .lock()
        .ok()
        .and_then(|mut guard| guard.take());
    favicons_writer.flush_now(pending_favicons);
    let pending_history = shared_history
        .lock()
        .ok()
        .and_then(|mut guard| guard.take_due_snapshot(Instant::now(), true));
    history_writer.flush_now(pending_history);
    flush_shared_downloads_slot(&shared_downloads, &downloads_path_after_run);
    engine_rc.shutdown();
    if let Ok(mut guard) = shutdown_guard.lock() {
        let _ = guard.take();
    }
    if restart_requested.load(Ordering::Acquire) {
        spawn_detached_restart();
    }
}
