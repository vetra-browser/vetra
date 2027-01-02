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

#[expect(
    clippy::struct_excessive_bools,
    reason = "tracks independent window role and close-cause flags"
)]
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
    pub(super) shared_bookmarks: Arc<Mutex<SharedBookmarksStore>>,
    pub(super) shared_downloads: Arc<Mutex<SharedDownloadsStore>>,
    pub(super) anonymous_downloads: Arc<Mutex<SharedDownloadsStore>>,
    pub(super) settings_persistence: Arc<SettingsPersistence>,
    pub(super) background_executor: gpui::BackgroundExecutor,
    pub(super) session_writer: Arc<CoalescedBackgroundWriter<SavedSession>>,
    pub(super) favicons_writer: Arc<CoalescedBackgroundWriter<FaviconCache>>,
    pub(super) history_writer: Arc<CoalescedBackgroundWriter<BrowsingHistory>>,
    pub(super) bookmarks_writer: Arc<CoalescedBackgroundWriter<vetra_core::BookmarkStore>>,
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

#[expect(
    clippy::struct_excessive_bools,
    reason = "independent window placement, test-mode, focus, and presentation flags"
)]
struct OpenedWindowPresentation {
    host_id: EngineHostId,
    initial_window_bounds: WindowBounds,
    open_maximized: bool,
    open_minimized: bool,
    background_test: bool,
    persist_window_test: bool,
    focus_window: bool,
    paint_immediately: bool,
    focus_after_restart: bool,
    focus_address_bar: bool,
    is_popup_window: bool,
    is_anonymous: bool,
    defer_show: bool,
}

fn apply_opened_window_placement_and_visibility(
    handle: WindowHandle<VetraWindow>,
    hwnd_raw: usize,
    scale_factor: f32,
    p: &OpenedWindowPresentation,
    cx: &mut gpui::AsyncApp,
) {
    if p.background_test {
        if p.persist_window_test {
            apply_hidden_test_window_bounds(
                hwnd_raw,
                p.initial_window_bounds,
                p.open_minimized,
                scale_factor,
            );
            let _ = handle.update(cx, |view, window, cx| {
                view.refresh_tracked_window_placement(window, cx);
                view.stage_unsaved_session_snapshot(Instant::now());
            });
        } else {
            show_window_in_background_test_mode(hwnd_raw);
            let _ = handle.update(cx, |view, window, cx| {
                view.pending_paint_flush.store(true, Ordering::Release);
                window.refresh();
                cx.notify();
            });
        }
    } else if p.open_minimized {
        if cfg!(target_os = "windows") {
            ensure_initial_window_minimized(hwnd_raw, p.initial_window_bounds, scale_factor);
        } else {
            let _ = handle.update(cx, |_, window, _| window.minimize_window());
        }
        let _ = handle.update(cx, |view, window, cx| {
            view.refresh_tracked_window_placement(window, cx);
            view.stage_unsaved_session_snapshot(Instant::now());
        });
    } else {
        if !p.defer_show && p.open_maximized {
            ensure_initial_window_maximized(hwnd_raw, p.initial_window_bounds, scale_factor);
        }
        let _ = handle.update(cx, |view, window, cx| {
            if !p.defer_show && p.open_maximized {
                view.refresh_tracked_window_placement(window, cx);
            }
            view.stage_unsaved_session_snapshot(Instant::now());
            view.pending_paint_flush.store(true, Ordering::Release);
            window.refresh();
            cx.notify();
        });
    }
}

fn finalize_opened_browser_window(
    handle: WindowHandle<VetraWindow>,
    hub: &Rc<RefCell<WindowHub>>,
    initial_snapshot: SavedWindowSession,
    p: &OpenedWindowPresentation,
    cx: &mut gpui::AsyncApp,
) -> Option<usize> {
    let window_id = handle.window_id();
    let (hwnd_raw, scale_factor) = handle
        .update(cx, |_, window, _| {
            (raw_window_hwnd_usize(window), window.scale_factor())
        })
        .unwrap_or((0, 1.0));
    {
        let mut inner = hub.borrow_mut();
        let snapshot = if inner.persist_tab_history {
            initial_snapshot
        } else {
            initial_snapshot.without_tab_history()
        };
        inner.windows.push(BrowserWindowEntry {
            window_id,
            handle,
            host_id: p.host_id,
            hwnd_raw,
            snapshot,
            closed_via_last_tab: false,
            closed_via_tab_transfer: false,
            is_popup: p.is_popup_window,
            is_anonymous: p.is_anonymous,
        });
    }
    if p.is_anonymous && hwnd_raw != 0 {
        apply_anonymous_window_privacy(hwnd_raw);
    }
    apply_opened_window_placement_and_visibility(handle, hwnd_raw, scale_factor, p, cx);
    if p.focus_address_bar {
        let _ = handle.update(cx, |view, window, cx| {
            view.focus_address_bar(window, cx);
            cx.notify();
        });
    }
    if !p.defer_show && !p.background_test && !p.open_minimized {
        if p.paint_immediately {
            flush_window_paint_now(hwnd_raw);
        }
        if p.focus_after_restart {
            let _ = handle.update(cx, |_, _, cx| cx.activate(true));
            bring_restarted_window_to_front(hwnd_raw);
        } else if p.focus_window {
            activate_browser_window(hwnd_raw);
        }
        if p.focus_window {
            let _ = handle.update(cx, |view, window, cx| {
                view.focus_handle.focus(window, cx);
                if view.address.focused {
                    let _ = view.engine.focus_host();
                }
            });
        }
    }
    tracing::debug!(
        host_id = ?p.host_id,
        hwnd = hwnd_raw,
        open_maximized = p.open_maximized,
        open_minimized = p.open_minimized,
        focus_window = p.focus_window,
        paint_immediately = p.paint_immediately,
        focus_after_restart = p.focus_after_restart,
        "GPUI window opened"
    );
    info!(host_id = ?p.host_id, "GPUI window opened");
    (hwnd_raw != 0).then_some(hwnd_raw)
}

struct PreparedBrowserWindowLaunch {
    host_id: EngineHostId,
    engine_for_window: Rc<dyn WebEngine>,
    restart_for_window: Arc<AtomicBool>,
    unsaved_fav_for_window: Arc<Mutex<Option<FaviconCache>>>,
    shared_history_for_window: Arc<Mutex<SharedHistoryStore>>,
    shared_bookmarks_for_window: Arc<Mutex<SharedBookmarksStore>>,
    tab_id_allocator: Arc<AtomicU64>,
    cfg: AppConfig,
    system_window_frame: bool,
    initial_title: String,
}

fn prepare_browser_window_launch(
    hub: &Rc<RefCell<WindowHub>>,
    initial_urls: Vec<String>,
    is_anonymous: bool,
) -> PreparedBrowserWindowLaunch {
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
    PreparedBrowserWindowLaunch {
        host_id,
        engine_for_window,
        restart_for_window: inner.restart_requested.clone(),
        unsaved_fav_for_window: inner.unsaved_favicons.clone(),
        shared_history_for_window: inner.shared_history.clone(),
        shared_bookmarks_for_window: inner.shared_bookmarks.clone(),
        tab_id_allocator: inner.tab_id_allocator.clone(),
        cfg,
        system_window_frame: initial_settings.system_window_frame,
        initial_title,
    }
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "independent browser window creation, test-mode, focus, and presentation flags"
)]
pub(super) struct OpenBrowserWindowSpec {
    pub(super) restored_window: Option<SavedWindowSession>,
    pub(super) adopted_tab: Option<(Tab, bool)>,
    pub(super) initial_urls: Vec<String>,
    pub(super) resolved_initial_window: ResolvedInitialWindow,
    pub(super) background_test: bool,
    pub(super) persist_window_test: bool,
    pub(super) focus_window: bool,
    pub(super) paint_immediately: bool,
    pub(super) focus_after_restart: bool,
    pub(super) focus_address_bar: bool,
    pub(super) is_popup_window: bool,
    pub(super) is_anonymous: bool,
    pub(super) defer_show: bool,
}

pub(super) fn open_browser_window(
    hub: &Rc<RefCell<WindowHub>>,
    spec: OpenBrowserWindowSpec,
    cx: &mut App,
) -> gpui::Task<Option<usize>> {
    let OpenBrowserWindowSpec {
        restored_window,
        adopted_tab,
        initial_urls,
        resolved_initial_window,
        background_test,
        persist_window_test,
        focus_window,
        paint_immediately,
        focus_after_restart,
        focus_address_bar,
        is_popup_window,
        is_anonymous,
        defer_show,
    } = spec;
    let launch = prepare_browser_window_launch(hub, initial_urls, is_anonymous);
    let host_id = launch.host_id;
    let initial_window_bounds = resolved_initial_window.window_bounds;
    let pres = OpenedWindowPresentation {
        host_id,
        initial_window_bounds,
        open_maximized: matches!(initial_window_bounds, WindowBounds::Maximized(_)),
        open_minimized: resolved_initial_window.minimized,
        background_test,
        persist_window_test,
        focus_window,
        paint_immediately,
        focus_after_restart,
        focus_address_bar,
        is_popup_window,
        is_anonymous,
        defer_show,
    };
    let hub_for_view = hub.clone();
    let hub_for_register = hub.clone();
    let initial_snapshot = restored_window.clone().unwrap_or_default();

    info!(?host_id, is_anonymous, "Opening GPUI window");
    let open_task = cx.open_window(
        browser_window_options(BrowserWindowOptionsSpec {
            resolved_initial_window,
            system_window_frame: launch.system_window_frame,
            background_test,
            focus_window,
            defer_show,
            title: launch.initial_title.into(),
        }),
        move |window, cx| {
            cx.new(|cx| {
                VetraWindow::new(
                    hub_for_view,
                    host_id,
                    launch.tab_id_allocator,
                    restored_window.as_ref(),
                    adopted_tab,
                    is_popup_window,
                    is_anonymous,
                    launch.engine_for_window,
                    launch.restart_for_window,
                    launch.unsaved_fav_for_window,
                    launch.shared_history_for_window,
                    launch.shared_bookmarks_for_window,
                    launch.cfg,
                    window,
                    cx,
                )
            })
        },
    );
    cx.spawn(async move |cx| match open_task.await {
        Ok(handle) => {
            finalize_opened_browser_window(handle, &hub_for_register, initial_snapshot, &pres, cx)
        }
        Err(err) => {
            tracing::error!(%err, ?host_id, "Failed to open GPUI window");
            None
        }
    })
}

fn handle_browser_window_closed(
    cx: &mut App,
    window_id: gpui::WindowId,
    hub: &Rc<RefCell<WindowHub>>,
    quitting: &Arc<AtomicBool>,
    downloads_path: &std::path::Path,
) {
    let (
        removed,
        remaining_browser_windows,
        exiting_all,
        shared_engine,
        settings_persist,
        session_writer,
        favicons_writer,
        history_writer,
        bookmarks_writer,
        unsaved_fav,
        shared_history,
        shared_bookmarks,
        shared_downloads,
    ) = {
        let mut inner = hub.borrow_mut();
        let Some(pos) = inner.windows.iter().position(|w| w.window_id == window_id) else {
            return;
        };
        let entry = inner.windows.remove(pos);
        let exiting_all = inner.exiting_all;
        record_closed_window_session_state(&mut inner, &entry, exiting_all);
        if inner.windows.is_empty() {
            inner.acquire_shutdown_guard();
        }
        (
            entry,
            inner.windows.len(),
            exiting_all,
            inner.shared_engine.clone(),
            inner.settings_persistence.clone(),
            inner.session_writer.clone(),
            inner.favicons_writer.clone(),
            inner.history_writer.clone(),
            inner.bookmarks_writer.clone(),
            inner.unsaved_favicons.clone(),
            inner.shared_history.clone(),
            inner.shared_bookmarks.clone(),
            inner.shared_downloads.clone(),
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
        settings_persist.flush_now(None);
        session_writer.flush_now(None);
        let pending_fav = unsaved_fav.lock().ok().and_then(|mut g| g.take());
        favicons_writer.flush_now(pending_fav);
        let pending_history = shared_history
            .lock()
            .ok()
            .and_then(|mut g| g.take_due_snapshot(Instant::now(), true));
        history_writer.flush_now(pending_history);
        let pending_bookmarks = shared_bookmarks
            .lock()
            .ok()
            .and_then(|mut g| g.take_due_snapshot(true));
        bookmarks_writer.flush_now(pending_bookmarks);
        flush_shared_downloads_slot(&shared_downloads, downloads_path);
    }
    let quitting_flag = quitting.clone();
    cx.spawn(async move |cx| {
        shared_engine.tick();
        if remaining_browser_windows == 0 {
            quitting_flag.store(true, Ordering::Release);
            cx.update(|app| app.quit());
        }
    })
    .detach();
}

fn record_closed_window_session_state(
    inner: &mut WindowHub,
    entry: &BrowserWindowEntry,
    exiting_all: bool,
) {
    if entry.is_anonymous {
        let remaining_anonymous = inner.windows.iter().filter(|w| w.is_anonymous).count();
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
        return;
    }
    if exiting_all || entry.is_popup {
        return;
    }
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
                Ok(()) => inner.last_saved_session = empty_session,
                Err(err) => warn!(
                    %err,
                    path = %inner.config.session_path.display(),
                    "Failed to clear session after closing last tab"
                ),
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

type PumpWindowTarget = (
    WindowHandle<VetraWindow>,
    usize,
    f32,
    Arc<AtomicBool>,
    (usize, Arc<AtomicBool>),
    Vec<usize>,
);

pub(super) fn collect_active_popup_paint_hwnds(view: &VetraWindow) -> Vec<usize> {
    let mut popups = Vec::with_capacity(view.close_confirm.active_popup_hwnds.len() + 12);
    for h in [
        if view.chrome_metrics.left_overlay.visible {
            view.chrome_metrics.left_overlay.hwnd
        } else {
            0
        },
        if view.chrome_metrics.right_overlay.visible {
            view.chrome_metrics.right_overlay.hwnd
        } else {
            0
        },
        view.toolbar.bar_hwnd,
        view.toolbar.closing_bar_hwnd,
        view.toolbar.drag_ghost_hwnd,
        view.close_confirm.hwnd,
        view.close_confirm.closing_hwnd,
        view.js_dialogs.hwnd,
        view.js_dialogs.closing_hwnd,
        view.find_bar.closing_hwnd,
        view.bookmark_popup.closing_hwnd,
        view.page_context_menu.closing_hwnd,
        view.page_context_menu.closing_submenu_hwnd,
    ] {
        if h != 0 {
            popups.push(h);
        }
    }
    popups.extend(
        view.close_confirm
            .active_popup_hwnds
            .iter()
            .copied()
            .filter(|&h| h != 0),
    );
    popups
}

fn collect_pump_window_targets(
    app: &App,
    hub: &Rc<RefCell<WindowHub>>,
) -> (Vec<PumpWindowTarget>, bool, bool, Option<Instant>) {
    let reduce_motion = app.reduce_motion();
    let mut inner = hub.borrow_mut();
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
                    if view.close_confirm.active_close_batch.is_some()
                        && view.close_confirm.active_before_unload_tab.is_none()
                    {
                        any_batch = true;
                    }
                    let popups = collect_active_popup_paint_hwnds(view);
                    (
                        entry.handle,
                        view.window_hwnd.load(Ordering::Relaxed),
                        f32::from_bits(view.window_scale_bits.load(Ordering::Relaxed)),
                        view.pending_paint_flush.clone(),
                        (
                            view.find_bar.hwnd,
                            view.find_bar.pending_paint_flush.clone(),
                        ),
                        popups,
                    )
                })
                .ok()
        })
        .collect();
    (targets, any_anim, any_batch, boost_until)
}

fn spawn_shared_engine_pump(
    cx: &mut App,
    engine: Rc<dyn WebEngine>,
    hub: Rc<RefCell<WindowHub>>,
    pump_wake: Arc<PumpWakeSignal>,
    quitting: Arc<AtomicBool>,
) {
    engine.set_pump_wake_signal(Some(pump_wake.clone()));
    cx.spawn(async move |cx| {
        let bg_executor = cx.background_executor().clone();
        let mut max_pump_interval = IDLE_PUMP_INTERVAL;
        let mut high_res_timer_guard: Option<HighResTimerGuard> = None;
        let mut cached_cursor_polls: HashMap<usize, (Instant, Option<ClientCursorPoll>)> =
            HashMap::new();
        loop {
            wait_for_next_pump_turn(&pump_wake, &bg_executor, max_pump_interval).await;
            if quitting.load(Ordering::Acquire) {
                break;
            }
            pump_wake.begin_tick();
            engine.tick();
            pump_wake.end_tick();
            if quitting.load(Ordering::Acquire) {
                break;
            }
            let (targets, any_animating, any_close_batch, boost_until) =
                cx.update(|app| collect_pump_window_targets(app, &hub));
            let now_poll = Instant::now();
            max_pump_interval =
                resolve_pump_max_interval(any_animating, any_close_batch, boost_until, now_poll);
            if max_pump_interval == FAST_ANIMATION_PUMP_INTERVAL {
                if high_res_timer_guard.is_none() {
                    high_res_timer_guard = Some(HighResTimerGuard::acquire());
                }
            } else {
                high_res_timer_guard = None;
            }
            for &(handle, hwnd_raw, scale, _, _, _) in &targets {
                if quitting.load(Ordering::Acquire) {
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
            if !quitting.load(Ordering::Acquire) && !targets.is_empty() {
                let mut windows_to_paint = Vec::with_capacity(targets.len() * 2);
                for &(_, h, _, ref pending, (find_bar_hwnd, ref find_bar_pending), ref popups) in
                    &targets
                {
                    push_unique_paint_target(
                        &mut windows_to_paint,
                        h,
                        pending.load(Ordering::Acquire),
                    );
                    if find_bar_hwnd != 0 {
                        push_unique_paint_target(
                            &mut windows_to_paint,
                            find_bar_hwnd,
                            find_bar_pending.swap(false, Ordering::AcqRel),
                        );
                    }
                    for &popup_hwnd in popups {
                        push_unique_paint_target(&mut windows_to_paint, popup_hwnd, false);
                    }
                }
                update_non_minimized_windows(&windows_to_paint);
                flush_staged_customize_overlay_syncs();
            }
        }
        drop(high_res_timer_guard);
        engine.set_pump_wake_signal(None);
    })
    .detach();
}

struct PendingStartupWindow {
    order_idx: usize,
    saved_z: Option<usize>,
    hwnd: usize,
    resolved: ResolvedInitialWindow,
    is_maximized: bool,
    is_top: bool,
    defer_show: bool,
}

fn reveal_startup_windows_in_z_order(
    hub: &Rc<RefCell<WindowHub>>,
    pending_windows: &[PendingStartupWindow],
    background_test: bool,
    focus_after_restart: bool,
    cx: &mut gpui::AsyncApp,
) {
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
    let mut restack_entries: Vec<(usize, usize, usize)> = Vec::with_capacity(pending_windows.len());
    for item in pending_windows {
        let target_key = (item.saved_z.unwrap_or(usize::MAX), item.order_idx);
        if !background_test && item.defer_show {
            if !item.is_top {
                set_window_cloaked(item.hwnd, true);
                cloaked_hwnds.push(item.hwnd);
            }
            let insert_after = plan_startup_insert_after(&shown_non_minimized, target_key);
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
    let ordered_hwnds: Vec<usize> = restack_entries.into_iter().map(|(_, _, h)| h).collect();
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

type StartupWindowQueue = std::collections::VecDeque<(
    Option<SavedWindowSession>,
    Vec<String>,
    ResolvedInitialWindow,
)>;

fn build_startup_window_queue(
    cx: &App,
    config: &AppConfig,
    existing_session: &SavedSession,
    initial_settings: &AppSettings,
    background_test: bool,
    persist_window_test: bool,
) -> StartupWindowQueue {
    let saved_windows = existing_session.all_windows();
    let windows_to_open: Vec<Option<SavedWindowSession>> =
        if initial_settings.restore_previous_tabs && !saved_windows.is_empty() {
            saved_windows.into_iter().map(Some).collect()
        } else {
            vec![None]
        };

    windows_to_open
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
        .collect()
}

#[derive(Clone, Copy)]
struct FirstStartupWindowMeta {
    z_order: Option<usize>,
    is_top: bool,
    defer_show: bool,
    bounds: ResolvedInitialWindow,
}

#[expect(
    clippy::too_many_arguments,
    reason = "window factory forwards shared hub state, profile paths, and initial window options"
)]
fn spawn_multi_window_startup_reveal(
    cx: &mut App,
    hub: Rc<RefCell<WindowHub>>,
    first_task: gpui::Task<Option<usize>>,
    first_meta: FirstStartupWindowMeta,
    remaining_windows: StartupWindowQueue,
    top_launch_idx: Option<usize>,
    background_test: bool,
    persist_window_test: bool,
    focus_after_restart: bool,
) {
    cx.spawn(async move |cx| {
        let mut pending_windows: Vec<PendingStartupWindow> = Vec::new();
        let first_hwnd = first_task.await;
        if !first_meta.bounds.minimized
            && let Some(hwnd) = first_hwnd
        {
            pending_windows.push(PendingStartupWindow {
                order_idx: 0,
                saved_z: first_meta.z_order,
                hwnd,
                resolved: first_meta.bounds,
                is_maximized: matches!(first_meta.bounds.window_bounds, WindowBounds::Maximized(_)),
                is_top: first_meta.is_top,
                defer_show: first_meta.defer_show,
            });
        }
        for (order_idx, (restored_win, urls, resolved_initial_window)) in
            (1usize..).zip(remaining_windows)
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
                    &hub,
                    OpenBrowserWindowSpec {
                        restored_window: restored_win,
                        adopted_tab: None,
                        initial_urls: urls,
                        resolved_initial_window,
                        background_test,
                        persist_window_test,
                        focus_window: is_top,
                        paint_immediately: is_top,
                        focus_after_restart: false,
                        focus_address_bar: false,
                        is_popup_window: false,
                        is_anonymous: false,
                        defer_show,
                    },
                    app,
                )
            });
            if !is_minimized && let Some(hwnd) = next_task.await {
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
            reveal_startup_windows_in_z_order(
                &hub,
                &pending_windows,
                background_test,
                focus_after_restart,
                cx,
            );
        }
    })
    .detach();
}

fn launch_startup_windows(
    cx: &mut App,
    hub: &Rc<RefCell<WindowHub>>,
    config: &AppConfig,
    existing_session: &SavedSession,
    initial_settings: &AppSettings,
    background_test: bool,
    persist_window_test: bool,
) {
    let focus_after_restart = !background_test && std::env::var_os("VETRA_RESTART_FOCUS").is_some();
    let mut windows_to_launch = build_startup_window_queue(
        cx,
        config,
        existing_session,
        initial_settings,
        background_test,
        persist_window_test,
    );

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
        let first_z_order = first_win
            .as_ref()
            .and_then(|w| w.window.as_ref())
            .and_then(|p| p.z_order);
        let first_is_top = top_launch_idx == Some(0);
        let first_defer_show = is_multi_window && !background_test && !first_minimized;
        let first_task = open_browser_window(
            hub,
            OpenBrowserWindowSpec {
                restored_window: first_win,
                adopted_tab: None,
                initial_urls: first_urls,
                resolved_initial_window: first_bounds,
                background_test,
                persist_window_test,
                focus_window: first_is_top,
                paint_immediately: first_is_top || !is_multi_window,
                focus_after_restart: focus_after_restart && !is_multi_window,
                focus_address_bar: false,
                is_popup_window: false,
                is_anonymous: false,
                defer_show: first_defer_show,
            },
            cx,
        );
        if is_multi_window {
            spawn_multi_window_startup_reveal(
                cx,
                hub.clone(),
                first_task,
                FirstStartupWindowMeta {
                    z_order: first_z_order,
                    is_top: first_is_top,
                    defer_show: first_defer_show,
                    bounds: first_bounds,
                },
                windows_to_launch,
                top_launch_idx,
                background_test,
                persist_window_test,
                focus_after_restart,
            );
        } else {
            first_task.detach();
        }
    }

    if !background_test && any_non_minimized {
        cx.activate(true);
    }
}

#[derive(Clone)]
struct AppPersistenceStores {
    quitting: Arc<AtomicBool>,
    restart_requested: Arc<AtomicBool>,
    shutdown_guard: Arc<Mutex<Option<vetra_core::ProfileShutdownGuard>>>,
    unsaved_session: Arc<Mutex<Option<SavedSession>>>,
    unsaved_favicons: Arc<Mutex<Option<FaviconCache>>>,
    shared_history: Arc<Mutex<SharedHistoryStore>>,
    shared_bookmarks: Arc<Mutex<SharedBookmarksStore>>,
    shared_downloads: Arc<Mutex<SharedDownloadsStore>>,
    anonymous_downloads: Arc<Mutex<SharedDownloadsStore>>,
    downloads_path: PathBuf,
    settings_persistence: Arc<SettingsPersistence>,
    session_writer: Arc<CoalescedBackgroundWriter<SavedSession>>,
    favicons_writer: Arc<CoalescedBackgroundWriter<FaviconCache>>,
    history_writer: Arc<CoalescedBackgroundWriter<BrowsingHistory>>,
    bookmarks_writer: Arc<CoalescedBackgroundWriter<vetra_core::BookmarkStore>>,
}

fn init_app_persistence_stores(
    config: &AppConfig,
    engine_rc: &Rc<dyn WebEngine>,
) -> AppPersistenceStores {
    let session_path = config.session_path.clone();
    let favicons_path = favicons_cache_path(&session_path);
    let history_path = history_file_path(&session_path);
    let initial_history_settings = AppSettings::load_from_file(&config.settings_path);
    let mut loaded_history = BrowsingHistory::load_from_file(&history_path);
    if initial_history_settings.history_retention != HistoryRetention::Never
        && loaded_history.apply_retention(
            initial_history_settings.history_retention,
            current_unix_ms(),
        ) > 0
    {
        let _ = loaded_history.save_to_file(&history_path);
    }
    let downloads_path = downloads_file_path(&session_path);
    let loaded_downloads = vetra_core::DownloadHistory::load_from_file(&downloads_path);
    let bookmarks_path = bookmarks_file_path(&session_path);
    let loaded_bookmarks = vetra_core::BookmarkStore::load_from_file(&bookmarks_path);
    engine_rc.set_download_preferences(
        initial_history_settings.downloads_dir.clone(),
        initial_history_settings.ask_where_to_save_downloads,
    );
    AppPersistenceStores {
        quitting: Arc::new(AtomicBool::new(false)),
        restart_requested: Arc::new(AtomicBool::new(false)),
        shutdown_guard: Arc::new(Mutex::new(None)),
        unsaved_session: Arc::new(Mutex::new(None)),
        unsaved_favicons: Arc::new(Mutex::new(None)),
        shared_history: Arc::new(Mutex::new(SharedHistoryStore::new(loaded_history))),
        shared_bookmarks: Arc::new(Mutex::new(SharedBookmarksStore::new(loaded_bookmarks))),
        shared_downloads: Arc::new(Mutex::new(SharedDownloadsStore::new(loaded_downloads))),
        anonymous_downloads: Arc::new(Mutex::new(SharedDownloadsStore::default())),
        downloads_path,
        settings_persistence: SettingsPersistence::new(config.settings_path.clone()),
        session_writer: CoalescedBackgroundWriter::new(
            session_path,
            "session",
            SavedSession::save_to_file,
        ),
        favicons_writer: CoalescedBackgroundWriter::new(
            favicons_path,
            "favicon cache",
            FaviconCache::save_to_file,
        ),
        history_writer: CoalescedBackgroundWriter::new(
            history_path,
            "browsing history",
            BrowsingHistory::save_to_file,
        ),
        bookmarks_writer: CoalescedBackgroundWriter::new(
            bookmarks_path,
            "bookmarks",
            vetra_core::BookmarkStore::save_to_file,
        ),
    }
}

fn flush_app_persistence_and_shutdown(
    stores: &AppPersistenceStores,
    engine_rc: &Rc<dyn WebEngine>,
) {
    stores.settings_persistence.flush_now(None);
    let pending_session = stores
        .unsaved_session
        .lock()
        .ok()
        .and_then(|mut guard| guard.take())
        .filter(|s| !s.all_windows().is_empty());
    stores.session_writer.flush_now(pending_session);
    let pending_favicons = stores
        .unsaved_favicons
        .lock()
        .ok()
        .and_then(|mut guard| guard.take());
    stores.favicons_writer.flush_now(pending_favicons);
    let pending_history = stores
        .shared_history
        .lock()
        .ok()
        .and_then(|mut guard| guard.take_due_snapshot(Instant::now(), true));
    stores.history_writer.flush_now(pending_history);
    let pending_bookmarks = stores
        .shared_bookmarks
        .lock()
        .ok()
        .and_then(|mut guard| guard.take_due_snapshot(true));
    stores.bookmarks_writer.flush_now(pending_bookmarks);
    flush_shared_downloads_slot(&stores.shared_downloads, &stores.downloads_path);
    engine_rc.shutdown();
    if let Ok(mut guard) = stores.shutdown_guard.lock() {
        let _ = guard.take();
    }
    if stores.restart_requested.load(Ordering::Acquire) {
        spawn_detached_restart();
    }
}

fn build_startup_window_hub(
    engine_for_app: &Rc<dyn WebEngine>,
    stores: &AppPersistenceStores,
    config: &AppConfig,
    existing_session: &SavedSession,
    persist_tab_history: bool,
    pump_wake: &Arc<PumpWakeSignal>,
    cx: &App,
) -> Rc<RefCell<WindowHub>> {
    let tab_id_allocator = Arc::new(AtomicU64::new(1));
    engine_for_app.set_tab_id_allocator(tab_id_allocator.clone());
    let permissions_path = permissions_file_path(&config.session_path);
    let initial_site_permissions = SitePermissions::load_from_file(&permissions_path);
    engine_for_app.sync_all_site_permissions(false, &initial_site_permissions);
    Rc::new(RefCell::new(WindowHub {
        shared_engine: engine_for_app.clone(),
        restart_requested: stores.restart_requested.clone(),
        shutdown_guard: stores.shutdown_guard.clone(),
        unsaved_session: stores.unsaved_session.clone(),
        unsaved_favicons: stores.unsaved_favicons.clone(),
        shared_history: stores.shared_history.clone(),
        shared_bookmarks: stores.shared_bookmarks.clone(),
        shared_downloads: stores.shared_downloads.clone(),
        anonymous_downloads: stores.anonymous_downloads.clone(),
        settings_persistence: stores.settings_persistence.clone(),
        background_executor: cx.background_executor().clone(),
        session_writer: stores.session_writer.clone(),
        favicons_writer: stores.favicons_writer.clone(),
        history_writer: stores.history_writer.clone(),
        bookmarks_writer: stores.bookmarks_writer.clone(),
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
    }))
}

#[cfg(test)]
pub(super) fn register_test_vetra_window(view: &VetraWindow, handle: WindowHandle<VetraWindow>) {
    view.window_hub
        .borrow_mut()
        .windows
        .push(BrowserWindowEntry {
            window_id: handle.window_id(),
            handle,
            host_id: view.host_id,
            hwnd_raw: 0,
            snapshot: SavedWindowSession::default(),
            closed_via_last_tab: false,
            closed_via_tab_transfer: false,
            is_popup: false,
            is_anonymous: view.is_anonymous,
        });
}

#[cfg(test)]
pub(super) fn create_test_vetra_window(
    config: AppConfig,
    initial_bookmarks: Option<vetra_core::BookmarkStore>,
    window: &mut Window,
    cx: &mut Context<VetraWindow>,
) -> VetraWindow {
    let engine_rc: Rc<dyn WebEngine> = Rc::new(vetra_engine::StubEngine::default());
    let stores = init_app_persistence_stores(&config, &engine_rc);
    if let Some(store) = initial_bookmarks
        && let Ok(mut guard) = stores.shared_bookmarks.lock()
    {
        guard.store = store;
    }
    let pump_wake = PumpWakeSignal::new();
    let window_hub = build_startup_window_hub(
        &engine_rc,
        &stores,
        &config,
        &SavedSession::default(),
        false,
        &pump_wake,
        cx,
    );
    let tab_id_allocator = window_hub.borrow().tab_id_allocator.clone();
    let host_id = window_hub.borrow_mut().alloc_host_id();
    VetraWindow::new(
        window_hub,
        host_id,
        tab_id_allocator,
        None,
        None,
        false,
        false,
        engine_rc,
        stores.restart_requested.clone(),
        stores.unsaved_favicons.clone(),
        stores.shared_history.clone(),
        stores.shared_bookmarks.clone(),
        config,
        window,
        cx,
    )
}

pub fn run_app(engine: Box<dyn WebEngine>, config: AppConfig) {
    // Keep a handle to the engine outside GPUI's run loop so `CefEngine::shutdown()`
    // never runs mid-loop and consumes GPUI's `WM_QUIT` message.
    let engine_rc: Rc<dyn WebEngine> = Rc::from(engine);
    let stores = init_app_persistence_stores(&config, &engine_rc);
    let engine_for_app = engine_rc.clone();
    let stores_for_app = stores.clone();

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
        let hub = build_startup_window_hub(
            &engine_for_app,
            &stores_for_app,
            &config,
            &existing_session,
            persist_tab_history,
            &pump_wake,
            cx,
        );

        let hub_for_close = hub.clone();
        let downloads_path_for_close = downloads_file_path(&config.session_path);
        let quitting_for_close = stores_for_app.quitting.clone();
        cx.on_window_closed(move |cx, window_id| {
            handle_browser_window_closed(
                cx,
                window_id,
                &hub_for_close,
                &quitting_for_close,
                &downloads_path_for_close,
            );
        })
        .detach();

        spawn_shared_engine_pump(
            cx,
            engine_for_app.clone(),
            hub.clone(),
            pump_wake,
            stores_for_app.quitting.clone(),
        );
        launch_startup_windows(
            cx,
            &hub,
            &config,
            &existing_session,
            &initial_settings,
            background_test,
            persist_window_test,
        );
    });

    flush_app_persistence_and_shutdown(&stores, &engine_rc);
}
