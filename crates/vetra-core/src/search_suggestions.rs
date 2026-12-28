use crate::history::HistorySuggestion;
use crate::i18n::Language;
use crate::search_engines::SearchEngineCatalog;
use crate::url::{InternalPage, strip_view_source_prefix};
use std::collections::HashSet;

pub const MAX_SEARCH_SUGGESTION_QUERY_CHARS: usize = 200;
const MAX_HISTORY_SLOTS_WHEN_MIXED: usize = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchSuggestionRequest {
    pub engine_id: String,
    pub engine_name: String,
    /// Non-empty when triggered via `<keyword> <query>` in the address bar.
    pub keyword_prefix: Option<String>,
    /// Raw search query sent to the engine (without keyword prefix).
    pub query: String,
    /// Full HTTP(S) autocomplete endpoint URL.
    pub suggest_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchSuggestionItem {
    /// Suggested search query text returned by the engine.
    pub query: String,
    /// Text placed in the address bar when navigating to this row with arrow keys.
    pub input_text: String,
    /// Final search results URL opened on click / Enter.
    pub target_url: String,
    /// Localized display name of the search engine.
    pub engine_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddressBarSuggestion {
    History(HistorySuggestion),
    Search(SearchSuggestionItem),
}

impl AddressBarSuggestion {
    #[must_use]
    pub fn target_url(&self) -> &str {
        match self {
            Self::History(item) => &item.url,
            Self::Search(item) => &item.target_url,
        }
    }

    #[must_use]
    pub fn address_bar_text(&self) -> &str {
        match self {
            Self::History(item) => &item.url,
            Self::Search(item) => &item.input_text,
        }
    }

    #[must_use]
    pub fn is_history(&self) -> bool {
        matches!(self, Self::History(_))
    }
}

fn looks_like_url_or_host(trimmed: &str) -> bool {
    if trimmed.contains(char::is_whitespace) {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if trimmed.contains("://")
        || lower.starts_with("about:")
        || lower.starts_with("data:")
        || lower.starts_with("file:")
        || lower.starts_with("javascript:")
        || lower.starts_with("chrome:")
        || lower.starts_with("devtools:")
        || lower.starts_with("vetra:")
        || lower.starts_with("mailto:")
        || lower == "localhost"
        || lower.starts_with("localhost:")
        || lower.starts_with("localhost/")
    {
        return true;
    }
    // Single token with a dot (domain, IPv4, file.ext) or bracketed IPv6 / host:port.
    if trimmed.contains('.') || trimmed.starts_with('[') {
        return true;
    }
    if let Some((before, after)) = trimmed.split_once(':')
        && !before.is_empty()
        && !after.is_empty()
        && after
            .split(['/', '?', '#'])
            .next()
            .is_some_and(|port| !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()))
    {
        return true;
    }
    false
}

/// Resolves whether the current address bar input should trigger a search engine
/// autocomplete request, respecting keyword searches (`ya погода`) and never
/// leaking URLs, domains, or internal schemes to search engines.
pub fn resolve_search_suggestion_request(
    raw_input: &str,
    catalog: &SearchEngineCatalog,
    language: Language,
) -> Option<SearchSuggestionRequest> {
    let trimmed = raw_input.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_SEARCH_SUGGESTION_QUERY_CHARS {
        return None;
    }
    if InternalPage::parse(trimmed).is_some() || strip_view_source_prefix(trimmed).is_some() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if trimmed.contains("://")
        || lower.starts_with("about:")
        || lower.starts_with("data:")
        || lower.starts_with("file:")
        || lower.starts_with("javascript:")
        || lower.starts_with("chrome:")
        || lower.starts_with("devtools:")
        || lower.starts_with("vetra:")
        || lower.starts_with("mailto:")
    {
        return None;
    }

    // Address-bar keyword search (`<keyword> <query>`, e.g. `ya погода` or `g Node.js`).
    if let Some(ws_idx) = trimmed.find(char::is_whitespace) {
        let head = &trimmed[..ws_idx];
        let tail = trimmed[ws_idx..].trim();
        if !tail.is_empty()
            && let Some(engine) = catalog.find_by_keyword(head)
        {
            let suggest_url = engine.suggest_url(tail)?;
            return Some(SearchSuggestionRequest {
                engine_id: engine.id.clone(),
                engine_name: engine.display_name(language).to_string(),
                keyword_prefix: Some(head.to_string()),
                query: tail.to_string(),
                suggest_url,
            });
        }
    }

    if looks_like_url_or_host(trimmed) {
        return None;
    }

    let engine = catalog.default_engine();
    let suggest_url = engine.suggest_url(trimmed)?;
    Some(SearchSuggestionRequest {
        engine_id: engine.id.clone(),
        engine_name: engine.display_name(language).to_string(),
        keyword_prefix: None,
        query: trimmed.to_string(),
        suggest_url,
    })
}

fn push_sanitized_suggestion(
    raw: &str,
    seen: &mut HashSet<String>,
    out: &mut Vec<String>,
    max_results: usize,
) {
    if out.len() >= max_results {
        return;
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return;
    }
    let key = trimmed.to_lowercase();
    if seen.insert(key) {
        out.push(trimmed.to_string());
    }
}

/// Parses `OpenSearch` JSON (`["query", ["s1", ...]]`), object (`{"suggestions": [...]}`),
/// or phrase-object arrays (`[{"phrase": "..."}]`) into deduplicated suggestion strings.
#[must_use]
pub fn parse_search_suggestions_response(body: &[u8], max_results: usize) -> Vec<String> {
    if body.is_empty() || max_results == 0 {
        return Vec::new();
    }
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(body) else {
        return Vec::new();
    };

    let mut out = Vec::with_capacity(max_results.min(16));
    let mut seen = HashSet::new();

    match value {
        // Standard OpenSearch Suggestions JSON: ["query", ["s1", "s2", ...], ...]
        // Also supports DuckDuckGo's legacy [{"phrase": "..."}, ...] array.
        serde_json::Value::Array(arr) => {
            if let Some(serde_json::Value::Array(items)) = arr.get(1) {
                for item in items {
                    if let Some(s) = item.as_str() {
                        push_sanitized_suggestion(s, &mut seen, &mut out, max_results);
                    }
                }
            } else {
                for item in &arr {
                    if let Some(s) = item.get("phrase").and_then(|v| v.as_str()) {
                        push_sanitized_suggestion(s, &mut seen, &mut out, max_results);
                    } else if let Some(s) = item.as_str() {
                        push_sanitized_suggestion(s, &mut seen, &mut out, max_results);
                    }
                }
            }
        }
        // Ecosia / generic JSON object: {"query": "...", "suggestions": ["s1", ...]}
        serde_json::Value::Object(map) => {
            if let Some(serde_json::Value::Array(items)) = map.get("suggestions") {
                for item in items {
                    if let Some(s) = item.as_str() {
                        push_sanitized_suggestion(s, &mut seen, &mut out, max_results);
                    } else if let Some(s) = item
                        .get("phrase")
                        .or_else(|| item.get("value"))
                        .and_then(|v| v.as_str())
                    {
                        push_sanitized_suggestion(s, &mut seen, &mut out, max_results);
                    }
                }
            }
        }
        _ => {}
    }

    out
}

#[must_use]
pub fn build_search_suggestion_items(
    request: &SearchSuggestionRequest,
    suggestions: &[String],
    catalog: &SearchEngineCatalog,
) -> Vec<SearchSuggestionItem> {
    let Some(engine) = catalog.get(&request.engine_id) else {
        return Vec::new();
    };
    suggestions
        .iter()
        .map(|query| {
            let input_text = match request.keyword_prefix {
                Some(ref kw) => format!("{kw} {query}"),
                None => query.clone(),
            };
            SearchSuggestionItem {
                query: query.clone(),
                input_text,
                target_url: engine.search_url(query),
                engine_name: request.engine_name.clone(),
            }
        })
        .collect()
}

/// Combines history suggestions (shown first) and search engine suggestions up to `max_results`,
/// balancing slots when both sources are present and deduplicating identical target URLs.
pub fn merge_address_bar_suggestions(
    history: &[HistorySuggestion],
    search: &[SearchSuggestionItem],
    max_results: usize,
) -> Vec<AddressBarSuggestion> {
    if max_results == 0 {
        return Vec::new();
    }
    if search.is_empty() {
        return history
            .iter()
            .take(max_results)
            .cloned()
            .map(AddressBarSuggestion::History)
            .collect();
    }
    if history.is_empty() {
        return search
            .iter()
            .take(max_results)
            .cloned()
            .map(AddressBarSuggestion::Search)
            .collect();
    }

    let history_cap = MAX_HISTORY_SLOTS_WHEN_MIXED.min(max_results);
    let desired_search = search.len().min(max_results.saturating_sub(history_cap));
    let history_take = history
        .len()
        .min(max_results.saturating_sub(desired_search));

    let mut merged = Vec::with_capacity(max_results);
    let mut seen_urls = HashSet::with_capacity(max_results);

    for item in history.iter().take(history_take) {
        if seen_urls.insert(item.url.clone()) {
            merged.push(AddressBarSuggestion::History(item.clone()));
        }
    }
    for item in search {
        if merged.len() >= max_results {
            break;
        }
        if seen_urls.insert(item.target_url.clone()) {
            merged.push(AddressBarSuggestion::Search(item.clone()));
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search_engines::SearchEngineDraft;
    use crate::url::SearchEngine;

    #[test]
    fn resolves_default_engine_and_keyword_search_requests() {
        let catalog = SearchEngineCatalog::default();

        let req = resolve_search_suggestion_request("rust gpui", &catalog, Language::Russian)
            .expect("expected default engine request");
        assert_eq!(req.engine_id, "google");
        assert_eq!(req.engine_name, "Google");
        assert_eq!(req.keyword_prefix, None);
        assert_eq!(req.query, "rust gpui");
        assert_eq!(
            req.suggest_url,
            "https://suggestqueries.google.com/complete/search?client=firefox&q=rust+gpui"
        );

        // Keyword search switches to Yandex and preserves dots inside the query.
        let ya = resolve_search_suggestion_request("ya Node.js", &catalog, Language::Russian)
            .expect("expected yandex keyword request");
        assert_eq!(ya.engine_id, "yandex");
        assert_eq!(ya.engine_name, "Яндекс");
        assert_eq!(ya.keyword_prefix.as_deref(), Some("ya"));
        assert_eq!(ya.query, "Node.js");
        assert_eq!(
            ya.suggest_url,
            "https://suggest.yandex.ru/suggest-ff.cgi?part=Node.js"
        );
    }

    #[test]
    fn never_sends_urls_domains_schemes_or_overlong_queries_to_search_engines() {
        let catalog = SearchEngineCatalog::default();
        for blocked in [
            "",
            "   ",
            "https://example.com/secret?token=123",
            "http://intranet/admin",
            "example.com",
            "localhost",
            "localhost:8080",
            "127.0.0.1:3000",
            "vetra://settings",
            "about:blank",
            "javascript:alert(1)",
            "view-source:https://example.com",
            "file:///C:/secret.txt",
        ] {
            assert!(
                resolve_search_suggestion_request(blocked, &catalog, Language::English).is_none(),
                "expected no search suggestion request for `{blocked}`"
            );
        }

        let too_long = "a".repeat(MAX_SEARCH_SUGGESTION_QUERY_CHARS + 1);
        assert!(
            resolve_search_suggestion_request(&too_long, &catalog, Language::English).is_none()
        );
    }

    #[test]
    fn custom_engine_without_suggest_url_returns_none() {
        let mut catalog = SearchEngineCatalog::default();
        catalog
            .add_custom(
                &SearchEngineDraft {
                    name: "MySite".to_string(),
                    keyword: "ms".to_string(),
                    url_template: "https://mysite.example/search?q=%s".to_string(),
                },
                Language::English,
            )
            .unwrap();
        assert!(
            resolve_search_suggestion_request("ms query", &catalog, Language::English).is_none()
        );
    }

    #[test]
    fn parses_opensearch_ddg_and_ecosia_formats_with_sanitization_and_dedup() {
        // OpenSearch JSON (Google, Bing, Yandex, Brave, Startpage, DDG type=list)
        let opensearch =
            br#"["rust", ["rust lang", "  Rust Lang ", "rust\nline", "", "rust book"]]"#;
        assert_eq!(
            parse_search_suggestions_response(opensearch, 8),
            vec!["rust lang".to_string(), "rust book".to_string()]
        );

        // DuckDuckGo phrase array
        let ddg = br#"[{"phrase":"weather today"},{"phrase":"weather tomorrow"}]"#;
        assert_eq!(
            parse_search_suggestions_response(ddg, 8),
            vec!["weather today".to_string(), "weather tomorrow".to_string()]
        );

        // Ecosia object format
        let ecosia = br#"{"query":"eco","suggestions":["ecosia","ecology","economy"]}"#;
        assert_eq!(
            parse_search_suggestions_response(ecosia, 2),
            vec!["ecosia".to_string(), "ecology".to_string()]
        );

        // Invalid JSON fails safely
        assert_eq!(
            parse_search_suggestions_response(b"<html>not json</html>", 8),
            [] as [String; 0]
        );
    }

    #[test]
    fn merges_history_and_search_suggestions_with_slot_balance_and_dedup() {
        let catalog = SearchEngineCatalog::with_builtin_default(SearchEngine::Google);
        let req = resolve_search_suggestion_request("rust", &catalog, Language::English).unwrap();
        let search_items = build_search_suggestion_items(
            &req,
            &[
                "rust".to_string(),
                "rust book".to_string(),
                "rust cargo".to_string(),
                "rust docs".to_string(),
                "rust playground".to_string(),
            ],
            &catalog,
        );
        let history_items: Vec<HistorySuggestion> = (0..6)
            .map(|i| HistorySuggestion {
                url: if i == 0 {
                    // Matches `rust` search URL to verify deduplication.
                    "https://www.google.com/search?q=rust".to_string()
                } else {
                    format!("https://rust-example-{i}.org/")
                },
                title: format!("Rust {i}"),
                display_url: format!("rust-example-{i}.org"),
                visit_count: 1,
                last_visited_at_ms: 1000 + i64::from(i),
            })
            .collect();

        let merged = merge_address_bar_suggestions(&history_items, &search_items, 8);
        assert_eq!(merged.len(), 8);
        // First 4 are history, remaining 4 are non-duplicate search suggestions.
        assert!(merged[..4].iter().all(AddressBarSuggestion::is_history));
        assert!(merged[4..].iter().all(|s| !s.is_history()));
        // Duplicate search URL for "rust" was skipped.
        assert_eq!(merged[4].address_bar_text(), "rust book");
    }
}
