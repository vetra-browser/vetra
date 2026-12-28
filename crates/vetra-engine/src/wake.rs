use std::sync::{Arc, Mutex};
use std::task::Waker;
use std::time::{Duration, Instant};

const MIN_ENGINE_REWAKE_FLOOR: Duration = Duration::from_millis(1);

#[derive(Default)]
struct PumpWakeInner {
    ui_immediate: bool,
    engine_immediate: bool,
    in_tick: bool,
    last_tick_end: Option<Instant>,
    reentrant_floor_at: Option<Instant>,
    delayed_at: Option<Instant>,
    sleeping_until: Option<Instant>,
    waker: Option<Waker>,
}

impl PumpWakeInner {
    fn earliest_scheduled(&self) -> Option<Instant> {
        match (self.reentrant_floor_at, self.delayed_at) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        }
    }
}

/// Thread-safe wakeup coordinator between `WebEngine` backends (such as CEF's
/// multi-thread `on_schedule_message_pump_work` callback and queued `EngineOp`s)
/// and the UI thread's async engine pump loop.
#[derive(Default)]
pub struct PumpWakeSignal {
    inner: Mutex<PumpWakeInner>,
}

impl PumpWakeSignal {
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Marks immediate UI work pending and wakes any parked pump waker.
    ///
    /// # Panics
    ///
    /// Panics if the internal mutex is poisoned.
    pub fn wake_ui_now(&self) {
        let waker = {
            let mut inner = self.inner.lock().expect("pump wake lock");
            inner.ui_immediate = true;
            inner.sleeping_until = None;
            inner.waker.take()
        };
        if let Some(w) = waker {
            w.wake();
        }
    }

    pub fn schedule_engine_work(&self, delay_ms: i64) {
        self.schedule_engine_work_at(delay_ms, Instant::now());
    }

    /// Schedules engine message-pump work after `delay_ms` relative to `now`, waking a parked
    /// waker when the new deadline is earlier than the current sleep target.
    ///
    /// # Panics
    ///
    /// Panics if the internal mutex is poisoned.
    pub fn schedule_engine_work_at(&self, delay_ms: i64, now: Instant) {
        let waker = {
            let mut inner = self.inner.lock().expect("pump wake lock");
            if delay_ms <= 0 {
                let within_reentrant_floor = inner.in_tick
                    || inner.last_tick_end.is_some_and(|t| {
                        now.saturating_duration_since(t) < MIN_ENGINE_REWAKE_FLOOR
                    });
                if within_reentrant_floor {
                    let base = inner.last_tick_end.unwrap_or(now).max(now);
                    let floor_at = base + MIN_ENGINE_REWAKE_FLOOR;
                    inner.reentrant_floor_at = Some(floor_at);
                    if !inner.ui_immediate
                        && !inner.engine_immediate
                        && inner.sleeping_until.is_some_and(|until| floor_at < until)
                    {
                        inner.sleeping_until = None;
                        inner.waker.take()
                    } else {
                        None
                    }
                } else {
                    inner.engine_immediate = true;
                    inner.reentrant_floor_at = None;
                    inner.sleeping_until = None;
                    inner.waker.take()
                }
            } else {
                let clamped_ms = delay_ms.cast_unsigned().min(60_000);
                let target = now + Duration::from_millis(clamped_ms);
                inner.delayed_at = Some(target);
                if !inner.ui_immediate
                    && !inner.engine_immediate
                    && inner.sleeping_until.is_some_and(|until| target < until)
                {
                    inner.sleeping_until = None;
                    inner.waker.take()
                } else {
                    None
                }
            }
        };
        if let Some(w) = waker {
            w.wake();
        }
    }

    pub fn begin_tick(&self) {
        self.begin_tick_at(Instant::now());
    }

    /// Records the start of an engine tick at `now`, clearing immediate and due work flags.
    ///
    /// # Panics
    ///
    /// Panics if the internal mutex is poisoned.
    pub fn begin_tick_at(&self, now: Instant) {
        let mut inner = self.inner.lock().expect("pump wake lock");
        inner.in_tick = true;
        inner.ui_immediate = false;
        inner.engine_immediate = false;
        inner.reentrant_floor_at = None;
        inner.sleeping_until = None;
        if inner.delayed_at.is_some_and(|at| at <= now) {
            inner.delayed_at = None;
        }
    }

    pub fn end_tick(&self) {
        self.end_tick_at(Instant::now());
    }

    /// Records the end of an engine tick at `now`.
    ///
    /// # Panics
    ///
    /// Panics if the internal mutex is poisoned.
    pub fn end_tick_at(&self, now: Instant) {
        let mut inner = self.inner.lock().expect("pump wake lock");
        inner.in_tick = false;
        inner.last_tick_end = Some(now);
    }

    /// Returns `true` and clears the pending re-entrant work flag if
    /// `schedule_engine_work(<= 0)` fired during the current `tick()`.
    /// Allows `WebEngine::tick()` to drain a bounded burst of back-to-back
    /// CEF message-loop turns without paying Windows' ~15.6ms timer sleep
    /// between every single task.
    ///
    /// # Panics
    ///
    /// Panics if the internal mutex is poisoned.
    pub fn take_reentrant_work_pending(&self) -> bool {
        let mut inner = self.inner.lock().expect("pump wake lock");
        inner.reentrant_floor_at.take().is_some()
    }

    /// Returns `true` if immediate UI/engine work or any scheduled deadline at or before `now` is
    /// pending.
    ///
    /// # Panics
    ///
    /// Panics if the internal mutex is poisoned.
    pub fn has_immediate_work(&self, now: Instant) -> bool {
        let inner = self.inner.lock().expect("pump wake lock");
        inner.ui_immediate
            || inner.engine_immediate
            || inner.earliest_scheduled().is_some_and(|at| at <= now)
    }

    /// Consumes ready work at `now` (returning `None`) or registers `waker` and returns the sleep
    /// duration until the next scheduled deadline, capped at `max_interval`.
    ///
    /// # Panics
    ///
    /// Panics if the internal mutex is poisoned.
    pub fn poll_next_turn(
        &self,
        now: Instant,
        max_interval: Duration,
        waker: Option<&Waker>,
    ) -> Option<Duration> {
        let mut inner = self.inner.lock().expect("pump wake lock");
        if inner.ui_immediate || inner.engine_immediate {
            inner.ui_immediate = false;
            inner.engine_immediate = false;
            inner.reentrant_floor_at = None;
            inner.sleeping_until = None;
            if inner.delayed_at.is_some_and(|at| at <= now) {
                inner.delayed_at = None;
            }
            return None;
        }
        let floor_due = inner.reentrant_floor_at.is_some_and(|at| at <= now);
        let delayed_due = inner.delayed_at.is_some_and(|at| at <= now);
        if floor_due || delayed_due {
            if floor_due {
                inner.reentrant_floor_at = None;
            }
            if delayed_due {
                inner.delayed_at = None;
            }
            inner.sleeping_until = None;
            return None;
        }
        let max_deadline = now + max_interval;
        let wake_at = inner
            .earliest_scheduled()
            .map_or(max_deadline, |at| at.min(max_deadline));
        let wait = wake_at
            .saturating_duration_since(now)
            .max(Duration::from_micros(100));
        inner.sleeping_until = Some(now + wait);
        if let Some(w) = waker {
            match &mut inner.waker {
                Some(existing) if existing.will_wake(w) => {}
                slot => *slot = Some(w.clone()),
            }
        }
        Some(wait)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pump_wake_signal_wakes_immediately_for_ui_and_idle_ipc_while_throttling_reentrant_cef_bursts()
     {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::task::{RawWaker, RawWakerVTable};

        fn counting_waker(counter: Arc<AtomicUsize>) -> Waker {
            unsafe fn clone_raw(data: *const ()) -> RawWaker {
                let arc = unsafe { Arc::from_raw(data.cast::<AtomicUsize>()) };
                let cloned = arc.clone();
                std::mem::forget(arc);
                RawWaker::new(Arc::into_raw(cloned).cast(), &VTABLE)
            }
            unsafe fn wake_raw(data: *const ()) {
                let arc = unsafe { Arc::from_raw(data.cast::<AtomicUsize>()) };
                arc.fetch_add(1, Ordering::SeqCst);
            }
            unsafe fn wake_by_ref_raw(data: *const ()) {
                let arc = unsafe { Arc::from_raw(data.cast::<AtomicUsize>()) };
                arc.fetch_add(1, Ordering::SeqCst);
                std::mem::forget(arc);
            }
            unsafe fn drop_raw(data: *const ()) {
                let _ = unsafe { Arc::from_raw(data.cast::<AtomicUsize>()) };
            }
            static VTABLE: RawWakerVTable =
                RawWakerVTable::new(clone_raw, wake_raw, wake_by_ref_raw, drop_raw);
            let raw = RawWaker::new(Arc::into_raw(counter).cast(), &VTABLE);
            unsafe { Waker::from_raw(raw) }
        }

        let sig = PumpWakeSignal::new();
        let max_iv = Duration::from_millis(16);
        let t0 = Instant::now();
        let wake_count = Arc::new(AtomicUsize::new(0));
        let waker = counting_waker(wake_count.clone());

        // 1. Idle pump sleeps for the full 16ms max interval.
        assert_eq!(sig.poll_next_turn(t0, max_iv, Some(&waker)), Some(max_iv));
        assert_eq!(wake_count.load(Ordering::SeqCst), 0);

        // 2. Queuing a UI/engine op wakes the parked waker immediately (`None`).
        sig.wake_ui_now();
        assert_eq!(wake_count.load(Ordering::SeqCst), 1);
        assert!(sig.has_immediate_work(t0));
        assert_eq!(sig.poll_next_turn(t0, max_iv, Some(&waker)), None);
        assert!(!sig.has_immediate_work(t0));

        // 3. Re-entrant `on_schedule_message_pump_work(0)` during `tick()` must NOT spin at 0ms;
        //    it schedules a 1ms yield floor so GPUI can service `WM_PAINT` / `WM_SIZE` first,
        //    and `take_reentrant_work_pending()` lets `tick()` drain a bounded burst inline.
        sig.begin_tick_at(t0);
        assert!(!sig.take_reentrant_work_pending());
        sig.schedule_engine_work_at(0, t0);
        assert!(sig.take_reentrant_work_pending());
        assert!(!sig.take_reentrant_work_pending());
        sig.schedule_engine_work_at(0, t0);
        sig.end_tick_at(t0);
        assert!(!sig.has_immediate_work(t0));
        let wait_reentrant = sig
            .poll_next_turn(t0, max_iv, Some(&waker))
            .expect("expected 1ms floor after re-entrant CEF work");
        assert_eq!(wait_reentrant, Duration::from_millis(1));

        // UI op still overrides the 1ms CEF floor immediately.
        sig.wake_ui_now();
        assert_eq!(wake_count.load(Ordering::SeqCst), 2);
        assert_eq!(sig.poll_next_turn(t0, max_iv, Some(&waker)), None);

        // 4. Once idle past the 1ms floor, incoming CEF IPC (`delay_ms <= 0`) wakes immediately,
        //    and `delay_ms > 0` shortens sleep only when earlier than the current 16ms deadline.
        let t_idle = t0 + Duration::from_millis(5);
        assert_eq!(
            sig.poll_next_turn(t_idle, max_iv, Some(&waker)),
            Some(max_iv)
        );
        sig.schedule_engine_work_at(40, t_idle);
        assert_eq!(
            wake_count.load(Ordering::SeqCst),
            2,
            "40ms schedule must not wake a pump already sleeping <=16ms"
        );
        sig.schedule_engine_work_at(4, t_idle);
        assert_eq!(wake_count.load(Ordering::SeqCst), 3);
        assert_eq!(
            sig.poll_next_turn(t_idle, max_iv, Some(&waker)),
            Some(Duration::from_millis(4))
        );
        sig.schedule_engine_work_at(0, t_idle);
        assert_eq!(wake_count.load(Ordering::SeqCst), 4);
        assert_eq!(sig.poll_next_turn(t_idle, max_iv, Some(&waker)), None);
    }
}
