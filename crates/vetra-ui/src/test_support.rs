use gpui::{Modifiers, VisualTestContext};
use vetra_core::{DownloadId, DownloadRecord, DownloadState};

pub(crate) fn click_selector(cx: &mut VisualTestContext, selector: &'static str) {
    cx.run_until_parked();
    let bounds = cx.debug_bounds(selector).unwrap_or_else(|| {
        panic!("expected element with debug selector {selector:?} to be laid out")
    });
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
}

pub(crate) fn sample_download_record(
    id: u64,
    filename: &str,
    state: DownloadState,
) -> DownloadRecord {
    DownloadRecord {
        id: DownloadId(id),
        url: format!("https://example.com/{filename}"),
        original_url: format!("https://example.com/{filename}"),
        filename: filename.to_string(),
        full_path: std::path::PathBuf::new(),
        mime_type: "application/octet-stream".to_string(),
        total_bytes: 1024,
        received_bytes: if state == DownloadState::Completed {
            1024
        } else {
            512
        },
        current_speed_bps: if state == DownloadState::InProgress {
            256
        } else {
            0
        },
        state,
        started_at_ms: 1_700_000_000_000,
        finished_at_ms: if state.is_finished() {
            Some(1_700_000_005_000)
        } else {
            None
        },
        opened_or_acknowledged: false,
        can_resume: state == DownloadState::Paused,
    }
}
