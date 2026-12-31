use crate::i18n::Language;
use crate::storage::write_atomic;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const MAX_DOWNLOAD_HISTORY_ENTRIES: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct DownloadId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DownloadState {
    InProgress,
    Paused,
    Completed,
    Canceled,
    Interrupted,
}

impl DownloadState {
    #[must_use]
    pub const fn is_active(self) -> bool {
        matches!(self, Self::InProgress | Self::Paused)
    }

    #[must_use]
    pub const fn is_finished(self) -> bool {
        !self.is_active()
    }

    #[must_use]
    pub const fn config_key(self) -> &'static str {
        match self {
            Self::InProgress => "in_progress",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Canceled => "canceled",
            Self::Interrupted => "interrupted",
        }
    }

    #[must_use]
    pub fn from_config_key(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "in_progress" => Some(Self::InProgress),
            "paused" => Some(Self::Paused),
            "completed" => Some(Self::Completed),
            "canceled" | "cancelled" => Some(Self::Canceled),
            "interrupted" => Some(Self::Interrupted),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DownloadFilter {
    #[default]
    All,
    Active,
    Completed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadRecord {
    pub id: DownloadId,
    pub url: String,
    pub original_url: String,
    pub filename: String,
    pub full_path: PathBuf,
    pub mime_type: String,
    pub total_bytes: i64,
    pub received_bytes: i64,
    #[serde(skip)]
    pub current_speed_bps: i64,
    pub state: DownloadState,
    pub started_at_ms: i64,
    pub finished_at_ms: Option<i64>,
    /// Session-only flag: `false` when a download finishes during this session until the
    /// user opens the file, reveals it in folder, or removes/clears it. Persisted records
    /// loaded from disk start as `true`.
    #[serde(skip)]
    pub opened_or_acknowledged: bool,
    /// Session-only flag: `true` when the active engine session still holds a live
    /// resumable handle for a paused or interrupted download. Persisted records loaded
    /// from disk always start as `false`.
    #[serde(skip)]
    pub can_resume: bool,
}

impl DownloadRecord {
    #[must_use]
    pub fn progress_fraction(&self) -> Option<f32> {
        if self.total_bytes > 0 {
            let ratio = crate::num::f64_to_f32(
                crate::num::i64_to_f64(self.received_bytes.max(0))
                    / crate::num::i64_to_f64(self.total_bytes),
            );
            Some(ratio.clamp(0.0, 1.0))
        } else {
            None
        }
    }

    #[must_use]
    pub fn file_exists(&self) -> bool {
        !self.full_path.as_os_str().is_empty() && self.full_path.exists()
    }

    #[must_use]
    pub fn matches_filter(&self, filter: DownloadFilter) -> bool {
        match filter {
            DownloadFilter::All => true,
            DownloadFilter::Active => self.state.is_active(),
            DownloadFilter::Completed => self.state == DownloadState::Completed,
        }
    }

    #[must_use]
    pub fn matches_query(&self, query_lower: &str) -> bool {
        if query_lower.is_empty() {
            return true;
        }
        let fold = |s: &str| -> String {
            s.chars()
                .flat_map(char::to_lowercase)
                .map(|ch| if ch == 'ё' { 'е' } else { ch })
                .collect()
        };
        let needle = fold(query_lower);
        fold(&self.filename).contains(&needle)
            || fold(&self.url).contains(&needle)
            || fold(&self.original_url).contains(&needle)
            || fold(&self.full_path.to_string_lossy()).contains(&needle)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadHistory {
    entries: Vec<DownloadRecord>,
    next_id: u64,
}

impl Default for DownloadHistory {
    fn default() -> Self {
        Self::new()
    }
}

impl DownloadHistory {
    #[must_use]
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            next_id: 1,
        }
    }

    #[must_use]
    pub fn entries(&self) -> &[DownloadRecord] {
        &self.entries
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn get(&self, id: DownloadId) -> Option<&DownloadRecord> {
        self.entries.iter().find(|e| e.id == id)
    }

    pub fn get_mut(&mut self, id: DownloadId) -> Option<&mut DownloadRecord> {
        self.entries.iter_mut().find(|e| e.id == id)
    }

    pub fn alloc_id(&mut self) -> DownloadId {
        let id = DownloadId(self.next_id);
        self.next_id = self.next_id.saturating_add(1).max(1);
        id
    }

    /// Inserts a new record at the top (newest-first) or updates an existing one in place.
    pub fn upsert(&mut self, record: DownloadRecord) {
        if record.id.0 >= self.next_id {
            self.next_id = record.id.0.saturating_add(1).max(1);
        }
        if let Some(existing) = self.entries.iter_mut().find(|e| e.id == record.id) {
            *existing = record;
        } else {
            self.entries.insert(0, record);
            if self.entries.len() > MAX_DOWNLOAD_HISTORY_ENTRIES {
                // Prefer dropping oldest finished records first.
                while self.entries.len() > MAX_DOWNLOAD_HISTORY_ENTRIES {
                    if let Some(pos) = self.entries.iter().rposition(|e| e.state.is_finished()) {
                        self.entries.remove(pos);
                    } else {
                        self.entries.pop();
                    }
                }
            }
        }
    }

    pub fn mark_opened_or_acknowledged(&mut self, id: DownloadId) -> bool {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.id == id)
            && !entry.opened_or_acknowledged
        {
            entry.opened_or_acknowledged = true;
            return true;
        }
        false
    }

    pub fn remove(&mut self, id: DownloadId) -> Option<DownloadRecord> {
        let pos = self.entries.iter().position(|e| e.id == id)?;
        Some(self.entries.remove(pos))
    }

    pub fn clear_finished(&mut self) -> usize {
        let before = self.entries.len();
        self.entries.retain(|e| e.state.is_active());
        before.saturating_sub(self.entries.len())
    }

    #[must_use]
    pub fn has_active(&self) -> bool {
        self.entries.iter().any(|e| e.state.is_active())
    }

    #[must_use]
    pub fn has_in_progress(&self) -> bool {
        self.entries
            .iter()
            .any(|e| e.state == DownloadState::InProgress)
    }

    #[must_use]
    pub fn has_finished(&self) -> bool {
        self.entries.iter().any(|e| e.state.is_finished())
    }

    #[must_use]
    pub fn has_unacknowledged_finished(&self) -> bool {
        self.entries
            .iter()
            .any(|e| e.state == DownloadState::Completed && !e.opened_or_acknowledged)
    }

    /// Aggregate progress across all active downloads (`0.0..=1.0`), or `None` when no active
    /// downloads have a known total byte size.
    #[must_use]
    pub fn aggregate_progress(&self) -> Option<f32> {
        let mut total: i64 = 0;
        let mut received: i64 = 0;
        let mut any_known = false;
        for entry in &self.entries {
            if entry.state.is_active() && entry.total_bytes > 0 {
                any_known = true;
                total = total.saturating_add(entry.total_bytes);
                received =
                    received.saturating_add(entry.received_bytes.clamp(0, entry.total_bytes));
            }
        }
        if !any_known || total <= 0 {
            return None;
        }
        Some(crate::num::f64_to_f32(
            (crate::num::i64_to_f64(received) / crate::num::i64_to_f64(total)).clamp(0.0, 1.0),
        ))
    }

    #[must_use]
    pub fn serialize(&self) -> String {
        use std::fmt::Write as _;

        let mut out = String::from("# Vetra download history\n");
        for entry in &self.entries {
            let persisted_state = if entry.state.is_active() {
                DownloadState::Interrupted
            } else {
                entry.state
            };
            let full_path_str = entry.full_path.to_string_lossy();
            let finished = entry.finished_at_ms.map_or_default(|v| v.to_string());
            out.push_str("\n[download]\n");
            let _ = writeln!(out, "id = {}", entry.id.0);
            let _ = writeln!(out, "state = {}", persisted_state.config_key());
            let _ = writeln!(
                out,
                "filename = {}",
                crate::storage::escape_field(&entry.filename)
            );
            let _ = writeln!(
                out,
                "full_path = {}",
                crate::storage::escape_field(&full_path_str)
            );
            let _ = writeln!(out, "url = {}", crate::storage::escape_field(&entry.url));
            let _ = writeln!(
                out,
                "original_url = {}",
                crate::storage::escape_field(&entry.original_url)
            );
            let _ = writeln!(
                out,
                "mime_type = {}",
                crate::storage::escape_field(&entry.mime_type)
            );
            let _ = writeln!(out, "total_bytes = {}", entry.total_bytes);
            let _ = writeln!(out, "received_bytes = {}", entry.received_bytes);
            let _ = writeln!(out, "started_at_ms = {}", entry.started_at_ms);
            if !finished.is_empty() {
                let _ = writeln!(out, "finished_at_ms = {finished}");
            }
        }
        out
    }

    pub fn parse(raw: &str) -> Self {
        let mut history = Self::new();
        let mut current: Option<PartialRecord> = None;

        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if trimmed == "[download]" {
                if let Some(prev) = current.take().and_then(PartialRecord::finish) {
                    history.push_parsed(prev);
                }
                current = Some(PartialRecord::default());
                continue;
            }
            let Some((key, value)) = trimmed.split_once('=') else {
                continue;
            };
            let Some(rec) = current.as_mut() else {
                continue;
            };
            let key = key.trim();
            let value = crate::storage::unescape_field(value.trim());
            match key {
                "id" => rec.id = value.parse::<u64>().ok(),
                "state" => rec.state = DownloadState::from_config_key(&value),
                "filename" => rec.filename = value,
                "full_path" => rec.full_path = PathBuf::from(value),
                "url" => rec.url = value,
                "original_url" => rec.original_url = value,
                "mime_type" => rec.mime_type = value,
                "total_bytes" => rec.total_bytes = value.parse::<i64>().unwrap_or(-1),
                "received_bytes" => rec.received_bytes = value.parse::<i64>().unwrap_or(0),
                "started_at_ms" => rec.started_at_ms = value.parse::<i64>().unwrap_or(0),
                "finished_at_ms" => rec.finished_at_ms = value.parse::<i64>().ok(),
                _ => {}
            }
        }
        if let Some(prev) = current.take().and_then(PartialRecord::finish) {
            history.push_parsed(prev);
        }
        history
    }

    fn push_parsed(&mut self, mut rec: DownloadRecord) {
        if self.entries.len() >= MAX_DOWNLOAD_HISTORY_ENTRIES {
            return;
        }
        if rec.id.0 == 0 {
            rec.id = self.alloc_id();
        } else if rec.id.0 >= self.next_id {
            self.next_id = rec.id.0.saturating_add(1).max(1);
        }
        // Any active download left over from an unclean exit is interrupted.
        if rec.state.is_active() {
            rec.state = DownloadState::Interrupted;
        }
        rec.current_speed_bps = 0;
        rec.opened_or_acknowledged = true;
        rec.can_resume = false;
        self.entries.push(rec);
    }

    #[must_use]
    pub fn load_from_file(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(raw) => Self::parse(&raw),
            Err(_) => Self::new(),
        }
    }

    /// Persists the download history atomically to `path`.
    ///
    /// # Errors
    ///
    /// Returns an error if writing the downloads file to `path` fails.
    pub fn save_to_file(&self, path: &Path) -> std::io::Result<()> {
        write_atomic(path, self.serialize(), "downloads.cfg.tmp")
    }
}

#[derive(Default)]
struct PartialRecord {
    id: Option<u64>,
    state: Option<DownloadState>,
    filename: String,
    full_path: PathBuf,
    url: String,
    original_url: String,
    mime_type: String,
    total_bytes: i64,
    received_bytes: i64,
    started_at_ms: i64,
    finished_at_ms: Option<i64>,
}

impl PartialRecord {
    fn finish(self) -> Option<DownloadRecord> {
        let filename = if self.filename.trim().is_empty() {
            self.full_path
                .file_name()
                .map_or_default(|n| n.to_string_lossy().into_owned())
        } else {
            self.filename
        };
        if filename.trim().is_empty() && self.url.trim().is_empty() {
            return None;
        }
        Some(DownloadRecord {
            id: DownloadId(self.id.unwrap_or(0)),
            url: self.url,
            original_url: self.original_url,
            filename,
            full_path: self.full_path,
            mime_type: self.mime_type,
            total_bytes: self.total_bytes,
            received_bytes: self.received_bytes.max(0),
            current_speed_bps: 0,
            state: self.state.unwrap_or(DownloadState::Completed),
            started_at_ms: self.started_at_ms,
            finished_at_ms: self.finished_at_ms,
            opened_or_acknowledged: true,
            can_resume: false,
        })
    }
}

/// Resolves the OS default Downloads directory, falling back to the system temp directory.
#[must_use]
pub fn default_downloads_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Some(user_profile) = std::env::var_os("USERPROFILE")
            && !user_profile.is_empty()
        {
            let candidate = PathBuf::from(user_profile).join("Downloads");
            if candidate.is_dir() {
                return candidate;
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Some(xdg) = std::env::var_os("XDG_DOWNLOAD_DIR")
            && !xdg.is_empty()
        {
            let candidate = PathBuf::from(xdg);
            if candidate.is_dir() {
                return candidate;
            }
        }
        if let Some(home) = std::env::var_os("HOME")
            && !home.is_empty()
        {
            let candidate = PathBuf::from(home).join("Downloads");
            if candidate.is_dir() {
                return candidate;
            }
        }
    }
    std::env::temp_dir()
}

/// Returns a non-colliding path in `dir` for `filename` (e.g. `archive (1).zip`, `archive (2).zip`).
#[must_use]
pub fn unique_download_path(dir: &Path, filename: &str) -> PathBuf {
    let initial = dir.join(filename);
    if !initial.exists() {
        return initial;
    }
    let path = Path::new(filename);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("download");
    let ext = path.extension().and_then(|e| e.to_str());
    for n in 1..=9999u32 {
        let candidate_name = match ext {
            Some(e) if !e.is_empty() => format!("{stem} ({n}).{e}"),
            _ => format!("{stem} ({n})"),
        };
        let candidate = dir.join(candidate_name);
        if !candidate.exists() {
            return candidate;
        }
    }
    initial
}

#[must_use]
pub fn format_byte_size(bytes: i64, language: Language) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;

    let b = crate::num::i64_to_f64(bytes.max(0));
    let s = language.strings();
    if b >= GB {
        format!("{:.2} {}", b / GB, s.unit_gb)
    } else if b >= MB {
        format!("{:.1} {}", b / MB, s.unit_mb)
    } else if b >= KB {
        format!("{:.1} {}", b / KB, s.unit_kb)
    } else {
        format!("{} {}", bytes.max(0), s.unit_b)
    }
}

#[must_use]
pub fn format_download_speed(bytes_per_sec: i64, language: Language) -> String {
    let s = language.strings();
    format!(
        "{}{}",
        format_byte_size(bytes_per_sec, language),
        s.unit_per_sec_suffix
    )
}

#[must_use]
pub fn format_download_eta(
    received_bytes: i64,
    total_bytes: i64,
    speed_bps: i64,
    language: Language,
) -> Option<String> {
    if total_bytes <= 0 || speed_bps <= 0 || received_bytes >= total_bytes {
        return None;
    }
    let remaining_secs = crate::num::f64_to_u64(
        (crate::num::i64_to_f64(total_bytes - received_bytes) / crate::num::i64_to_f64(speed_bps))
            .ceil(),
    );
    let s = language.strings();
    if remaining_secs < 60 {
        Some(format!("{} {}", remaining_secs.max(1), s.unit_sec_short))
    } else if remaining_secs < 3600 {
        let mins = remaining_secs / 60;
        let secs = remaining_secs % 60;
        if secs == 0 {
            Some(format!("{mins} {}", s.unit_min_short))
        } else {
            Some(format!(
                "{mins} {} {secs} {}",
                s.unit_min_short, s.unit_sec_short
            ))
        }
    } else {
        let hours = remaining_secs / 3600;
        let mins = (remaining_secs % 3600) / 60;
        if mins == 0 {
            Some(format!("{hours} {}", s.unit_hour_short))
        } else {
            Some(format!(
                "{hours} {} {mins} {}",
                s.unit_hour_short, s.unit_min_short
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_record(id: u64, state: DownloadState) -> DownloadRecord {
        DownloadRecord {
            id: DownloadId(id),
            url: format!("https://example.com/file-{id}.zip"),
            original_url: format!("https://example.com/file-{id}.zip"),
            filename: format!("file-{id}.zip"),
            full_path: PathBuf::from(format!("C:\\Users\\test\\Downloads\\file-{id}.zip")),
            mime_type: "application/zip".to_string(),
            total_bytes: 1000,
            received_bytes: if state == DownloadState::Completed {
                1000
            } else {
                400
            },
            current_speed_bps: if state == DownloadState::InProgress {
                200
            } else {
                0
            },
            state,
            started_at_ms: 1_700_000_000_000 + id.cast_signed(),
            finished_at_ms: state
                .is_finished()
                .then_some(1_700_000_005_000 + id.cast_signed()),
            opened_or_acknowledged: false,
            can_resume: matches!(state, DownloadState::Paused | DownloadState::Interrupted),
        }
    }

    #[test]
    fn round_trips_download_history_and_marks_loaded_records_acknowledged() {
        let mut h = DownloadHistory::new();
        h.upsert(sample_record(1, DownloadState::Completed));
        h.upsert(sample_record(2, DownloadState::InProgress));

        let serialized = h.serialize();
        let parsed = DownloadHistory::parse(&serialized);

        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed.entries()[0].id, DownloadId(2));
        assert_eq!(parsed.entries()[0].state, DownloadState::Interrupted);
        assert!(parsed.entries()[0].opened_or_acknowledged);
        assert!(!parsed.entries()[0].can_resume);
        assert_eq!(parsed.entries()[1].id, DownloadId(1));
        assert_eq!(parsed.entries()[1].state, DownloadState::Completed);
        assert!(parsed.entries()[1].opened_or_acknowledged);
        assert_eq!(
            parsed.entries()[1].full_path,
            PathBuf::from("C:\\Users\\test\\Downloads\\file-1.zip")
        );
    }

    #[test]
    fn aggregate_progress_and_unacknowledged_tracking() {
        let mut h = DownloadHistory::new();
        assert!(!h.has_active());
        assert!(!h.has_unacknowledged_finished());
        assert_eq!(h.aggregate_progress(), None);

        h.upsert(sample_record(1, DownloadState::InProgress));
        assert!(h.has_active());
        assert_eq!(h.aggregate_progress(), Some(0.4));

        let mut completed = sample_record(1, DownloadState::Completed);
        completed.opened_or_acknowledged = false;
        h.upsert(completed);
        assert!(!h.has_active());
        assert!(h.has_unacknowledged_finished());

        assert!(h.mark_opened_or_acknowledged(DownloadId(1)));
        assert!(!h.has_unacknowledged_finished());
    }

    #[test]
    fn unique_download_path_avoids_overwriting_existing_files() {
        let dir = std::env::temp_dir().join(format!("vetra-unique-dl-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let p0 = unique_download_path(&dir, "report.pdf");
        assert_eq!(p0, dir.join("report.pdf"));
        std::fs::write(&p0, b"a").unwrap();

        let p1 = unique_download_path(&dir, "report.pdf");
        assert_eq!(p1, dir.join("report (1).pdf"));
        std::fs::write(&p1, b"b").unwrap();

        let p2 = unique_download_path(&dir, "report.pdf");
        assert_eq!(p2, dir.join("report (2).pdf"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn formats_byte_size_speed_and_eta() {
        assert_eq!(format_byte_size(512, Language::English), "512 B");
        assert_eq!(format_byte_size(2048, Language::English), "2.0 KB");
        assert_eq!(
            format_byte_size(5 * 1024 * 1024, Language::Russian),
            "5.0 МБ"
        );
        assert_eq!(
            format_download_speed(1024 * 1024, Language::English),
            "1.0 MB/s"
        );
        assert_eq!(
            format_download_eta(0, 1000, 200, Language::English).as_deref(),
            Some("5 s")
        );
    }

    #[test]
    fn download_query_matches_ye_and_yo_interchangeably() {
        let mut rec = sample_record(1, DownloadState::Completed);
        rec.filename = "Зелёная_ёлка.pdf".to_string();
        assert!(rec.matches_query("елка"));
        assert!(rec.matches_query("ёлка"));
        assert!(rec.matches_query("зеленая"));
        assert!(rec.matches_query("ЗЕЛЁНАЯ"));
        assert!(!rec.matches_query("берёза"));
    }
}
