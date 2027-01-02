use super::{BrowsingHistory, HistoryEntry, entry_matches_terms, normalize_search_query};
use std::collections::HashMap;

pub const DEFAULT_ADDRESS_BAR_SUGGESTION_LIMIT: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistorySuggestion {
    pub url: String,
    pub title: String,
    pub display_url: String,
    pub visit_count: u32,
    pub last_visited_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineAutocomplete {
    /// Text placed in the address bar: exact typed prefix + suggested suffix.
    pub completed_text: String,
    /// Byte offset where the autocompleted suffix starts (`typed.len()`).
    pub suffix_start: usize,
    /// Full target URL to open when the user presses Enter.
    pub target_url: String,
    /// Index of the matched suggestion in the input `suggestions` slice.
    pub suggestion_index: usize,
}

fn strip_scheme(url: &str) -> (&str, &str) {
    if let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("HTTPS://"))
    {
        ("https://", rest)
    } else if let Some(rest) = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("HTTP://"))
    {
        ("http://", rest)
    } else {
        ("", url)
    }
}

pub(crate) fn canonical_dedup_key(url: &str) -> String {
    let trimmed = url.trim();
    let (scheme, rest) = strip_scheme(trimmed);
    if !scheme.is_empty()
        && let Some(without_slash) = rest.strip_suffix('/')
        && !without_slash.contains('/')
        && !without_slash.contains('?')
        && !without_slash.contains('#')
    {
        return format!("{scheme}{without_slash}");
    }
    trimmed.to_string()
}

#[must_use]
pub fn format_suggestion_display_url(url: &str) -> String {
    let trimmed = url.trim();
    let (scheme, rest) = strip_scheme(trimmed);
    if scheme.is_empty() {
        return trimmed.to_string();
    }
    if let Some(without_slash) = rest.strip_suffix('/')
        && !without_slash.contains('/')
        && !without_slash.contains('?')
        && !without_slash.contains('#')
    {
        return without_slash.to_string();
    }
    rest.to_string()
}

fn host_and_path(no_scheme: &str) -> (&str, &str) {
    match no_scheme.find(['/', '?', '#']) {
        Some(idx) => (&no_scheme[..idx], &no_scheme[idx..]),
        None => (no_scheme, ""),
    }
}

fn is_root_path(path: &str) -> bool {
    path.is_empty() || path == "/"
}

fn contains_word_prefix(haystack_lower: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return false;
    }
    for (idx, _) in haystack_lower.match_indices(needle_lower) {
        if idx == 0 {
            return true;
        }
        if let Some(prev) = haystack_lower[..idx].chars().next_back()
            && !prev.is_alphanumeric()
        {
            return true;
        }
    }
    false
}

struct AggregatedUrl<'a> {
    latest: &'a HistoryEntry,
    visit_count: u32,
}

pub(crate) fn match_rank_url_title(
    url: &str,
    title: &str,
    query_lower: &str,
    single_term: bool,
) -> (u8, u8, usize) {
    let url_lower = url.to_lowercase();
    let (_, no_scheme_lower) = strip_scheme(&url_lower);
    let no_www_lower = no_scheme_lower
        .strip_prefix("www.")
        .unwrap_or(no_scheme_lower);
    let (host_lower, path_lower) = host_and_path(no_scheme_lower);
    let host_no_www = host_lower.strip_prefix("www.").unwrap_or(host_lower);
    let root_bonus = u8::from(is_root_path(path_lower));

    let tier = if single_term
        && (host_no_www.starts_with(query_lower)
            || host_lower.starts_with(query_lower)
            || url_lower.starts_with(query_lower))
    {
        4
    } else if single_term
        && (no_www_lower.starts_with(query_lower) || no_scheme_lower.starts_with(query_lower))
    {
        3
    } else {
        let title_lower = title.to_lowercase();
        if title_lower.starts_with(query_lower)
            || contains_word_prefix(no_www_lower, query_lower)
            || contains_word_prefix(&title_lower, query_lower)
        {
            2
        } else {
            1
        }
    };

    (tier, root_bonus, no_www_lower.len())
}

fn match_rank(entry: &HistoryEntry, query_lower: &str, single_term: bool) -> (u8, u8, usize) {
    match_rank_url_title(&entry.url, &entry.title, query_lower, single_term)
}

impl BrowsingHistory {
    /// Returns deduplicated, relevance-ranked history suggestions for the address bar dropdown.
    /// Returns an empty vector when `raw_query` has no non-whitespace characters.
    pub fn suggest_for_address_bar(
        &self,
        raw_query: &str,
        max_results: usize,
    ) -> Vec<HistorySuggestion> {
        type SuggestionRankKey = (u8, u8, u32, i64, usize);

        if max_results == 0 {
            return Vec::new();
        }
        let trimmed = raw_query.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        let terms = normalize_search_query(trimmed);
        if terms.is_empty() {
            return Vec::new();
        }
        let query_lower = trimmed.to_lowercase();
        let single_term = terms.len() == 1 && !trimmed.contains(char::is_whitespace);

        let mut aggregated: HashMap<String, AggregatedUrl<'_>> = HashMap::new();
        for entry in &self.entries {
            if !entry_matches_terms(entry, &terms) {
                continue;
            }
            let key = canonical_dedup_key(&entry.url);
            if self.suppressed_autocomplete_urls.contains(&key) {
                continue;
            }
            aggregated
                .entry(key)
                .and_modify(|agg| {
                    agg.visit_count = agg.visit_count.saturating_add(1);
                })
                .or_insert(AggregatedUrl {
                    latest: entry,
                    visit_count: 1,
                });
        }

        let mut ranked: Vec<(SuggestionRankKey, HistorySuggestion)> = aggregated
            .into_values()
            .map(|agg| {
                let (tier, root_bonus, url_len) = match_rank(agg.latest, &query_lower, single_term);
                let suggestion = HistorySuggestion {
                    url: agg.latest.url.clone(),
                    title: agg.latest.title.clone(),
                    display_url: format_suggestion_display_url(&agg.latest.url),
                    visit_count: agg.visit_count,
                    last_visited_at_ms: agg.latest.visited_at_ms,
                };
                (
                    (
                        tier,
                        root_bonus,
                        agg.visit_count,
                        agg.latest.visited_at_ms,
                        usize::MAX - url_len,
                    ),
                    suggestion,
                )
            })
            .collect();

        ranked.sort_by_key(|a| std::cmp::Reverse(a.0));
        ranked
            .into_iter()
            .take(max_results)
            .map(|(_, suggestion)| suggestion)
            .collect()
    }
}

fn suffix_after_case_insensitive_prefix<'a>(candidate: &'a str, typed: &str) -> Option<&'a str> {
    let mut cand_chars = candidate.char_indices();
    for typed_ch in typed.chars() {
        let (_, cand_ch) = cand_chars.next()?;
        if !typed_ch.to_lowercase().eq(cand_ch.to_lowercase()) {
            return None;
        }
    }
    let next_byte = cand_chars.next().map_or(candidate.len(), |(idx, _)| idx);
    Some(&candidate[next_byte..])
}

pub(crate) fn inline_autocomplete_for_url(
    typed: &str,
    raw_url: &str,
    display_url: &str,
    suggestion_index: usize,
) -> Option<InlineAutocomplete> {
    let (_, no_scheme) = strip_scheme(raw_url);
    let no_www = no_scheme.strip_prefix("www.").unwrap_or(no_scheme);

    let candidates = [display_url, no_www, no_scheme, raw_url];
    for candidate in candidates {
        if let Some(suffix) = suffix_after_case_insensitive_prefix(candidate, typed)
            && !suffix.is_empty()
        {
            let mut completed = String::with_capacity(typed.len() + suffix.len());
            completed.push_str(typed);
            completed.push_str(suffix);
            return Some(InlineAutocomplete {
                completed_text: completed,
                suffix_start: typed.len(),
                target_url: raw_url.to_string(),
                suggestion_index,
            });
        }
    }

    None
}

/// Computes an inline URL completion for the address bar from ranked history suggestions.
/// Only completes single-token (no whitespace) prefixes against URL / host prefixes.
pub fn compute_inline_autocomplete(
    typed: &str,
    suggestions: &[HistorySuggestion],
) -> Option<InlineAutocomplete> {
    if typed.is_empty() || typed.chars().any(char::is_whitespace) {
        return None;
    }

    for (idx, suggestion) in suggestions.iter().enumerate() {
        if let Some(inline) = inline_autocomplete_for_url(
            typed,
            suggestion.url.as_str(),
            suggestion.display_url.as_str(),
            idx,
        ) {
            return Some(inline);
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::HistoryRetention;

    fn sample_history() -> BrowsingHistory {
        let mut h = BrowsingHistory::new();
        h.record_visit(
            "https://github.com/vetra-browser/vetra",
            "Vetra repository",
            1_000,
            HistoryRetention::Forever,
        );
        h.record_visit(
            "https://example.com/",
            "Example Domain",
            2_000,
            HistoryRetention::Forever,
        );
        h.record_visit(
            "https://github.com/",
            "GitHub",
            3_000,
            HistoryRetention::Forever,
        );
        h.record_visit(
            "https://docs.rs/gpui/latest/gpui/",
            "gpui - Rust",
            4_000,
            HistoryRetention::Forever,
        );
        h.record_visit(
            "https://github.com/",
            "GitHub",
            5_000,
            HistoryRetention::Forever,
        );
        h
    }

    #[test]
    fn empty_or_whitespace_query_returns_no_suggestions() {
        let h = sample_history();
        assert_eq!(h.suggest_for_address_bar("", 8), []);
        assert_eq!(h.suggest_for_address_bar("   \t ", 8), []);
    }

    #[test]
    fn deduplicates_urls_and_ranks_root_domain_prefix_first() {
        let h = sample_history();
        let results = h.suggest_for_address_bar("git", 8);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].url, "https://github.com/");
        assert_eq!(results[0].display_url, "github.com");
        assert_eq!(results[0].visit_count, 2);
        assert_eq!(results[1].url, "https://github.com/vetra-browser/vetra");
    }

    #[test]
    fn matches_multi_term_queries_across_title_and_url() {
        let h = sample_history();
        let results = h.suggest_for_address_bar("rust gpui", 8);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].url, "https://docs.rs/gpui/latest/gpui/");
    }

    #[test]
    fn inline_autocomplete_completes_domain_and_preserves_typed_case() {
        let h = sample_history();
        let results = h.suggest_for_address_bar("Git", 8);
        let inline = compute_inline_autocomplete("Git", &results).expect("expected completion");
        assert_eq!(inline.completed_text, "Github.com");
        assert_eq!(inline.suffix_start, 3);
        assert_eq!(inline.target_url, "https://github.com/");
        assert_eq!(inline.suggestion_index, 0);
    }

    #[test]
    fn suppressed_autocomplete_url_is_hidden_from_suggestions_but_kept_in_history() {
        let mut h = sample_history();
        let entries_before = h.entries().to_vec();

        assert!(h.suppress_autocomplete_url("https://github.com"));
        assert!(!h.suppress_autocomplete_url("https://github.com/"));
        assert!(h.is_autocomplete_suppressed("https://github.com/"));

        // History entries remain untouched.
        assert_eq!(h.entries(), entries_before.as_slice());

        // Root GitHub suggestion is hidden, while the repo URL still appears.
        let results = h.suggest_for_address_bar("git", 8);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].url, "https://github.com/vetra-browser/vetra");

        // Round-trips through history.cfg serialization.
        let serialized = h.serialize();
        assert!(serialized.contains("hide_autocomplete = https://github.com\n"));
        let reparsed = BrowsingHistory::parse(&serialized);
        assert_eq!(reparsed.entries(), h.entries());
        assert_eq!(
            reparsed.suppressed_autocomplete_urls(),
            h.suppressed_autocomplete_urls()
        );
        let reparsed_results = reparsed.suggest_for_address_bar("git", 8);
        assert_eq!(reparsed_results.len(), 1);
        assert_eq!(
            reparsed_results[0].url,
            "https://github.com/vetra-browser/vetra"
        );

        // Clearing all history also clears suppressed autocomplete URLs.
        let mut cleared = reparsed;
        cleared.clear_range(crate::history::HistoryClearRange::AllTime, 10_000, 0);
        assert!(cleared.suppressed_autocomplete_urls().is_empty());
    }

    #[test]
    fn inline_autocomplete_skips_queries_with_spaces_or_non_prefix_matches() {
        let h = sample_history();
        let results = h.suggest_for_address_bar("vetra", 8);
        assert_eq!(results.len(), 1);
        assert!(compute_inline_autocomplete("vetra", &results).is_none());
        assert!(compute_inline_autocomplete("git hub", &results).is_none());
    }
}
