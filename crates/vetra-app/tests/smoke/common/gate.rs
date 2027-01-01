use std::sync::{Condvar, Mutex, OnceLock};

const DEFAULT_MAX_CONCURRENT_SMOKE: usize = 3;
const MAX_ALLOWED_CONCURRENT_SMOKE: usize = 8;

fn configured_max_concurrency() -> usize {
    static MAX_CONCURRENCY: OnceLock<usize> = OnceLock::new();
    *MAX_CONCURRENCY.get_or_init(|| {
        std::env::var("VETRA_SMOKE_CONCURRENCY")
            .ok()
            .and_then(|raw| raw.trim().parse::<usize>().ok())
            .map_or(DEFAULT_MAX_CONCURRENT_SMOKE, |n| {
                n.clamp(1, MAX_ALLOWED_CONCURRENT_SMOKE)
            })
    })
}

struct GateState {
    active_shared: usize,
    active_exclusive: bool,
    waiting_exclusive: usize,
}

struct SmokeGate {
    state: Mutex<GateState>,
    changed: Condvar,
    max_shared: usize,
}

impl SmokeGate {
    const fn new(max_shared: usize) -> Self {
        Self {
            state: Mutex::new(GateState {
                active_shared: 0,
                active_exclusive: false,
                waiting_exclusive: 0,
            }),
            changed: Condvar::new(),
            max_shared,
        }
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, GateState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn acquire_shared(&self) -> LiveSmokeGuard<'_> {
        let mut state = self.lock_state();
        while state.active_exclusive
            || state.waiting_exclusive > 0
            || state.active_shared >= self.max_shared
        {
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        state.active_shared += 1;
        LiveSmokeGuard {
            gate: self,
            exclusive: false,
        }
    }

    fn acquire_exclusive(&self) -> LiveSmokeGuard<'_> {
        let mut state = self.lock_state();
        state.waiting_exclusive += 1;
        while state.active_exclusive || state.active_shared > 0 {
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        state.waiting_exclusive -= 1;
        state.active_exclusive = true;
        LiveSmokeGuard {
            gate: self,
            exclusive: true,
        }
    }

    fn release(&self, exclusive: bool) {
        let mut state = self.lock_state();
        if exclusive {
            state.active_exclusive = false;
        } else {
            state.active_shared = state.active_shared.saturating_sub(1);
        }
        self.changed.notify_all();
    }
}

pub struct LiveSmokeGuard<'a> {
    gate: &'a SmokeGate,
    exclusive: bool,
}

impl Drop for LiveSmokeGuard<'_> {
    fn drop(&mut self) {
        self.gate.release(self.exclusive);
    }
}

fn global_smoke_gate() -> &'static SmokeGate {
    static GATE: OnceLock<SmokeGate> = OnceLock::new();
    GATE.get_or_init(|| SmokeGate::new(configured_max_concurrency()))
}

/// Acquires one bounded concurrent slot for isolated live `vetra.exe` smoke tests (running under
/// `VETRA_TEST_BACKGROUND=1` with an isolated `SmokeWorkDir` and `LocalHttpServer`). Up to
/// `VETRA_SMOKE_CONCURRENCY` (default 4) isolated tests may run in parallel without stampeding
/// `libcef.dll` processes, while yielding to exclusive OS-global tests.
pub fn lock_live_smoke() -> LiveSmokeGuard<'static> {
    global_smoke_gate().acquire_shared()
}

/// Acquires exclusive access across all live `vetra.exe` smoke tests. Use for tests that touch
/// process-global OS state such as the Windows clipboard or monitor-wide fullscreen / DXGI output
/// duplication.
pub fn lock_live_smoke_exclusive() -> LiveSmokeGuard<'static> {
    global_smoke_gate().acquire_exclusive()
}

#[cfg(test)]
mod tests {
    use super::SmokeGate;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    #[test]
    fn smoke_gate_bounds_shared_concurrency_and_isolates_exclusive_runs() {
        let gate = Arc::new(SmokeGate::new(2));
        let active_shared = Arc::new(AtomicUsize::new(0));
        let max_shared_seen = Arc::new(AtomicUsize::new(0));
        let exclusive_active = Arc::new(AtomicUsize::new(0));

        let mut handles = Vec::new();
        for _ in 0..4 {
            let gate = Arc::clone(&gate);
            let active_shared = Arc::clone(&active_shared);
            let max_shared_seen = Arc::clone(&max_shared_seen);
            let exclusive_active = Arc::clone(&exclusive_active);
            handles.push(std::thread::spawn(move || {
                let _guard = gate.acquire_shared();
                assert_eq!(exclusive_active.load(Ordering::SeqCst), 0);
                let now = active_shared.fetch_add(1, Ordering::SeqCst) + 1;
                max_shared_seen.fetch_max(now, Ordering::SeqCst);
                assert!(now <= 2, "shared concurrency exceeded limit: {now}");
                std::thread::sleep(Duration::from_millis(25));
                active_shared.fetch_sub(1, Ordering::SeqCst);
            }));
        }

        {
            let gate = Arc::clone(&gate);
            let active_shared = Arc::clone(&active_shared);
            let exclusive_active = Arc::clone(&exclusive_active);
            handles.push(std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(5));
                let _guard = gate.acquire_exclusive();
                assert_eq!(active_shared.load(Ordering::SeqCst), 0);
                let prev = exclusive_active.fetch_add(1, Ordering::SeqCst);
                assert_eq!(prev, 0);
                std::thread::sleep(Duration::from_millis(20));
                assert_eq!(active_shared.load(Ordering::SeqCst), 0);
                exclusive_active.fetch_sub(1, Ordering::SeqCst);
            }));
        }

        for h in handles {
            h.join().expect("gate worker thread panicked");
        }
        assert!(max_shared_seen.load(Ordering::SeqCst) <= 2);
        assert_eq!(active_shared.load(Ordering::SeqCst), 0);
        assert_eq!(exclusive_active.load(Ordering::SeqCst), 0);
    }
}
