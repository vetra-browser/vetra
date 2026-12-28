use super::*;
use std::collections::VecDeque;

pub(super) const STARTUP_ACTIVE_HEAD_START_MAX: Duration = Duration::from_millis(1000);
pub(super) const STARTUP_BG_INTER_TAB_GAP: Duration = Duration::from_millis(120);
pub(super) const STARTUP_BG_IN_FLIGHT_MAX: Duration = Duration::from_millis(900);
pub(super) const STARTUP_NO_LOAD_EVENT_FALLBACK: Duration = Duration::from_millis(220);

#[derive(Debug, Clone, Copy)]
struct TrackedStartupLoad {
    tab_id: TabId,
    started_at: Instant,
    saw_loading_true: bool,
}

/// Staggers initial background web-tab process creation after opening/restoring a multi-tab
/// browser window so Frame 0 only creates the active tab's renderer, while immediately promoting
/// any queued tab clicked or activated out of order by the user.
#[derive(Debug, Default)]
pub(super) struct StartupLoadQueue {
    armed_at: Option<Instant>,
    priority_tab: Option<TrackedStartupLoad>,
    in_flight_bg: Option<TrackedStartupLoad>,
    last_step_finished_at: Option<Instant>,
    pending: VecDeque<TabId>,
}

impl StartupLoadQueue {
    pub(super) fn new(pending_ids: impl IntoIterator<Item = TabId>) -> Self {
        let mut pending = VecDeque::new();
        for id in pending_ids {
            if !pending.contains(&id) {
                pending.push_back(id);
            }
        }
        Self {
            armed_at: None,
            priority_tab: None,
            in_flight_bg: None,
            last_step_finished_at: None,
            pending,
        }
    }

    pub(super) fn arm(&mut self, active_web_tab: Option<TabId>, now: Instant) {
        self.armed_at = Some(now);
        if let Some(active_id) = active_web_tab {
            if let Some(pos) = self.pending.iter().position(|&id| id == active_id) {
                self.pending.remove(pos);
            }
            self.priority_tab = Some(TrackedStartupLoad {
                tab_id: active_id,
                started_at: now,
                saw_loading_true: false,
            });
            self.last_step_finished_at = None;
        } else {
            self.priority_tab = None;
            self.last_step_finished_at = Some(now);
        }
    }

    pub(super) fn contains_pending(&self, id: TabId) -> bool {
        self.pending.contains(&id)
    }

    pub(super) fn remove(&mut self, id: TabId) -> bool {
        let removed = if let Some(pos) = self.pending.iter().position(|&queued| queued == id) {
            self.pending.remove(pos);
            true
        } else {
            false
        };
        if self.priority_tab.is_some_and(|t| t.tab_id == id) {
            self.priority_tab = None;
        }
        if self.in_flight_bg.is_some_and(|t| t.tab_id == id) {
            self.in_flight_bg = None;
        }
        removed
    }

    pub(super) fn promote_on_activate(&mut self, id: TabId, now: Instant) -> bool {
        let was_pending = if let Some(pos) = self.pending.iter().position(|&queued| queued == id) {
            self.pending.remove(pos);
            true
        } else {
            false
        };
        if was_pending {
            self.priority_tab = Some(TrackedStartupLoad {
                tab_id: id,
                started_at: now,
                saw_loading_true: false,
            });
        }
        was_pending
    }

    pub(super) fn clear(&mut self) {
        self.pending.clear();
        self.priority_tab = None;
        self.in_flight_bg = None;
        self.last_step_finished_at = None;
    }

    pub(super) fn on_tab_loading_state_changed(
        &mut self,
        tab_id: TabId,
        is_loading: bool,
        now: Instant,
    ) {
        if let Some(ref mut prio) = self.priority_tab
            && prio.tab_id == tab_id
        {
            if is_loading {
                prio.saw_loading_true = true;
            } else {
                self.priority_tab = None;
                self.last_step_finished_at = Some(now);
            }
        }
        if let Some(ref mut bg) = self.in_flight_bg
            && bg.tab_id == tab_id
        {
            if is_loading {
                bg.saw_loading_true = true;
            } else {
                self.in_flight_bg = None;
                self.last_step_finished_at = Some(now);
            }
        }
    }

    pub(super) fn poll_next_ready(
        &mut self,
        now: Instant,
        mut is_loaded_web_tab: impl FnMut(TabId) -> bool,
    ) -> Option<TabId> {
        self.armed_at?;
        if self.pending.is_empty() {
            self.priority_tab = None;
            self.in_flight_bg = None;
            self.last_step_finished_at = None;
            return None;
        }

        if let Some(prio) = self.priority_tab {
            let elapsed = now.saturating_duration_since(prio.started_at);
            let timed_out = elapsed >= STARTUP_ACTIVE_HEAD_START_MAX
                || (!prio.saw_loading_true && elapsed >= STARTUP_NO_LOAD_EVENT_FALLBACK);
            if !is_loaded_web_tab(prio.tab_id) || timed_out {
                self.priority_tab = None;
            } else {
                return None;
            }
        }

        if let Some(bg) = self.in_flight_bg {
            let elapsed = now.saturating_duration_since(bg.started_at);
            let timed_out = elapsed >= STARTUP_BG_IN_FLIGHT_MAX
                || (!bg.saw_loading_true && elapsed >= STARTUP_NO_LOAD_EVENT_FALLBACK);
            if !is_loaded_web_tab(bg.tab_id) || timed_out {
                self.in_flight_bg = None;
            } else {
                return None;
            }
        }

        if let Some(done_at) = self.last_step_finished_at
            && now.saturating_duration_since(done_at) < STARTUP_BG_INTER_TAB_GAP
        {
            return None;
        }

        while let Some(next_id) = self.pending.pop_front() {
            if is_loaded_web_tab(next_id) {
                self.last_step_finished_at = None;
                self.in_flight_bg = Some(TrackedStartupLoad {
                    tab_id: next_id,
                    started_at: now,
                    saw_loading_true: false,
                });
                return Some(next_id);
            }
        }
        self.last_step_finished_at = None;
        None
    }
}

/// Orders `tabs` for a window-close or app-exit `beforeunload` check so the user's currently
/// active tab is checked first; if the active tab prompts and the user clicks Stay, no background
/// tabs in that window were touched.
pub(super) fn ordered_tabs_for_window_close(tabs: &[Tab], active_tab: Option<TabId>) -> Vec<TabId> {
    let mut ordered = Vec::with_capacity(tabs.len());
    if let Some(active_id) = active_tab
        && tabs.iter().any(|t| t.id == active_id)
    {
        ordered.push(active_id);
    }
    for tab in tabs {
        if Some(tab.id) != active_tab {
            ordered.push(tab.id);
        }
    }
    ordered
}

impl VetraWindow {
    pub(super) fn is_tab_queued_for_startup_load(&self, id: TabId) -> bool {
        self.startup_load_queue.borrow().contains_pending(id)
    }

    pub(super) fn advance_startup_load_queue(&mut self, now: Instant) {
        if !*self.host_attached.borrow() || self.close_confirm.active_close_batch.is_some() {
            return;
        }
        {
            let hub = self.window_hub.borrow();
            if hub.exiting_all || hub.exit_all_batch.is_some() {
                return;
            }
        }
        let next_id = {
            let state = &self.state;
            self.startup_load_queue
                .borrow_mut()
                .poll_next_ready(now, |id| {
                    state.tabs.iter().any(|t| {
                        t.id == id
                            && !t.is_internal()
                            && !t.url.trim().is_empty()
                            && t.lifecycle != TabLifecycle::Unloaded
                    })
                })
        };
        if let Some(tab_id) = next_id
            && let Some(tab) = self.state.tab_mut(tab_id)
        {
            let url = tab.url.clone();
            tab.begin_engine_session();
            debug!(?tab_id, url = %url, "Loading next startup-queued background tab");
            if let Err(err) = self.engine.ensure_tab_loaded(tab_id, &url) {
                warn!(%err, ?tab_id, "ensure_tab_loaded failed for startup-queued tab");
            } else if self.engine.backend_name() == "stub" {
                let _ = self.engine.navigate(tab_id, &url);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_queue_waits_for_active_tab_and_staggers_background_tabs_with_gap() {
        let t0 = Instant::now();
        let mut q = StartupLoadQueue::new([TabId(2), TabId(3), TabId(4)]);
        assert!(q.contains_pending(TabId(2)));
        assert!(q.contains_pending(TabId(3)));
        assert!(q.contains_pending(TabId(4)));

        // Not armed yet (host window not attached) -> never dispatches.
        assert_eq!(q.poll_next_ready(t0, |_| true), None);

        q.arm(Some(TabId(1)), t0);
        q.on_tab_loading_state_changed(TabId(1), true, t0 + Duration::from_millis(15));

        // Active tab still loading within head-start window -> hold background queue.
        assert_eq!(
            q.poll_next_ready(t0 + Duration::from_millis(100), |_| true),
            None
        );

        // Active tab finishes at t = 180ms -> enforce inter-tab breathing gap before Tab 2.
        let t_active_done = t0 + Duration::from_millis(180);
        q.on_tab_loading_state_changed(TabId(1), false, t_active_done);
        assert_eq!(
            q.poll_next_ready(t_active_done + Duration::from_millis(40), |_| true),
            None
        );

        let t_dispatch_2 = t_active_done + STARTUP_BG_INTER_TAB_GAP;
        assert_eq!(q.poll_next_ready(t_dispatch_2, |_| true), Some(TabId(2)));
        assert!(!q.contains_pending(TabId(2)));
        assert!(q.contains_pending(TabId(3)));

        // While Tab 2 is loading, Tab 3 waits.
        q.on_tab_loading_state_changed(TabId(2), true, t_dispatch_2 + Duration::from_millis(20));
        assert_eq!(
            q.poll_next_ready(t_dispatch_2 + Duration::from_millis(150), |_| true),
            None
        );

        // Tab 2 finishes -> after inter-tab gap, Tab 3 dispatches, then Tab 4.
        let t_done_2 = t_dispatch_2 + Duration::from_millis(200);
        q.on_tab_loading_state_changed(TabId(2), false, t_done_2);
        assert_eq!(
            q.poll_next_ready(t_done_2 + STARTUP_BG_INTER_TAB_GAP, |_| true),
            Some(TabId(3))
        );
        let t_done_3 = t_done_2 + STARTUP_BG_INTER_TAB_GAP + Duration::from_millis(100);
        q.on_tab_loading_state_changed(TabId(3), true, t_done_2 + STARTUP_BG_INTER_TAB_GAP);
        q.on_tab_loading_state_changed(TabId(3), false, t_done_3);
        assert_eq!(
            q.poll_next_ready(t_done_3 + STARTUP_BG_INTER_TAB_GAP, |_| true),
            Some(TabId(4))
        );
        assert!(!q.contains_pending(TabId(4)));
    }

    #[test]
    fn out_of_order_click_promotes_queued_tab_immediately_and_preserves_remaining_queue() {
        let t0 = Instant::now();
        let mut q = StartupLoadQueue::new([TabId(2), TabId(3), TabId(4)]);
        q.arm(Some(TabId(1)), t0);
        q.on_tab_loading_state_changed(TabId(1), true, t0 + Duration::from_millis(10));
        let t1_done = t0 + Duration::from_millis(100);
        q.on_tab_loading_state_changed(TabId(1), false, t1_done);

        // Tab 2 dispatches first.
        let t2_start = t1_done + STARTUP_BG_INTER_TAB_GAP;
        assert_eq!(q.poll_next_ready(t2_start, |_| true), Some(TabId(2)));
        q.on_tab_loading_state_changed(TabId(2), true, t2_start + Duration::from_millis(10));

        // User clicks Tab 4 out of order while Tab 2 is still loading and Tab 3 is waiting!
        let t_click_4 = t2_start + Duration::from_millis(50);
        assert!(
            q.promote_on_activate(TabId(4), t_click_4),
            "expected Tab 4 to be dequeued immediately for priority user load"
        );
        assert!(!q.contains_pending(TabId(4)));
        assert!(
            q.contains_pending(TabId(3)),
            "remaining queued Tab 3 must stay intact"
        );

        // Repeated activation of already-loaded Tab 4 returns false.
        assert!(!q.promote_on_activate(TabId(4), t_click_4 + Duration::from_millis(5)));

        // Even after Tab 2 finishes, Tab 3 politely waits while newly clicked priority Tab 4 loads.
        q.on_tab_loading_state_changed(TabId(4), true, t_click_4 + Duration::from_millis(10));
        q.on_tab_loading_state_changed(TabId(2), false, t_click_4 + Duration::from_millis(30));
        assert_eq!(
            q.poll_next_ready(t_click_4 + Duration::from_millis(160), |_| true),
            None
        );

        // Once priority Tab 4 finishes + inter-tab gap, Tab 3 dispatches cleanly and Tab 4 never duplicates.
        let t4_done = t_click_4 + Duration::from_millis(210);
        q.on_tab_loading_state_changed(TabId(4), false, t4_done);
        assert_eq!(
            q.poll_next_ready(t4_done + STARTUP_BG_INTER_TAB_GAP, |_| true),
            Some(TabId(3))
        );
        let t3_done = t4_done + STARTUP_BG_INTER_TAB_GAP + Duration::from_millis(90);
        q.on_tab_loading_state_changed(TabId(3), false, t3_done);
        assert_eq!(
            q.poll_next_ready(t3_done + STARTUP_BG_INTER_TAB_GAP, |_| true),
            None
        );
    }

    #[test]
    fn slow_active_or_background_tab_advances_after_bounded_timeout_without_starving_queue() {
        let t0 = Instant::now();
        let mut q = StartupLoadQueue::new([TabId(2), TabId(3)]);
        q.arm(Some(TabId(1)), t0);
        q.on_tab_loading_state_changed(TabId(1), true, t0 + Duration::from_millis(10));

        // Tab 1 hangs forever -> Tab 2 still dispatches once STARTUP_ACTIVE_HEAD_START_MAX elapses.
        let t_after_head_start = t0 + STARTUP_ACTIVE_HEAD_START_MAX;
        assert_eq!(
            q.poll_next_ready(t_after_head_start, |_| true),
            Some(TabId(2))
        );
        q.on_tab_loading_state_changed(
            TabId(2),
            true,
            t_after_head_start + Duration::from_millis(10),
        );

        // Tab 2 also hangs -> Tab 3 dispatches once STARTUP_BG_IN_FLIGHT_MAX elapses.
        assert_eq!(
            q.poll_next_ready(
                t_after_head_start
                    + STARTUP_BG_IN_FLIGHT_MAX.saturating_sub(Duration::from_millis(10)),
                |_| true
            ),
            None
        );
        assert_eq!(
            q.poll_next_ready(t_after_head_start + STARTUP_BG_IN_FLIGHT_MAX, |_| true),
            Some(TabId(3))
        );
    }

    #[test]
    fn remove_and_clear_skip_closed_unloaded_or_exiting_tabs() {
        let t0 = Instant::now();
        let mut q = StartupLoadQueue::new([TabId(2), TabId(3), TabId(4)]);
        q.arm(None, t0);

        assert!(q.remove(TabId(2)));
        assert!(!q.remove(TabId(2)));
        assert_eq!(
            q.poll_next_ready(t0 + STARTUP_BG_INTER_TAB_GAP, |id| id != TabId(3)),
            Some(TabId(4)),
            "unloaded/missing Tab 3 must be skipped automatically in favor of Tab 4"
        );

        let mut q2 = StartupLoadQueue::new([TabId(5), TabId(6)]);
        q2.arm(None, t0);
        q2.clear();
        assert!(!q2.contains_pending(TabId(5)));
        assert_eq!(
            q2.poll_next_ready(t0 + Duration::from_secs(1), |_| true),
            None
        );
    }

    #[test]
    fn ordered_tabs_for_window_close_checks_active_tab_first() {
        let tabs = vec![
            Tab::new_localized(TabId(10), "https://a.test", Language::default()),
            Tab::new_localized(TabId(20), "https://b.test", Language::default()),
            Tab::new_localized(TabId(30), "https://c.test", Language::default()),
        ];
        assert_eq!(
            ordered_tabs_for_window_close(&tabs, Some(TabId(20))),
            vec![TabId(20), TabId(10), TabId(30)]
        );
        assert_eq!(
            ordered_tabs_for_window_close(&tabs, None),
            vec![TabId(10), TabId(20), TabId(30)]
        );
    }
}
