use crate::i18n::Language;
use crate::url::{SearchEngine, encode_search_query, url_origin_key};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchEngineEntry {
    pub id: String,
    pub name: String,
    pub keyword: String,
    pub url_template: String,
    #[serde(default)]
    pub suggest_url_template: Option<String>,
}

impl Default for SearchEngineEntry {
    fn default() -> Self {
        Self::from_builtin(SearchEngine::Google)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchEngineDraft {
    pub name: String,
    pub keyword: String,
    pub url_template: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchEngineValidationError {
    EmptyName,
    EmptyUrl,
    InvalidUrlScheme,
    MissingQueryPlaceholder,
    KeywordContainsWhitespace,
    DuplicateKeyword {
        keyword: String,
        conflicting_name: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchEngineCatalog {
    entries: Vec<SearchEngineEntry>,
    default_id: String,
    next_custom_seq: u32,
}

impl Default for SearchEngineCatalog {
    fn default() -> Self {
        Self::with_builtin_default(SearchEngine::Google)
    }
}

fn encode_raw_path_query(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(trimmed.len() + 8);
    for &byte in trimmed.as_bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'~'
            | b'/'
            | b':'
            | b'@'
            | b'!'
            | b'$'
            | b'&'
            | b'\''
            | b'('
            | b')'
            | b'*'
            | b'+'
            | b','
            | b';'
            | b'='
            | b'?' => out.push(byte as char),
            other => {
                use std::fmt::Write;
                let _ = write!(out, "%{other:02X}");
            }
        }
    }
    out
}

fn normalize_draft_url_template(raw: &str) -> Result<String, SearchEngineValidationError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(SearchEngineValidationError::EmptyUrl);
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(SearchEngineValidationError::InvalidUrlScheme);
    }

    let with_scheme = if let Some((scheme, _rest)) = trimmed.split_once("://") {
        if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
            return Err(SearchEngineValidationError::InvalidUrlScheme);
        }
        trimmed.to_string()
    } else {
        // Reject `javascript:...`, `data:...`, `file:...`, `vetra:...` without `://`.
        let head = trimmed.split(['/', '?', '#']).next().unwrap_or(trimmed);
        if let Some((before_colon, after_colon)) = head.split_once(':') {
            let is_host_port = !before_colon.is_empty()
                && (before_colon.contains('.') || before_colon.eq_ignore_ascii_case("localhost"))
                && !after_colon.is_empty()
                && after_colon.chars().all(|c| c.is_ascii_digit());
            if !is_host_port {
                return Err(SearchEngineValidationError::InvalidUrlScheme);
            }
        }
        if !head.contains('.') && !head.to_ascii_lowercase().starts_with("localhost") {
            return Err(SearchEngineValidationError::InvalidUrlScheme);
        }
        format!("https://{trimmed}")
    };

    if url_origin_key(&with_scheme).is_none() {
        return Err(SearchEngineValidationError::InvalidUrlScheme);
    }
    if !with_scheme.contains("%s") && !with_scheme.contains("%S") {
        return Err(SearchEngineValidationError::MissingQueryPlaceholder);
    }
    Ok(with_scheme)
}

fn escape_pipe_field(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '|' => out.push_str("\\|"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(ch),
        }
    }
    out
}

fn split_and_unescape_pipe_fields(line: &str) -> Vec<String> {
    let mut raw_parts: Vec<String> = Vec::with_capacity(4);
    let mut current = String::new();
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(next) = chars.next() {
                current.push('\\');
                current.push(next);
            } else {
                current.push('\\');
            }
        } else if ch == '|' {
            raw_parts.push(current);
            current = String::new();
        } else {
            current.push(ch);
        }
    }
    raw_parts.push(current);

    raw_parts
        .into_iter()
        .map(|part| {
            let trimmed = part.trim();
            let mut unescaped = String::with_capacity(trimmed.len());
            let mut it = trimmed.chars();
            while let Some(c) = it.next() {
                if c == '\\' {
                    match it.next() {
                        Some('\\') | None => unescaped.push('\\'),
                        Some('|') => unescaped.push('|'),
                        Some('n') => unescaped.push('\n'),
                        Some('r') => unescaped.push('\r'),
                        Some('t') => unescaped.push('\t'),
                        Some(other) => {
                            unescaped.push('\\');
                            unescaped.push(other);
                        }
                    }
                } else {
                    unescaped.push(c);
                }
            }
            unescaped
        })
        .collect()
}

fn parse_custom_seq(id: &str) -> Option<u32> {
    id.strip_prefix("custom-")?.parse::<u32>().ok()
}

impl SearchEngineEntry {
    #[must_use]
    pub fn from_builtin(engine: SearchEngine) -> Self {
        Self {
            id: engine.config_key().to_string(),
            name: engine.display_name(Language::English).to_string(),
            keyword: engine.default_keyword().to_string(),
            url_template: engine.default_url_template().to_string(),
            suggest_url_template: Some(engine.default_suggest_url_template().to_string()),
        }
    }

    #[must_use]
    pub fn builtin_kind(&self) -> Option<SearchEngine> {
        SearchEngine::ALL
            .into_iter()
            .find(|b| b.config_key() == self.id)
    }

    #[must_use]
    pub fn is_builtin(&self) -> bool {
        self.builtin_kind().is_some()
    }

    #[must_use]
    pub fn matches_builtin_default(&self, builtin: SearchEngine) -> bool {
        let name_matches = if builtin == SearchEngine::Yandex {
            self.name == "Yandex" || self.name == "Яндекс"
        } else {
            self.name == builtin.display_name(Language::English)
        };
        self.id == builtin.config_key()
            && name_matches
            && self.keyword == builtin.default_keyword()
            && self.url_template == builtin.default_url_template()
            && self.suggest_url_template.as_deref() == Some(builtin.default_suggest_url_template())
    }

    #[must_use]
    pub fn display_name(&self, language: Language) -> &str {
        if self.builtin_kind() == Some(SearchEngine::Yandex)
            && (self.name.eq_ignore_ascii_case("yandex") || self.name == "Яндекс")
        {
            return SearchEngine::Yandex.display_name(language);
        }
        &self.name
    }

    #[must_use]
    pub fn host_label(&self) -> String {
        if let Some(origin) = url_origin_key(&self.url_template)
            && let Some((_, authority)) = origin.split_once("://")
        {
            return authority
                .strip_prefix("www.")
                .unwrap_or(authority)
                .to_string();
        }
        self.url_template.clone()
    }

    #[must_use]
    pub fn origin_url(&self) -> Option<String> {
        url_origin_key(&self.url_template).map(|origin| format!("{origin}/"))
    }

    #[must_use]
    pub fn favicon_candidate_urls(&self) -> Vec<String> {
        let Some(origin_key) = url_origin_key(&self.url_template) else {
            return Vec::new();
        };
        let origin_slash = format!("{origin_key}/");
        let mut urls: Vec<String> = Vec::with_capacity(3);

        // Prefer curated high-resolution icons whenever the URL origin matches a known provider.
        for preset in SearchEngine::ALL {
            if preset.origin_url() == origin_slash {
                for &cand in preset.favicon_candidate_urls() {
                    let s = cand.to_string();
                    if !urls.contains(&s) {
                        urls.push(s);
                    }
                }
            }
        }

        let direct_ico = format!("{origin_slash}favicon.ico");
        if !urls.contains(&direct_ico) {
            urls.push(direct_ico);
        }

        // Fallback to parent domain `/favicon.ico` for subdomains (e.g. `www.youtube.com` -> `youtube.com`,
        // `search.example.org` -> `example.org`) in case the subdomain itself has no `/favicon.ico`.
        if let Some((scheme, host_port)) = origin_key.split_once("://")
            && !host_port.contains(':')
        {
            let labels: Vec<&str> = host_port.split('.').collect();
            if labels.len() >= 3 {
                let apex = format!(
                    "{scheme}://{}.{}/favicon.ico",
                    labels[labels.len() - 2],
                    labels[labels.len() - 1]
                );
                if !urls.contains(&apex) {
                    urls.push(apex);
                }
            }
        }

        urls
    }

    #[must_use]
    pub fn search_url(&self, raw_query: &str) -> String {
        substitute_query_template(&self.url_template, raw_query)
    }

    pub fn suggest_url(&self, raw_query: &str) -> Option<String> {
        let template = self
            .suggest_url_template
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())?;
        Some(substitute_query_template(template, raw_query))
    }

    #[must_use]
    pub fn selection_search_url(&self, selection_text: &str) -> Option<String> {
        let capped: String = selection_text.trim().chars().take(1024).collect();
        (!capped.is_empty()).then(|| self.search_url(&capped))
    }
}

fn substitute_query_template(template: &str, raw_query: &str) -> String {
    let has_lower = template.contains("%s");
    let has_upper = template.contains("%S");
    if !has_lower && !has_upper {
        let encoded = encode_search_query(raw_query);
        return format!("{template}{encoded}");
    }
    let encoded_std = has_lower.then(|| encode_search_query(raw_query));
    let encoded_raw = has_upper.then(|| encode_raw_path_query(raw_query));

    let mut out = String::with_capacity(template.len() + raw_query.len() + 16);
    let bytes = template.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 1 < bytes.len() {
            if bytes[i + 1] == b's'
                && let Some(ref rep) = encoded_std
            {
                out.push_str(rep);
                i += 2;
                continue;
            } else if bytes[i + 1] == b'S'
                && let Some(ref rep) = encoded_raw
            {
                out.push_str(rep);
                i += 2;
                continue;
            }
        }
        let ch = template[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

impl SearchEngineCatalog {
    pub fn with_builtin_default(default_engine: SearchEngine) -> Self {
        let entries = SearchEngine::ALL
            .into_iter()
            .map(SearchEngineEntry::from_builtin)
            .collect();
        Self {
            entries,
            default_id: default_engine.config_key().to_string(),
            next_custom_seq: 1,
        }
    }

    pub fn from_serialized_items(items: Vec<SearchEngineEntry>, default_id: Option<&str>) -> Self {
        let mut deduped: Vec<SearchEngineEntry> = Vec::with_capacity(items.len());
        let mut max_seq = 0u32;
        for mut item in items {
            item.id = item.id.trim().to_string();
            item.name = item.name.trim().to_string();
            item.keyword = item.keyword.trim().to_string();
            if item.id.is_empty() || item.name.is_empty() {
                continue;
            }
            let Ok(norm_url) = normalize_draft_url_template(&item.url_template) else {
                continue;
            };
            item.url_template = norm_url;
            if item.keyword.chars().any(char::is_whitespace)
                || (!item.keyword.is_empty()
                    && deduped
                        .iter()
                        .any(|e| e.keyword.eq_ignore_ascii_case(&item.keyword)))
            {
                item.keyword.clear();
            }
            if let Some(seq) = parse_custom_seq(&item.id) {
                max_seq = max_seq.max(seq);
            }
            if let Some(existing) = deduped.iter_mut().find(|e| e.id == item.id) {
                *existing = item;
            } else {
                deduped.push(item);
            }
        }

        if deduped.is_empty() {
            let fallback_builtin = default_id
                .and_then(SearchEngine::parse_config_key)
                .unwrap_or_default();
            return Self::with_builtin_default(fallback_builtin);
        }

        let resolved_default = default_id
            .map(str::trim)
            .and_then(|raw| {
                if deduped.iter().any(|e| e.id == raw) {
                    Some(raw.to_string())
                } else if let Some(preset) = SearchEngine::parse_config_key(raw)
                    && deduped.iter().any(|e| e.id == preset.config_key())
                {
                    Some(preset.config_key().to_string())
                } else {
                    None
                }
            })
            .unwrap_or_else(|| deduped[0].id.clone());

        Self {
            entries: deduped,
            default_id: resolved_default,
            next_custom_seq: max_seq.saturating_add(1).max(1),
        }
    }

    #[must_use]
    pub fn entries(&self) -> &[SearchEngineEntry] {
        &self.entries
    }

    #[must_use]
    pub fn default_id(&self) -> &str {
        &self.default_id
    }

    #[must_use]
    pub fn default_engine(&self) -> &SearchEngineEntry {
        self.get(&self.default_id)
            .unwrap_or_else(|| &self.entries[0])
    }

    #[must_use]
    pub fn get(&self, id: &str) -> Option<&SearchEngineEntry> {
        self.entries.iter().find(|e| e.id == id)
    }

    #[must_use]
    pub fn find_by_keyword(&self, keyword: &str) -> Option<&SearchEngineEntry> {
        let kw = keyword.trim();
        if kw.is_empty() {
            return None;
        }
        self.entries
            .iter()
            .find(|e| !e.keyword.is_empty() && e.keyword.eq_ignore_ascii_case(kw))
    }

    pub fn set_default(&mut self, id: &str) -> bool {
        if self.default_id == id || !self.entries.iter().any(|e| e.id == id) {
            return false;
        }
        self.default_id = id.to_string();
        true
    }

    #[must_use]
    pub fn can_remove(&self) -> bool {
        self.entries.len() > 1
    }

    /// Validates and normalizes a [`SearchEngineDraft`] before inserting or updating an entry.
    ///
    /// # Errors
    ///
    /// Returns [`SearchEngineValidationError`] if the name is empty, the keyword contains
    /// whitespace or control characters, the keyword duplicates another entry, or the URL
    /// template is invalid.
    pub fn validate_draft(
        &self,
        editing_id: Option<&str>,
        draft: &SearchEngineDraft,
        language: Language,
    ) -> Result<SearchEngineDraft, SearchEngineValidationError> {
        let name = draft.name.trim();
        if name.is_empty() {
            return Err(SearchEngineValidationError::EmptyName);
        }
        let keyword = draft.keyword.trim();
        if keyword.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(SearchEngineValidationError::KeywordContainsWhitespace);
        }
        if !keyword.is_empty()
            && let Some(conflict) = self.entries.iter().find(|e| {
                Some(e.id.as_str()) != editing_id && e.keyword.eq_ignore_ascii_case(keyword)
            })
        {
            return Err(SearchEngineValidationError::DuplicateKeyword {
                keyword: keyword.to_string(),
                conflicting_name: conflict.display_name(language).to_string(),
            });
        }
        let url_template = normalize_draft_url_template(&draft.url_template)?;
        Ok(SearchEngineDraft {
            name: name.to_string(),
            keyword: keyword.to_string(),
            url_template,
        })
    }

    /// Validates `draft`, adds it as a new custom search engine, and returns its assigned ID.
    ///
    /// # Errors
    ///
    /// Returns [`SearchEngineValidationError`] if `draft` fails validation.
    pub fn add_custom(
        &mut self,
        draft: &SearchEngineDraft,
        language: Language,
    ) -> Result<String, SearchEngineValidationError> {
        let validated = self.validate_draft(None, draft, language)?;
        let mut seq = self.next_custom_seq.max(1);
        let id = loop {
            let candidate = format!("custom-{seq}");
            seq = seq.saturating_add(1);
            if !self.entries.iter().any(|e| e.id == candidate) {
                break candidate;
            }
        };
        self.next_custom_seq = seq;
        self.entries.push(SearchEngineEntry {
            id: id.clone(),
            name: validated.name,
            keyword: validated.keyword,
            url_template: validated.url_template,
            suggest_url_template: None,
        });
        Ok(id)
    }

    /// Validates `draft` and updates the search engine with `id`, returning `Ok(true)` if any
    /// field changed.
    ///
    /// # Errors
    ///
    /// Returns [`SearchEngineValidationError`] if `draft` fails validation.
    pub fn update_entry(
        &mut self,
        id: &str,
        draft: &SearchEngineDraft,
        language: Language,
    ) -> Result<bool, SearchEngineValidationError> {
        let validated = self.validate_draft(Some(id), draft, language)?;
        let Some(entry) = self.entries.iter_mut().find(|e| e.id == id) else {
            return Ok(false);
        };
        let stored_name = if entry.builtin_kind() == Some(SearchEngine::Yandex)
            && (validated.name == "Яндекс" || validated.name.eq_ignore_ascii_case("yandex"))
        {
            "Yandex".to_string()
        } else {
            validated.name
        };
        let changed = entry.name != stored_name
            || entry.keyword != validated.keyword
            || entry.url_template != validated.url_template;
        entry.name = stored_name;
        entry.keyword = validated.keyword;
        entry.url_template = validated.url_template;
        Ok(changed)
    }

    pub fn remove_entry(&mut self, id: &str) -> Option<usize> {
        if self.entries.len() <= 1 {
            return None;
        }
        let idx = self.entries.iter().position(|e| e.id == id)?;
        self.entries.remove(idx);
        if self.default_id == id {
            self.default_id = self.entries[0].id.clone();
        }
        Some(idx)
    }

    #[must_use]
    pub fn fallback_default_after_removing(&self, id: &str) -> Option<&SearchEngineEntry> {
        if self.entries.len() <= 1 || self.default_id != id || self.get(id).is_none() {
            return None;
        }
        self.entries.iter().find(|e| e.id != id)
    }

    #[must_use]
    pub fn has_modified_or_missing_builtins(&self) -> bool {
        for builtin in SearchEngine::ALL {
            let Some(entry) = self.get(builtin.config_key()) else {
                return true;
            };
            if !entry.matches_builtin_default(builtin) {
                return true;
            }
        }
        false
    }

    pub fn restore_builtin_engines(&mut self) -> bool {
        if !self.has_modified_or_missing_builtins() {
            return false;
        }
        let builtins: Vec<SearchEngineEntry> = SearchEngine::ALL
            .into_iter()
            .map(SearchEngineEntry::from_builtin)
            .collect();
        let mut custom_entries: Vec<SearchEngineEntry> =
            self.entries.drain(..).filter(|e| !e.is_builtin()).collect();
        for custom in &mut custom_entries {
            if !custom.keyword.is_empty()
                && builtins
                    .iter()
                    .any(|b| b.keyword.eq_ignore_ascii_case(&custom.keyword))
            {
                custom.keyword.clear();
            }
        }
        self.entries = builtins;
        self.entries.extend(custom_entries);
        if !self.entries.iter().any(|e| e.id == self.default_id) {
            self.default_id = SearchEngine::Google.config_key().to_string();
        }
        true
    }

    pub fn serialize_item_line(entry: &SearchEngineEntry) -> String {
        let default_suggest = entry
            .builtin_kind()
            .map(SearchEngine::default_suggest_url_template);
        let include_suggest = entry.suggest_url_template.as_deref() != default_suggest;
        if include_suggest {
            format!(
                "{} | {} | {} | {} | {}",
                escape_pipe_field(&entry.id),
                escape_pipe_field(&entry.name),
                escape_pipe_field(&entry.keyword),
                escape_pipe_field(&entry.url_template),
                escape_pipe_field(entry.suggest_url_template.as_deref().unwrap_or("")),
            )
        } else {
            format!(
                "{} | {} | {} | {}",
                escape_pipe_field(&entry.id),
                escape_pipe_field(&entry.name),
                escape_pipe_field(&entry.keyword),
                escape_pipe_field(&entry.url_template),
            )
        }
    }

    pub fn parse_item_line(raw: &str) -> Option<SearchEngineEntry> {
        let parts = split_and_unescape_pipe_fields(raw);
        if parts.len() != 4 && parts.len() != 5 {
            return None;
        }
        let id = parts[0].trim();
        let name = parts[1].trim();
        let keyword = parts[2].trim();
        let url_template = normalize_draft_url_template(&parts[3]).ok()?;
        if id.is_empty() || name.is_empty() {
            return None;
        }
        let suggest_url_template = if parts.len() == 5 {
            let raw_suggest = parts[4].trim();
            if raw_suggest.is_empty() {
                None
            } else {
                normalize_draft_url_template(raw_suggest).ok()
            }
        } else {
            SearchEngine::ALL
                .into_iter()
                .find(|b| b.config_key() == id)
                .map(|b| b.default_suggest_url_template().to_string())
        };
        Some(SearchEngineEntry {
            id: id.to_string(),
            name: name.to_string(),
            keyword: if keyword.chars().any(char::is_whitespace) {
                String::new()
            } else {
                keyword.to_string()
            },
            url_template,
            suggest_url_template,
        })
    }
}

pub fn normalize_url_with_search_engines(input: &str, catalog: &SearchEngineCatalog) -> String {
    let trimmed = input.trim();
    if let Some(target) = crate::url::normalize_navigation_target(trimmed) {
        return target;
    }

    // Address-bar keyword search (`<keyword> <query>`, e.g. `yt rust` or `w Node.js`).
    if let Some(ws_idx) = trimmed.find(char::is_whitespace) {
        let head = &trimmed[..ws_idx];
        let tail = trimmed[ws_idx..].trim();
        if !tail.is_empty()
            && let Some(engine) = catalog.find_by_keyword(head)
        {
            return engine.search_url(tail);
        }
    }

    catalog.default_engine().search_url(trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_catalog_seeds_seven_presets_with_google_default_and_keywords() {
        let catalog = SearchEngineCatalog::default();
        assert_eq!(catalog.entries().len(), 7);
        assert_eq!(catalog.default_id(), "google");
        assert_eq!(catalog.default_engine().name, "Google");
        assert_eq!(catalog.default_engine().keyword, "g");
        assert!(!catalog.has_modified_or_missing_builtins());

        let yandex = catalog.get("yandex").expect("yandex preset");
        assert_eq!(yandex.display_name(Language::English), "Yandex");
        assert_eq!(yandex.display_name(Language::Russian), "Яндекс");
        assert_eq!(yandex.keyword, "ya");
        assert_eq!(yandex.host_label(), "ya.ru");
        assert_eq!(yandex.origin_url().as_deref(), Some("https://ya.ru/"));
    }

    #[test]
    fn substitutes_encoded_query_for_lowercase_and_uppercase_placeholders() {
        let yt = SearchEngineEntry {
            id: "custom-1".to_string(),
            name: "YouTube".to_string(),
            keyword: "yt".to_string(),
            url_template: "https://www.youtube.com/results?search_query=%s".to_string(),
            suggest_url_template: None,
        };
        assert_eq!(
            yt.search_url("rust & gpui 100%"),
            "https://www.youtube.com/results?search_query=rust+%26+gpui+100%25"
        );
        assert_eq!(yt.host_label(), "youtube.com");
        assert_eq!(yt.origin_url().as_deref(), Some("https://www.youtube.com/"));
        assert_eq!(
            yt.favicon_candidate_urls(),
            vec![
                "https://www.youtube.com/favicon.ico".to_string(),
                "https://youtube.com/favicon.ico".to_string(),
            ]
        );

        let archive = SearchEngineEntry {
            id: "custom-2".to_string(),
            name: "Wayback".to_string(),
            keyword: "wb".to_string(),
            url_template: "https://web.archive.org/web/*/%S".to_string(),
            suggest_url_template: None,
        };
        assert_eq!(
            archive.search_url("https://example.com/a b"),
            "https://web.archive.org/web/*/https://example.com/a%20b"
        );
    }

    #[test]
    fn keyword_search_resolves_in_address_bar_without_breaking_urls_or_bare_tokens() {
        let mut catalog = SearchEngineCatalog::default();
        let yt_id = catalog
            .add_custom(
                &SearchEngineDraft {
                    name: "YouTube".to_string(),
                    keyword: "yt".to_string(),
                    url_template: "youtube.com/results?search_query=%s".to_string(),
                },
                Language::Russian,
            )
            .expect("add youtube");
        assert_eq!(yt_id, "custom-1");
        assert_eq!(
            catalog.get("custom-1").unwrap().url_template,
            "https://youtube.com/results?search_query=%s"
        );

        // Keyword + query (including queries containing dots like "Node.js") uses that engine.
        assert_eq!(
            normalize_url_with_search_engines("yt Node.js tutorial", &catalog),
            "https://youtube.com/results?search_query=Node.js+tutorial"
        );
        assert_eq!(
            normalize_url_with_search_engines("YA погода", &catalog),
            "https://ya.ru/search/?text=%D0%BF%D0%BE%D0%B3%D0%BE%D0%B4%D0%B0"
        );

        // Bare keyword without query searches the default engine for that literal word.
        assert_eq!(
            normalize_url_with_search_engines("yt", &catalog),
            "https://www.google.com/search?q=yt"
        );

        // Domains, schemes, and internal pages remain untouched.
        assert_eq!(
            normalize_url_with_search_engines("rust-lang.org", &catalog),
            "https://rust-lang.org"
        );
        assert_eq!(
            normalize_url_with_search_engines("localhost:9876", &catalog),
            "http://localhost:9876"
        );
        assert_eq!(
            normalize_url_with_search_engines("localhost", &catalog),
            "http://localhost"
        );
        assert_eq!(
            normalize_url_with_search_engines("127.0.0.1:9876/health", &catalog),
            "http://127.0.0.1:9876/health"
        );
        assert_eq!(
            normalize_url_with_search_engines("[::1]:9876", &catalog),
            "http://[::1]:9876"
        );
        assert_eq!(
            normalize_url_with_search_engines("devbox:3000", &catalog),
            "http://devbox:3000"
        );
        assert_eq!(
            normalize_url_with_search_engines("vetra://settings", &catalog),
            "vetra://settings/general"
        );
        assert_eq!(
            normalize_url_with_search_engines("vetra://settings/tabs/", &catalog),
            "vetra://settings/tabs"
        );
    }

    #[test]
    fn rejects_invalid_search_engine_drafts() {
        let catalog = SearchEngineCatalog::default();

        assert_eq!(
            catalog.validate_draft(
                None,
                &SearchEngineDraft {
                    name: "   ".to_string(),
                    keyword: String::new(),
                    url_template: "https://example.com/?q=%s".to_string(),
                },
                Language::English
            ),
            Err(SearchEngineValidationError::EmptyName)
        );
        assert_eq!(
            catalog.validate_draft(
                None,
                &SearchEngineDraft {
                    name: "XSS".to_string(),
                    keyword: String::new(),
                    url_template: "javascript:alert('%s')".to_string(),
                },
                Language::English
            ),
            Err(SearchEngineValidationError::InvalidUrlScheme)
        );
        assert_eq!(
            catalog.validate_draft(
                None,
                &SearchEngineDraft {
                    name: "NoPlaceholder".to_string(),
                    keyword: String::new(),
                    url_template: "https://example.com/search".to_string(),
                },
                Language::English
            ),
            Err(SearchEngineValidationError::MissingQueryPlaceholder)
        );
        assert_eq!(
            catalog.validate_draft(
                None,
                &SearchEngineDraft {
                    name: "BadKw".to_string(),
                    keyword: "two words".to_string(),
                    url_template: "https://example.com/?q=%s".to_string(),
                },
                Language::English
            ),
            Err(SearchEngineValidationError::KeywordContainsWhitespace)
        );
        assert_eq!(
            catalog.validate_draft(
                None,
                &SearchEngineDraft {
                    name: "GitHub".to_string(),
                    keyword: "G".to_string(),
                    url_template: "https://github.com/search?q=%s".to_string(),
                },
                Language::English
            ),
            Err(SearchEngineValidationError::DuplicateKeyword {
                keyword: "G".to_string(),
                conflicting_name: "Google".to_string(),
            })
        );
    }

    #[test]
    fn edits_deletes_and_restores_builtins_preserving_custom_engines() {
        let mut catalog = SearchEngineCatalog::default();

        let changed = catalog
            .update_entry(
                "google",
                &SearchEngineDraft {
                    name: "Google Custom".to_string(),
                    keyword: "g".to_string(),
                    url_template: "https://www.google.com/search?q=%s&hl=ru".to_string(),
                },
                Language::Russian,
            )
            .expect("update google");
        assert!(changed);
        assert!(catalog.has_modified_or_missing_builtins());

        assert_eq!(catalog.fallback_default_after_removing("bing"), None);
        assert_eq!(
            catalog
                .fallback_default_after_removing("google")
                .map(|e| e.id.as_str()),
            Some("duckduckgo")
        );

        assert_eq!(catalog.remove_entry("google"), Some(0));
        assert_eq!(catalog.default_id(), "duckduckgo");

        let custom_id = catalog
            .add_custom(
                &SearchEngineDraft {
                    name: "GitHub | Code".to_string(),
                    keyword: "g".to_string(),
                    url_template: "https://github.com/search?q=%s&type=code|commits".to_string(),
                },
                Language::English,
            )
            .expect("add github");
        assert!(catalog.set_default(&custom_id));
        assert_eq!(catalog.default_id(), custom_id);

        assert!(catalog.restore_builtin_engines());
        assert!(!catalog.has_modified_or_missing_builtins());
        assert_eq!(catalog.entries().len(), 8);
        assert_eq!(catalog.get("google").unwrap().name, "Google");
        assert_eq!(catalog.get("google").unwrap().keyword, "g");
        let kept_custom = catalog.get(&custom_id).expect("custom engine preserved");
        assert_eq!(kept_custom.name, "GitHub | Code");
        assert_eq!(kept_custom.keyword, "");
        assert_eq!(catalog.default_id(), custom_id);

        let ids: Vec<String> = catalog.entries().iter().map(|e| e.id.clone()).collect();
        for id in &ids[..ids.len() - 1] {
            assert!(catalog.remove_entry(id).is_some());
        }
        assert_eq!(catalog.entries().len(), 1);
        assert!(!catalog.can_remove());
        assert_eq!(
            catalog.fallback_default_after_removing(catalog.default_id()),
            None
        );
        assert_eq!(catalog.remove_entry(&ids[ids.len() - 1]), None);
    }

    #[test]
    fn item_line_escaping_preserves_pipes_and_backslashes() {
        let entry = SearchEngineEntry {
            id: "custom-1".to_string(),
            name: r"Docs | Rust \ Std".to_string(),
            keyword: "rs".to_string(),
            url_template: "https://doc.rust-lang.org/std/?search=%s&f=a|b".to_string(),
            suggest_url_template: Some("https://doc.rust-lang.org/suggest?q=%s&f=a|b".to_string()),
        };
        let line = SearchEngineCatalog::serialize_item_line(&entry);
        let parsed = SearchEngineCatalog::parse_item_line(&line).expect("parse escaped line");
        assert_eq!(parsed, entry);
    }
}
