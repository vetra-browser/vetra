#![allow(
    dead_code,
    reason = "shared smoke-test helpers used selectively across integration test modules"
)]

mod gate;
mod http;
#[cfg(target_os = "windows")]
mod popup;
mod session;
#[cfg(target_os = "windows")]
mod win32;

use std::time::{Duration, Instant};

pub use gate::{lock_live_smoke, lock_live_smoke_exclusive};
pub use http::LocalHttpServer;
#[cfg(target_os = "windows")]
pub use popup::{click_popup_menu_item, read_popup_menu_snapshot};
pub use session::{SmokeWorkDir, VetraSession, assert_no_fatal_logs, vetra_exe_path};
#[cfg(target_os = "windows")]
pub use win32::*;

pub fn run_smoke_ext(
    engine: &str,
    max_wait: Duration,
    ready_markers: &[&str],
    check_window_icon: bool,
) -> (bool, String, String) {
    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new(engine);
    let mut session = VetraSession::spawn(&work_dir, engine);
    let pid = session.pid();
    let deadline = Instant::now() + max_wait;
    let mut exited_early = false;
    let mut icon_checked = !check_window_icon;
    let mut ready_at: Option<Instant> = None;
    let settle_hold = Duration::from_millis(500);

    while Instant::now() < deadline {
        if !session.is_running() {
            exited_early = true;
            break;
        }
        let log = session.stdout();
        if !icon_checked && log.contains("GPUI window opened") {
            #[cfg(target_os = "windows")]
            assert_live_gpui_window_has_icon_and_title(pid);
            icon_checked = true;
        }
        if icon_checked && ready_markers.iter().all(|m| log.contains(m)) {
            let since = *ready_at.get_or_insert_with(Instant::now);
            if since.elapsed() >= settle_hold {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    let (stdout, stderr) = session.finish_and_read_logs();

    if check_window_icon && !exited_early {
        assert!(
            icon_checked,
            "GPUI window did not open in time to verify live window icon\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
        );
    }

    (!exited_early, stdout, stderr)
}
