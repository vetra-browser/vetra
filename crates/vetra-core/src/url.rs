use crate::i18n::Language;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InternalPage {
    NewTab,
    History,
    Settings,
    About,
    Credits,
}

impl InternalPage {
    pub fn parse(url: &str) -> Option<Self> {
        let trimmed = url.trim().trim_end_matches('/');
        if trimmed.eq_ignore_ascii_case("vetra://newtab") {
            Some(Self::NewTab)
        } else if trimmed.eq_ignore_ascii_case("vetra://history") {
            Some(Self::History)
        } else if trimmed.eq_ignore_ascii_case("vetra://settings") {
            Some(Self::Settings)
        } else if trimmed.eq_ignore_ascii_case("vetra://about") {
            Some(Self::About)
        } else if trimmed.eq_ignore_ascii_case("vetra://credits")
            || trimmed.eq_ignore_ascii_case("vetra://licenses")
        {
            Some(Self::Credits)
        } else {
            None
        }
    }

    pub const fn url(self) -> &'static str {
        match self {
            Self::NewTab => "vetra://newtab",
            Self::History => "vetra://history",
            Self::Settings => "vetra://settings",
            Self::About => "vetra://about",
            Self::Credits => "vetra://credits",
        }
    }

    pub const fn title(self) -> &'static str {
        self.title_in(Language::English)
    }

    pub const fn title_in(self, language: Language) -> &'static str {
        match self {
            Self::NewTab => language.strings().new_tab,
            Self::History => language.strings().history_title,
            Self::Settings => language.strings().settings_title,
            Self::About => language.strings().menu_about,
            Self::Credits => language.strings().credits_tab_title,
        }
    }
}

pub fn normalize_url(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return "about:blank".to_string();
    }
    if let Some(page) = InternalPage::parse(trimmed) {
        return page.url().to_string();
    }
    if trimmed.contains("://") || trimmed.starts_with("about:") || trimmed.starts_with("data:") {
        return trimmed.to_string();
    }
    if !trimmed.contains(' ') && trimmed.contains('.') {
        return format!("https://{trimmed}");
    }
    let encoded = trimmed.replace(' ', "+");
    format!("https://duckduckgo.com/?q={encoded}")
}

/// Extracts a normalized `scheme://authority` key for `http://` and `https://` URLs so
/// same-site SPA / fragment navigations preserve the tab's favicon while cross-origin
/// or internal (`vetra://`, `about:`, `data:`) navigations clear stale favicons.
pub fn url_origin_key(url: &str) -> Option<String> {
    let trimmed = url.trim();
    let (scheme, rest) = trimmed.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = rest[..authority_end].trim();
    if authority.is_empty() {
        return None;
    }
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, hp)| hp);
    if host_port.is_empty() {
        return None;
    }
    Some(format!(
        "{}://{}",
        scheme.to_ascii_lowercase(),
        host_port.to_ascii_lowercase()
    ))
}

/// Normalizes an HTTP(S) URL for favicon lookup by lowercasing `scheme://authority` and
/// stripping any `#fragment` while preserving the path and query string.
pub fn normalize_favicon_url_key(url: &str) -> Option<String> {
    let trimmed = url.trim();
    let without_frag = trimmed.split('#').next()?.trim();
    let origin = url_origin_key(without_frag)?;
    let (_, rest) = without_frag.split_once("://")?;
    let suffix = match rest.find(['/', '?']) {
        Some(idx) => &rest[idx..],
        None => "/",
    };
    Some(format!("{origin}{suffix}"))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_urls_and_queries() {
        assert_eq!(normalize_url("example.com"), "https://example.com");
        assert_eq!(
            normalize_url("http://localhost:8080"),
            "http://localhost:8080"
        );
        assert_eq!(
            normalize_url("rust gpui browser"),
            "https://duckduckgo.com/?q=rust+gpui+browser"
        );
        assert_eq!(normalize_url("VETRA://NewTab/"), "vetra://newtab");
        assert_eq!(normalize_url("VETRA://Settings/"), "vetra://settings");
        assert_eq!(normalize_url("vetra://about"), "vetra://about");
        assert_eq!(normalize_url("VETRA://Credits/"), "vetra://credits");
        assert_eq!(normalize_url("VETRA://Licenses/"), "vetra://credits");
    }
}
