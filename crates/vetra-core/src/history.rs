use crate::i18n::Language;
use crate::model::InternalPage;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;

pub const DAY_MS: i64 = 86_400_000;
pub const HOUR_MS: i64 = 3_600_000;
const MINUTE_MS: i64 = 60_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct HistoryEntryId(pub u64);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HistoryRetention {
    Never,
    Days1,
    Days3,
    Week1,
    Weeks2,
    Month1,
    Months3,
    Months6,
    Year1,
    #[default]
    Forever,
}

impl HistoryRetention {
    pub const ALL: [Self; 10] = [
        Self::Never,
        Self::Days1,
        Self::Days3,
        Self::Week1,
        Self::Weeks2,
        Self::Month1,
        Self::Months3,
        Self::Months6,
        Self::Year1,
        Self::Forever,
    ];

    pub const fn config_key(self) -> &'static str {
        match self {
            Self::Never => "never",
            Self::Days1 => "1d",
            Self::Days3 => "3d",
            Self::Week1 => "7d",
            Self::Weeks2 => "14d",
            Self::Month1 => "30d",
            Self::Months3 => "90d",
            Self::Months6 => "180d",
            Self::Year1 => "365d",
            Self::Forever => "forever",
        }
    }

    pub fn parse_config_key(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "never" | "none" | "off" | "false" | "0" | "0d" => Some(Self::Never),
            "1" | "1d" | "1day" => Some(Self::Days1),
            "3" | "3d" | "3days" => Some(Self::Days3),
            "7" | "7d" | "1w" | "1week" => Some(Self::Week1),
            "14" | "14d" | "2w" | "2weeks" => Some(Self::Weeks2),
            "30" | "30d" | "1m" | "1month" => Some(Self::Month1),
            "90" | "90d" | "3m" | "3months" => Some(Self::Months3),
            "180" | "180d" | "6m" | "6months" => Some(Self::Months6),
            "360" | "360d" | "365" | "365d" | "1y" | "1year" => Some(Self::Year1),
            "forever" | "infinite" | "infinity" | "unlimited" | "always" => Some(Self::Forever),
            _ => None,
        }
    }

    pub const fn retention_days(self) -> Option<u32> {
        match self {
            Self::Never => Some(0),
            Self::Days1 => Some(1),
            Self::Days3 => Some(3),
            Self::Week1 => Some(7),
            Self::Weeks2 => Some(14),
            Self::Month1 => Some(30),
            Self::Months3 => Some(90),
            Self::Months6 => Some(180),
            Self::Year1 => Some(365),
            Self::Forever => None,
        }
    }

    /// Entries strictly older than `cutoff_ms` (`visited_at_ms < cutoff`) are expired.
    /// Returns `None` for `Forever` (nothing expires) and `Some(i64::MAX)` for `Never` (everything).
    pub fn cutoff_ms(self, now_ms: i64) -> Option<i64> {
        match self.retention_days() {
            None => None,
            Some(0) => Some(i64::MAX),
            Some(days) => Some(now_ms.saturating_sub(i64::from(days) * DAY_MS)),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HistoryClearRange {
    LastHour,
    Today,
    Last7Days,
    #[default]
    AllTime,
}

impl HistoryClearRange {
    pub const ALL: [Self; 4] = [Self::LastHour, Self::Today, Self::Last7Days, Self::AllTime];

    fn matches_timestamp(self, visited_at_ms: i64, now_ms: i64, utc_offset_minutes: i32) -> bool {
        match self {
            Self::LastHour => visited_at_ms >= now_ms.saturating_sub(HOUR_MS),
            Self::Today => visited_at_ms >= local_day_start_unix_ms(now_ms, utc_offset_minutes),
            Self::Last7Days => visited_at_ms >= now_ms.saturating_sub(7 * DAY_MS),
            Self::AllTime => true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CivilDate {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CivilDateTime {
    pub date: CivilDate,
    pub hour: u8,
    pub minute: u8,
}

pub fn civil_from_days(days_since_unix_epoch: i64) -> CivilDate {
    let z = days_since_unix_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = i64::from(yoe) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + i64::from(m <= 2)) as i32;
    CivilDate {
        year,
        month: m as u8,
        day: d as u8,
    }
}

pub fn days_from_civil(date: CivilDate) -> i64 {
    let y = i64::from(date.year) - i64::from(date.month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u32;
    let m = u32::from(date.month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + u32::from(date.day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + i64::from(doe) - 719_468
}

pub fn civil_datetime_from_unix_ms(unix_ms: i64, utc_offset_minutes: i32) -> CivilDateTime {
    let local_ms = unix_ms.saturating_add(i64::from(utc_offset_minutes) * MINUTE_MS);
    let days = local_ms.div_euclid(DAY_MS);
    let ms_of_day = local_ms.rem_euclid(DAY_MS);
    let total_minutes = (ms_of_day / MINUTE_MS) as u32;
    let hour = ((total_minutes / 60) % 24) as u8;
    let minute = (total_minutes % 60) as u8;
    CivilDateTime {
        date: civil_from_days(days),
        hour,
        minute,
    }
}

pub fn local_day_start_unix_ms(now_ms: i64, utc_offset_minutes: i32) -> i64 {
    let offset_ms = i64::from(utc_offset_minutes) * MINUTE_MS;
    let local_ms = now_ms.saturating_add(offset_ms);
    let local_days = local_ms.div_euclid(DAY_MS);
    (local_days * DAY_MS).saturating_sub(offset_ms)
}

const EN_MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

const RU_MONTHS_GENITIVE: [&str; 12] = [
    "января",
    "февраля",
    "марта",
    "апреля",
    "мая",
    "июня",
    "июля",
    "августа",
    "сентября",
    "октября",
    "ноября",
    "декабря",
];

pub fn format_history_day_heading(date: CivilDate, today: CivilDate, language: Language) -> String {
    let today_days = days_from_civil(today);
    let target_days = days_from_civil(date);
    if target_days == today_days {
        return match language {
            Language::English => "Today".to_string(),
            Language::Russian => "Сегодня".to_string(),
        };
    }
    if target_days == today_days - 1 {
        return match language {
            Language::English => "Yesterday".to_string(),
            Language::Russian => "Вчера".to_string(),
        };
    }
    let m_idx = usize::from(date.month.clamp(1, 12) - 1);
    match language {
        Language::English => {
            let month = EN_MONTHS[m_idx];
            if date.year == today.year {
                format!("{month} {}", date.day)
            } else {
                format!("{month} {}, {}", date.day, date.year)
            }
        }
        Language::Russian => {
            let month = RU_MONTHS_GENITIVE[m_idx];
            if date.year == today.year {
                format!("{} {month}", date.day)
            } else {
                format!("{} {month} {}", date.day, date.year)
            }
        }
    }
}

pub fn format_wall_time(hour: u8, minute: u8) -> String {
    format!("{hour:02}:{minute:02}")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: HistoryEntryId,
    pub url: String,
    pub title: String,
    pub visited_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryDayGroup {
    pub date: CivilDate,
    pub heading: String,
    pub entries: Vec<HistoryEntry>,
}

pub fn is_recordable_history_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("about:blank")
        || InternalPage::parse(trimmed).is_some()
    {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    !lower.starts_with("vetra://") && !lower.starts_with("javascript:")
}

fn normalize_search_query(raw: &str) -> Vec<String> {
    raw.split_whitespace()
        .map(|part| part.to_lowercase())
        .filter(|part| !part.is_empty())
        .collect()
}

fn entry_matches_terms(entry: &HistoryEntry, terms: &[String]) -> bool {
    if terms.is_empty() {
        return true;
    }
    let title_lower = entry.title.to_lowercase();
    let url_lower = entry.url.to_lowercase();
    terms
        .iter()
        .all(|term| title_lower.contains(term) || url_lower.contains(term))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowsingHistory {
    next_id: u64,
    /// Ordered newest-first (`entries[0]` is the latest visit).
    entries: Vec<HistoryEntry>,
}

impl Default for BrowsingHistory {
    fn default() -> Self {
        Self::new()
    }
}

impl BrowsingHistory {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            entries: Vec::new(),
        }
    }

    pub fn entries(&self) -> &[HistoryEntry] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn alloc_id(&mut self) -> HistoryEntryId {
        let id = HistoryEntryId(self.next_id.max(1));
        self.next_id = id.0.saturating_add(1);
        id
    }

    fn sort_newest_first(&mut self) {
        self.entries.sort_by(|a, b| {
            b.visited_at_ms
                .cmp(&a.visited_at_ms)
                .then(b.id.0.cmp(&a.id.0))
        });
    }

    pub fn record_visit(
        &mut self,
        url: &str,
        title: &str,
        visited_at_ms: i64,
        retention: HistoryRetention,
    ) -> Option<HistoryEntryId> {
        if retention == HistoryRetention::Never || !is_recordable_history_url(url) {
            return None;
        }
        let clean_url = url.trim();
        let clean_title = title.trim();

        let _ = self.apply_retention(retention, visited_at_ms);

        // Rule 1-b: collapse strictly consecutive duplicate URLs in place.
        if let Some(latest) = self.entries.first_mut()
            && latest.url == clean_url
        {
            if visited_at_ms >= latest.visited_at_ms {
                latest.visited_at_ms = visited_at_ms;
            }
            if !clean_title.is_empty() {
                latest.title = clean_title.to_string();
            }
            return Some(latest.id);
        }

        let id = self.alloc_id();
        let resolved_title = if clean_title.is_empty() {
            clean_url.to_string()
        } else {
            clean_title.to_string()
        };
        let entry = HistoryEntry {
            id,
            url: clean_url.to_string(),
            title: resolved_title,
            visited_at_ms,
        };
        if self
            .entries
            .first()
            .is_none_or(|top| visited_at_ms >= top.visited_at_ms)
        {
            self.entries.insert(0, entry);
        } else {
            self.entries.push(entry);
            self.sort_newest_first();
        }
        Some(id)
    }

    pub fn update_entry_title(&mut self, id: HistoryEntryId, url: &str, title: &str) -> bool {
        let clean_url = url.trim();
        let clean_title = title.trim();
        if clean_title.is_empty() {
            return false;
        }
        if let Some(entry) = self.entries.iter_mut().find(|e| e.id == id)
            && entry.url == clean_url
            && entry.title != clean_title
        {
            entry.title = clean_title.to_string();
            return true;
        }
        false
    }

    /// Updates an in-flight visit's URL in place when an HTTP/JS redirect replaces the URL
    /// before load completion, collapsing only with a strictly adjacent identical entry.
    pub fn update_entry_redirect_url(
        &mut self,
        id: HistoryEntryId,
        new_url: &str,
        visited_at_ms: i64,
    ) -> Option<HistoryEntryId> {
        let clean_url = new_url.trim();
        if !is_recordable_history_url(clean_url) {
            return None;
        }
        let mut idx = self.entries.iter().position(|e| e.id == id)?;
        if visited_at_ms >= self.entries[idx].visited_at_ms {
            self.entries[idx].visited_at_ms = visited_at_ms;
            if idx > 0 {
                self.sort_newest_first();
                idx = self.entries.iter().position(|e| e.id == id)?;
            }
        }
        if self.entries[idx].url == clean_url {
            return Some(id);
        }
        if idx > 0 && self.entries[idx - 1].url == clean_url {
            let keep_id = self.entries[idx - 1].id;
            if self.entries[idx].visited_at_ms >= self.entries[idx - 1].visited_at_ms {
                self.entries[idx - 1].visited_at_ms = self.entries[idx].visited_at_ms;
            }
            self.entries.remove(idx);
            self.sort_newest_first();
            return Some(keep_id);
        }
        if idx + 1 < self.entries.len() && self.entries[idx + 1].url == clean_url {
            let keep_id = self.entries[idx + 1].id;
            if self.entries[idx].visited_at_ms >= self.entries[idx + 1].visited_at_ms {
                self.entries[idx + 1].visited_at_ms = self.entries[idx].visited_at_ms;
            }
            self.entries.remove(idx);
            self.sort_newest_first();
            return Some(keep_id);
        }
        let prev_url = self.entries[idx].url.clone();
        self.entries[idx].url = clean_url.to_string();
        if self.entries[idx].title.is_empty() || self.entries[idx].title == prev_url {
            self.entries[idx].title = clean_url.to_string();
        }
        Some(id)
    }

    pub fn remove_entry(&mut self, id: HistoryEntryId) -> bool {
        if let Some(idx) = self.entries.iter().position(|e| e.id == id) {
            self.entries.remove(idx);
            true
        } else {
            false
        }
    }

    pub fn remove_many(&mut self, ids: &HashSet<HistoryEntryId>) -> usize {
        if ids.is_empty() {
            return 0;
        }
        let before = self.entries.len();
        self.entries.retain(|e| !ids.contains(&e.id));
        before - self.entries.len()
    }

    pub fn count_in_clear_range(
        &self,
        range: HistoryClearRange,
        now_ms: i64,
        utc_offset_minutes: i32,
    ) -> usize {
        if range == HistoryClearRange::AllTime {
            return self.entries.len();
        }
        self.entries
            .iter()
            .filter(|e| range.matches_timestamp(e.visited_at_ms, now_ms, utc_offset_minutes))
            .count()
    }

    pub fn clear_range(
        &mut self,
        range: HistoryClearRange,
        now_ms: i64,
        utc_offset_minutes: i32,
    ) -> usize {
        if range == HistoryClearRange::AllTime {
            let removed = self.entries.len();
            self.entries.clear();
            return removed;
        }
        let before = self.entries.len();
        self.entries
            .retain(|e| !range.matches_timestamp(e.visited_at_ms, now_ms, utc_offset_minutes));
        before - self.entries.len()
    }

    pub fn count_affected_by_retention(&self, retention: HistoryRetention, now_ms: i64) -> usize {
        let Some(cutoff) = retention.cutoff_ms(now_ms) else {
            return 0;
        };
        if cutoff == i64::MAX {
            return self.entries.len();
        }
        self.entries
            .iter()
            .filter(|e| e.visited_at_ms < cutoff)
            .count()
    }

    pub fn apply_retention(&mut self, retention: HistoryRetention, now_ms: i64) -> usize {
        let Some(cutoff) = retention.cutoff_ms(now_ms) else {
            return 0;
        };
        if cutoff == i64::MAX {
            let removed = self.entries.len();
            self.entries.clear();
            return removed;
        }
        let before = self.entries.len();
        self.entries.retain(|e| e.visited_at_ms >= cutoff);
        before - self.entries.len()
    }

    pub fn query_grouped(
        &self,
        search_query: &str,
        now_ms: i64,
        utc_offset_minutes: i32,
        language: Language,
    ) -> Vec<HistoryDayGroup> {
        let terms = normalize_search_query(search_query);
        let today = civil_datetime_from_unix_ms(now_ms, utc_offset_minutes).date;
        let mut groups: Vec<HistoryDayGroup> = Vec::new();

        for entry in &self.entries {
            if !entry_matches_terms(entry, &terms) {
                continue;
            }
            let dt = civil_datetime_from_unix_ms(entry.visited_at_ms, utc_offset_minutes);
            if let Some(last_group) = groups.last_mut()
                && last_group.date == dt.date
            {
                last_group.entries.push(entry.clone());
            } else if let Some(existing) = groups.iter_mut().find(|g| g.date == dt.date) {
                existing.entries.push(entry.clone());
            } else {
                groups.push(HistoryDayGroup {
                    date: dt.date,
                    heading: format_history_day_heading(dt.date, today, language),
                    entries: vec![entry.clone()],
                });
            }
        }
        groups
    }

    pub fn serialize(&self) -> String {
        let mut out = String::from("# Vetra browsing history v1\n");
        for entry in &self.entries {
            let url = escape_field(&entry.url);
            let title = escape_field(&entry.title);
            out.push_str(&format!(
                "visit = {}\t{}\t{url}\t{title}\n",
                entry.id.0, entry.visited_at_ms
            ));
        }
        out
    }

    pub fn parse(content: &str) -> Self {
        let mut entries = Vec::new();
        let mut max_id = 0u64;
        for raw_line in content.lines() {
            let trimmed = raw_line.trim_start();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let Some((raw_key, raw_val)) = trimmed.split_once('=') else {
                continue;
            };
            if raw_key.trim() != "visit" {
                continue;
            }
            let rest = raw_val.strip_prefix(' ').unwrap_or(raw_val);
            let mut parts = rest.splitn(4, '\t');
            let (Some(id_raw), Some(ts_raw), Some(url_raw), Some(title_raw)) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let (Ok(id_num), Ok(visited_at_ms)) =
                (id_raw.trim().parse::<u64>(), ts_raw.trim().parse::<i64>())
            else {
                continue;
            };
            let url = unescape_field(url_raw);
            if !is_recordable_history_url(&url) {
                continue;
            }
            let title = unescape_field(title_raw);
            let resolved_title = if title.trim().is_empty() {
                url.clone()
            } else {
                title
            };
            max_id = max_id.max(id_num);
            entries.push(HistoryEntry {
                id: HistoryEntryId(id_num),
                url,
                title: resolved_title,
                visited_at_ms,
            });
        }
        let mut history = Self {
            next_id: max_id.saturating_add(1).max(1),
            entries,
        };
        history.sort_newest_first();
        history
    }

    pub fn load_from_file(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(content) => Self::parse(&content),
            Err(_) => Self::new(),
        }
    }

    pub fn save_to_file(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            let _ = std::fs::create_dir_all(parent);
        }
        let serialized = self.serialize();
        let tmp_name = match path.file_name().and_then(|n| n.to_str()) {
            Some(name) => format!("{name}.tmp"),
            None => "history.cfg.tmp".to_string(),
        };
        let tmp_path = path.with_file_name(tmp_name);
        if std::fs::write(&tmp_path, &serialized).is_ok() {
            if std::fs::rename(&tmp_path, path).is_ok() {
                return Ok(());
            }
            let _ = std::fs::remove_file(&tmp_path);
        }
        std::fs::write(path, serialized)
    }
}

fn escape_field(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(ch),
        }
    }
    out
}

fn unescape_field(escaped: &str) -> String {
    let mut out = String::with_capacity(escaped.len());
    let mut chars = escaped.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('\\') => out.push('\\'),
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapses_only_strictly_consecutive_duplicate_urls_and_skips_internal_pages() {
        let mut h = BrowsingHistory::new();
        assert_eq!(
            h.record_visit(
                "vetra://newtab",
                "New Tab",
                1_000,
                HistoryRetention::Forever
            ),
            None
        );
        assert_eq!(
            h.record_visit(
                "vetra://history",
                "History",
                1_100,
                HistoryRetention::Forever
            ),
            None
        );
        assert_eq!(
            h.record_visit("about:blank", "", 1_200, HistoryRetention::Forever),
            None
        );

        let id_a1 = h
            .record_visit(
                "https://rust-lang.org",
                "",
                2_000,
                HistoryRetention::Forever,
            )
            .expect("recorded A");
        // Strictly consecutive reload/redirect to the same URL updates in place instead of duplicating.
        let id_a1_reload = h
            .record_visit(
                "https://rust-lang.org",
                "Rust Programming Language",
                2_500,
                HistoryRetention::Forever,
            )
            .expect("collapsed consecutive A");
        assert_eq!(id_a1, id_a1_reload);
        assert_eq!(h.len(), 1);
        assert_eq!(h.entries()[0].visited_at_ms, 2_500);
        assert_eq!(h.entries()[0].title, "Rust Programming Language");

        // Visiting B and then returning to A creates a new row at the top while keeping the earlier A.
        let id_b = h
            .record_visit(
                "https://crates.io",
                "crates.io",
                3_000,
                HistoryRetention::Forever,
            )
            .expect("recorded B");
        let id_a2 = h
            .record_visit(
                "https://rust-lang.org",
                "Rust",
                4_000,
                HistoryRetention::Forever,
            )
            .expect("recorded second A after B");
        assert_ne!(id_a2, id_a1);
        assert_ne!(id_a2, id_b);
        assert_eq!(h.len(), 3);
        assert_eq!(h.entries()[0].url, "https://rust-lang.org");
        assert_eq!(h.entries()[0].visited_at_ms, 4_000);
        assert_eq!(h.entries()[1].url, "https://crates.io");
        assert_eq!(h.entries()[2].url, "https://rust-lang.org");
        assert_eq!(h.entries()[2].visited_at_ms, 2_500);
    }

    #[test]
    fn updates_delayed_title_by_entry_id_even_after_other_tabs_record_visits() {
        let mut h = BrowsingHistory::new();
        let tab1_visit = h
            .record_visit(
                "https://a.example/doc",
                "",
                10_000,
                HistoryRetention::Forever,
            )
            .unwrap();
        let _tab2_visit = h
            .record_visit(
                "https://b.example/",
                "Site B",
                10_100,
                HistoryRetention::Forever,
            )
            .unwrap();

        assert!(h.update_entry_title(tab1_visit, "https://a.example/doc", "Documentation A"));
        assert_eq!(h.entries()[1].title, "Documentation A");
        // Mismatched URL refuses to overwrite another site's title.
        assert!(!h.update_entry_title(tab1_visit, "https://other.example/", "Wrong"));
        assert_eq!(h.entries()[1].title, "Documentation A");
    }

    #[test]
    fn retention_policy_parses_keys_counts_affected_and_prunes_or_blocks_recording() {
        for item in HistoryRetention::ALL {
            assert_eq!(
                HistoryRetention::parse_config_key(item.config_key()),
                Some(item)
            );
        }
        let now = 100 * DAY_MS;
        let mut h = BrowsingHistory::new();
        h.record_visit(
            "https://old.example",
            "Old",
            now - 40 * DAY_MS,
            HistoryRetention::Forever,
        );
        h.record_visit(
            "https://mid.example",
            "Mid",
            now - 5 * DAY_MS,
            HistoryRetention::Forever,
        );
        h.record_visit(
            "https://new.example",
            "New",
            now - 1_000,
            HistoryRetention::Forever,
        );
        assert_eq!(h.len(), 3);

        assert_eq!(
            h.count_affected_by_retention(HistoryRetention::Forever, now),
            0
        );
        assert_eq!(
            h.count_affected_by_retention(HistoryRetention::Month1, now),
            1
        );
        assert_eq!(
            h.count_affected_by_retention(HistoryRetention::Days3, now),
            2
        );
        assert_eq!(
            h.count_affected_by_retention(HistoryRetention::Never, now),
            3
        );

        assert_eq!(h.apply_retention(HistoryRetention::Week1, now), 1);
        assert_eq!(h.len(), 2);
        assert_eq!(h.entries()[0].url, "https://new.example");
        assert_eq!(h.entries()[1].url, "https://mid.example");

        // Never blocks new visits and clears remaining entries when applied.
        assert_eq!(
            h.record_visit(
                "https://skipped.example",
                "Skip",
                now + 10,
                HistoryRetention::Never
            ),
            None
        );
        assert_eq!(h.apply_retention(HistoryRetention::Never, now), 2);
        assert!(h.is_empty());
    }

    #[test]
    fn groups_by_local_civil_day_filters_search_and_clears_ranges_and_selections() {
        // 2026-12-22 22:30:00+03:00 -> UTC 2026-12-22 19:30:00
        // Days since 1970-01-01 to 2026-12-22 = 20809
        let offset_min = 180; // UTC+3
        let today_local_22_30 = 20_809 * DAY_MS + (19 * 60 + 30) * 60_000;
        let today_local_01_15 = 20_809 * DAY_MS - (1 * 60 + 45) * 60_000;
        let yesterday_local_23_50 = 20_809 * DAY_MS - (3 * 60 + 10) * 60_000;
        let dec10_local_12_00 = 20_797 * DAY_MS + 9 * HOUR_MS;

        let mut h = BrowsingHistory::new();
        let id1 = h
            .record_visit(
                "https://dec10.test/rust",
                "Rust Guide",
                dec10_local_12_00,
                HistoryRetention::Forever,
            )
            .unwrap();
        let _id2 = h
            .record_visit(
                "https://yest.test/news",
                "Evening News",
                yesterday_local_23_50,
                HistoryRetention::Forever,
            )
            .unwrap();
        let id3 = h
            .record_visit(
                "https://today.test/early",
                "Night Build",
                today_local_01_15,
                HistoryRetention::Forever,
            )
            .unwrap();
        let _id4 = h
            .record_visit(
                "https://today.test/recent",
                "Rust Release",
                today_local_22_30 - 10 * 60_000,
                HistoryRetention::Forever,
            )
            .unwrap();

        let groups_ru = h.query_grouped("", today_local_22_30, offset_min, Language::Russian);
        assert_eq!(groups_ru.len(), 3);
        assert_eq!(groups_ru[0].heading, "Сегодня");
        assert_eq!(groups_ru[0].entries.len(), 2);
        assert_eq!(groups_ru[1].heading, "Вчера");
        assert_eq!(groups_ru[1].entries.len(), 1);
        assert_eq!(groups_ru[2].heading, "10 декабря");

        let filtered = h.query_grouped("rust", today_local_22_30, offset_min, Language::English);
        assert_eq!(filtered.len(), 2);
        assert_eq!(filtered[0].heading, "Today");
        assert_eq!(filtered[0].entries.len(), 1);
        assert_eq!(filtered[1].heading, "December 10");

        let selected: HashSet<HistoryEntryId> = [id1, id3].into_iter().collect();
        assert_eq!(h.remove_many(&selected), 2);
        assert_eq!(h.len(), 2);

        assert_eq!(
            h.count_in_clear_range(HistoryClearRange::Today, today_local_22_30, offset_min),
            1
        );
        assert_eq!(
            h.clear_range(HistoryClearRange::Today, today_local_22_30, offset_min),
            1
        );
        assert_eq!(h.len(), 1);
        assert_eq!(h.entries()[0].url, "https://yest.test/news");
    }

    #[test]
    fn round_trips_escaped_entries_to_file_preserving_order_and_next_id() {
        let mut h = BrowsingHistory::new();
        let first = h
            .record_visit(
                "https://example.com/a?x=1\t2",
                "Line1\nLine2\\Tab\tTitle",
                123_456_789,
                HistoryRetention::Forever,
            )
            .unwrap();
        let second = h
            .record_visit(
                "https://example.com/b",
                "Second",
                223_456_789,
                HistoryRetention::Forever,
            )
            .unwrap();

        let dir = std::env::temp_dir().join(format!(
            "vetra-history-test-{}-{}",
            std::process::id(),
            second.0
        ));
        let path = dir.join("history.cfg");
        h.save_to_file(&path).expect("save history");

        let mut loaded = BrowsingHistory::load_from_file(&path);
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(loaded.entries(), h.entries());
        let third = loaded
            .record_visit(
                "https://example.com/c",
                "Third",
                323_456_789,
                HistoryRetention::Forever,
            )
            .unwrap();
        assert!(third.0 > second.0 && second.0 > first.0);
    }

    #[test]
    fn unified_visit_and_redirect_collapse_only_strictly_adjacent_entries() {
        let mut h = BrowsingHistory::new();

        // 1. Google (1000) -> Twitch (2000) -> reload Twitch (2500) -> load/reload Google (3000):
        //    reloading Twitch while it is on top updates its timestamp without duplicating,
        //    whereas loading/reloading Google after Twitch appends a new Google entry at the top
        //    while keeping the older Google entry below Twitch.
        let id_g1 = h
            .record_visit(
                "https://google.com/",
                "Google",
                1_000,
                HistoryRetention::Forever,
            )
            .unwrap();
        let id_t1 = h
            .record_visit(
                "https://twitch.tv/",
                "Twitch",
                2_000,
                HistoryRetention::Forever,
            )
            .unwrap();
        let id_t1_reload = h
            .record_visit("https://twitch.tv/", "", 2_500, HistoryRetention::Forever)
            .unwrap();
        assert_eq!(id_t1, id_t1_reload);
        assert_eq!(h.len(), 2);
        assert_eq!(h.entries()[0].visited_at_ms, 2_500);
        assert_eq!(h.entries()[0].title, "Twitch");

        let id_g2 = h
            .record_visit(
                "https://google.com/",
                "Google",
                3_000,
                HistoryRetention::Forever,
            )
            .unwrap();
        assert_ne!(id_g2, id_g1);
        assert_eq!(
            h.entries()
                .iter()
                .map(|e| (e.url.as_str(), e.visited_at_ms))
                .collect::<Vec<_>>(),
            vec![
                ("https://google.com/", 3_000),
                ("https://twitch.tv/", 2_500),
                ("https://google.com/", 1_000),
            ]
        );

        // 2. Redirecting load right above the same URL (`idx + 1`) collapses into that adjacent top entry.
        let temp_above = h
            .record_visit("http://google.com/", "", 3_500, HistoryRetention::Forever)
            .unwrap();
        assert_eq!(h.len(), 4);
        let merged_above = h
            .update_entry_redirect_url(temp_above, "https://google.com/", 3_600)
            .unwrap();
        assert_eq!(merged_above, id_g2);
        assert_eq!(h.len(), 3);
        assert_eq!(h.entries()[0].visited_at_ms, 3_600);

        // 3. Concurrent redirect (`idx - 1` already has the target URL right above `idx`) also
        //    collapses so two strictly consecutive identical rows cannot remain adjacent.
        let slow_redirect = h
            .record_visit("http://twitch.tv/", "", 4_000, HistoryRetention::Forever)
            .unwrap();
        let fast_final = h
            .record_visit(
                "https://twitch.tv/",
                "Twitch Live",
                4_100,
                HistoryRetention::Forever,
            )
            .unwrap();
        assert_eq!(h.len(), 5);
        let merged_below = h
            .update_entry_redirect_url(slow_redirect, "https://twitch.tv/", 4_050)
            .unwrap();
        assert_eq!(merged_below, fast_final);
        assert_eq!(h.len(), 4);
        assert_eq!(h.entries()[0].url, "https://twitch.tv/");
        assert_eq!(h.entries()[0].visited_at_ms, 4_100);

        // 4. Non-adjacent redirect (`http://google.com/` above `https://twitch.tv/`) updates in
        //    place at the top without yanking or collapsing the older `https://google.com/` below Twitch.
        let non_adj = h
            .record_visit("http://google.com/", "", 5_000, HistoryRetention::Forever)
            .unwrap();
        let kept_top = h
            .update_entry_redirect_url(non_adj, "https://google.com/", 5_050)
            .unwrap();
        assert_eq!(kept_top, non_adj);
        assert_eq!(
            h.entries()
                .iter()
                .map(|e| (e.url.as_str(), e.visited_at_ms))
                .collect::<Vec<_>>(),
            vec![
                ("https://google.com/", 5_050),
                ("https://twitch.tv/", 4_100),
                ("https://google.com/", 3_600),
                ("https://twitch.tv/", 2_500),
                ("https://google.com/", 1_000),
            ]
        );
    }
}
