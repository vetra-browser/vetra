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

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }
}

pub(super) struct BrowserWindowEntry {
    pub(super) window_id: WindowId,
    pub(super) handle: WindowHandle<VetraWindow>,
    pub(super) host_id: EngineHostId,
    pub(super) snapshot: SavedWindowSession,
    pub(super) closed_via_last_tab: bool,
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
    pub(super) quitting: Arc<AtomicBool>,
    pub(super) restart_requested: Arc<AtomicBool>,
    pub(super) unsaved_session: Arc<Mutex<Option<SavedSession>>>,
    pub(super) unsaved_favicons: Arc<Mutex<Option<FaviconCache>>>,
    pub(super) shared_history: Arc<Mutex<SharedHistoryStore>>,
    pub(super) config: AppConfig,
    pub(super) tab_id_allocator: Arc<AtomicU64>,
    pub(super) next_host_id: u64,
    pub(super) windows: Vec<BrowserWindowEntry>,
    pub(super) exiting_all: bool,
    pub(super) exit_all_batch: Option<ExitAllBatch>,
    pub(super) persist_tab_history: bool,
    pub(super) last_saved_session: SavedSession,
    pub(super) recently_closed: RecentlyClosedStack,
}

impl WindowHub {
    pub(super) fn alloc_host_id(&mut self) -> EngineHostId {
        let id = EngineHostId(self.next_host_id);
        self.next_host_id += 1;
        id
    }

    pub(super) fn aggregate_session(&self) -> SavedSession {
        let persist = self.persist_tab_history;
        SavedSession::from_windows(
            self.windows
                .iter()
                .map(|entry| {
                    if persist {
                        entry.snapshot.clone()
                    } else {
                        entry.snapshot.clone().without_tab_history()
                    }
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
            match session.save_to_file(&self.config.session_path) {
                Ok(()) => {
                    self.last_saved_session = session;
                }
                Err(err) => {
                    warn!(
                        %err,
                        path = %self.config.session_path.display(),
                        "Failed to save session"
                    );
                }
            }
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
        return Some(base.clone());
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

#[allow(clippy::too_many_arguments)]
pub(super) fn open_browser_window(
    hub: Rc<RefCell<WindowHub>>,
    restored_window: Option<SavedWindowSession>,
    initial_urls: Vec<String>,
    resolved_initial_window: ResolvedInitialWindow,
    background_test: bool,
    persist_window_test: bool,
    focus_after_restart: bool,
    focus_address_bar: bool,
    cx: &mut App,
) -> gpui::Task<Option<usize>> {
    let (
        host_id,
        engine_for_window,
        quitting_for_window,
        restart_for_window,
        unsaved_fav_for_window,
        shared_history_for_window,
        tab_id_allocator,
        cfg,
        system_window_frame,
    ) = {
        let mut inner = hub.borrow_mut();
        let host_id = inner.alloc_host_id();
        let engine_for_window: Rc<dyn WebEngine> =
            Rc::new(HostEngine::new(inner.shared_engine.clone(), host_id));
        let initial_settings = AppSettings::load_from_file(&inner.config.settings_path);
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
            inner.quitting.clone(),
            inner.restart_requested.clone(),
            inner.unsaved_favicons.clone(),
            inner.shared_history.clone(),
            inner.tab_id_allocator.clone(),
            cfg,
            initial_settings.system_window_frame,
        )
    };

    let initial_window_bounds = resolved_initial_window.window_bounds;
    let open_maximized = matches!(initial_window_bounds, WindowBounds::Maximized(_));
    let hub_for_view = hub.clone();
    let hub_for_register = hub.clone();
    let initial_snapshot = restored_window.clone().unwrap_or_default();

    info!(?host_id, "Opening GPUI window");
    let open_task = cx.open_window(
        WindowOptions {
            window_bounds: Some(initial_window_bounds),
            display_id: resolved_initial_window.display_id,
            titlebar: Some(TitlebarOptions {
                title: Some(SharedString::from(APP_NAME)),
                appears_transparent: !system_window_frame,
                ..Default::default()
            }),
            window_decorations: Some(if system_window_frame {
                WindowDecorations::Server
            } else {
                WindowDecorations::Client
            }),
            focus: !background_test,
            show: !background_test,
            app_id: Some("vetra".to_string()),
            ..Default::default()
        },
        move |window, cx| {
            cx.new(|cx| {
                VetraWindow::new(
                    hub_for_view,
                    host_id,
                    tab_id_allocator,
                    restored_window,
                    engine_for_window,
                    quitting_for_window,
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
                    snapshot,
                    closed_via_last_tab: false,
                });
            }
            let hwnd_raw = handle
                .update(cx, |_, window, _| raw_window_hwnd_usize(window))
                .unwrap_or(0);
            if background_test {
                let scale_factor = handle
                    .update(cx, |_, window, _| window.scale_factor())
                    .unwrap_or(1.0);
                if persist_window_test {
                    apply_hidden_test_window_bounds(hwnd_raw, initial_window_bounds, scale_factor);
                    let _ = handle.update(cx, |view, window, cx| {
                        view.refresh_tracked_window_placement(window, cx);
                        view.stage_unsaved_session_snapshot(Instant::now());
                    });
                } else {
                    show_window_in_background_test_mode(hwnd_raw);
                }
            } else if open_maximized {
                ensure_initial_window_maximized(hwnd_raw);
                let _ = handle.update(cx, |view, window, cx| {
                    view.refresh_tracked_window_placement(window, cx);
                    view.stage_unsaved_session_snapshot(Instant::now());
                });
            } else {
                let _ = handle.update(cx, |view, _, _| {
                    view.stage_unsaved_session_snapshot(Instant::now());
                });
            }
            if focus_address_bar {
                let _ = handle.update(cx, |view, window, cx| {
                    view.focus_address_bar(window, cx);
                    cx.notify();
                });
            }
            if !background_test && focus_after_restart {
                let _ = handle.update(cx, |_, _, cx| {
                    cx.activate(true);
                });
                bring_restarted_window_to_front(hwnd_raw);
            }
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
        let hub = Rc::new(RefCell::new(WindowHub {
            shared_engine: engine_for_app.clone(),
            quitting: quitting_for_app.clone(),
            restart_requested: restart_for_app.clone(),
            unsaved_session: unsaved_for_app.clone(),
            unsaved_favicons: unsaved_favicons_for_app.clone(),
            shared_history: shared_history_for_app.clone(),
            config: AppConfig {
                theme_path: config.theme_path.clone(),
                script_path: config.script_path.clone(),
                settings_path: config.settings_path.clone(),
                session_path: config.session_path.clone(),
                app_version: config.app_version.clone(),
                initial_urls: config.initial_urls.clone(),
            },
            tab_id_allocator: Arc::new(AtomicU64::new(1)),
            next_host_id: 1,
            windows: Vec::new(),
            exiting_all: false,
            exit_all_batch: None,
            persist_tab_history,
            last_saved_session: existing_session.clone(),
            recently_closed: RecentlyClosedStack::default(),
        }));

        let hub_for_close = hub.clone();
        let favicons_path_for_close = favicons_cache_path(&config.session_path);
        let history_path_for_close = history_file_path(&config.session_path);
        let quitting_for_close = quitting_for_app.clone();
        let unsaved_fav_for_close = unsaved_favicons_for_app.clone();
        let shared_history_for_close = shared_history_for_app.clone();
        cx.on_window_closed(move |cx, window_id| {
            let (removed, remaining_browser_windows, exiting_all, shared_engine) = {
                let mut inner = hub_for_close.borrow_mut();
                let Some(pos) = inner.windows.iter().position(|w| w.window_id == window_id) else {
                    return;
                };
                let entry = inner.windows.remove(pos);
                let exiting_all = inner.exiting_all;
                if !exiting_all {
                    if inner.windows.is_empty() && entry.closed_via_last_tab {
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
                        let to_save = if inner.windows.is_empty() {
                            let snap = if inner.persist_tab_history {
                                entry.snapshot.clone()
                            } else {
                                entry.snapshot.clone().without_tab_history()
                            };
                            SavedSession::from_windows(vec![snap])
                        } else {
                            let closed_snap = if inner.persist_tab_history {
                                entry.snapshot.clone()
                            } else {
                                entry.snapshot.clone().without_tab_history()
                            };
                            inner.recently_closed.push_window(closed_snap);
                            inner.aggregate_session()
                        };
                        inner.save_session_now(to_save);
                    }
                }
                (
                    entry,
                    inner.windows.len(),
                    exiting_all,
                    inner.shared_engine.clone(),
                )
            };
            let _ = shared_engine.detach_host(removed.host_id);
            info!(
                host_id = ?removed.host_id,
                remaining = remaining_browser_windows,
                exiting_all,
                "Browser window closed"
            );
            if remaining_browser_windows == 0 {
                flush_unsaved_favicons_slot(&unsaved_fav_for_close, &favicons_path_for_close);
                flush_shared_history_slot(&shared_history_for_close, &history_path_for_close);
                quitting_for_close.store(true, Ordering::Release);
                cx.quit();
            }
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

        if let Some((first_win, first_urls, first_bounds)) = windows_to_launch.pop_front() {
            let first_task = open_browser_window(
                hub.clone(),
                first_win,
                first_urls,
                first_bounds,
                background_test,
                persist_window_test,
                focus_after_restart && windows_to_launch.is_empty(),
                false,
                cx,
            );
            if windows_to_launch.is_empty() {
                first_task.detach();
            } else {
                let hub_for_launch = hub.clone();
                cx.spawn(async move |cx| {
                    let first_hwnd = first_task.await;
                    for (restored_win, urls, resolved_initial_window) in windows_to_launch {
                        let next_task = cx.update(|app| {
                            open_browser_window(
                                hub_for_launch.clone(),
                                restored_win,
                                urls,
                                resolved_initial_window,
                                background_test,
                                persist_window_test,
                                false,
                                false,
                                app,
                            )
                        });
                        let _ = next_task.await;
                    }
                    if !background_test
                        && focus_after_restart
                        && let Some(hwnd_raw) = first_hwnd
                    {
                        cx.update(|app| app.activate(true));
                        bring_restarted_window_to_front(hwnd_raw);
                    }
                })
                .detach();
            }
        }

        if !background_test {
            cx.activate(true);
        }
    });

    flush_unsaved_session_slot(&unsaved_session, &session_path_after_run);
    flush_unsaved_favicons_slot(&unsaved_favicons, &favicons_path_after_run);
    flush_shared_history_slot(&shared_history, &history_path_after_run);
    engine_rc.shutdown();
    if restart_requested.load(Ordering::Acquire) {
        spawn_detached_restart();
    }
}
