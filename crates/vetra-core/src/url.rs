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

pub fn strip_view_source_prefix(url: &str) -> Option<&str> {
    let trimmed = url.trim();
    const PREFIX: &str = "view-source:";
    (trimmed.len() >= PREFIX.len() && trimmed[..PREFIX.len()].eq_ignore_ascii_case(PREFIX))
        .then(|| &trimmed[PREFIX.len()..])
}

pub fn normalize_url(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return "about:blank".to_string();
    }
    if let Some(page) = InternalPage::parse(trimmed) {
        return page.url().to_string();
    }
    if let Some(raw_inner) = strip_view_source_prefix(trimmed) {
        let inner = raw_inner.trim();
        if inner.is_empty() {
            return "view-source:".to_string();
        }
        let inner_lower = inner.to_ascii_lowercase();
        if inner.contains("://")
            || inner_lower.starts_with("about:")
            || inner_lower.starts_with("data:")
        {
            return format!("view-source:{inner}");
        }
        if !inner.contains(' ') && inner.contains('.') {
            return format!("view-source:https://{inner}");
        }
        return format!("view-source:{inner}");
    }
    let lower = trimmed.to_ascii_lowercase();
    if trimmed.contains("://") || lower.starts_with("about:") || lower.starts_with("data:") {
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

/// Sanitizes text pasted into the address bar by stripping leading `javascript:`
/// schemes (including whitespace/control-character obfuscation and repeated prefixes)
/// to mitigate Self-XSS attacks, matching Chrome/Firefox/Edge behavior.
pub fn sanitize_address_bar_paste(raw: &str) -> String {
    let mut s = raw.trim_start_matches(|c: char| c.is_whitespace() || c.is_control());
    loop {
        let mut stripped_len = 0usize;
        let mut matched = String::new();
        for (idx, ch) in s.char_indices() {
            if ch.is_control() || ch == '\t' || ch == '\r' || ch == '\n' {
                stripped_len = idx + ch.len_utf8();
                continue;
            }
            matched.push(ch.to_ascii_lowercase());
            stripped_len = idx + ch.len_utf8();
            if matched.len() >= "javascript:".len() {
                break;
            }
        }
        if matched == "javascript:" {
            s = s[stripped_len..].trim_start_matches(|c: char| c.is_whitespace() || c.is_control());
        } else {
            break;
        }
    }
    s.to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LabelScript {
    Latin,
    Cyrillic,
    Greek,
    OtherNonAscii,
}

fn classify_idn_char(ch: char) -> Option<LabelScript> {
    if ch.is_ascii_digit() || ch == '-' {
        return None;
    }
    if ch.is_ascii_alphabetic() {
        return Some(LabelScript::Latin);
    }
    let cp = ch as u32;
    if (0x0400..=0x04FF).contains(&cp) {
        // Reject Cyrillic palochka (`Ӏ`/`ӏ`, U+04C0/U+04CF) and similar confusables.
        if cp == 0x04C0 || cp == 0x04CF {
            return Some(LabelScript::OtherNonAscii);
        }
        return Some(LabelScript::Cyrillic);
    }
    if (0x0370..=0x03FF).contains(&cp) {
        return Some(LabelScript::Greek);
    }
    Some(LabelScript::OtherNonAscii)
}

fn is_safe_unicode_host(unicode_host: &str) -> bool {
    let labels: Vec<&str> = unicode_host.split('.').filter(|l| !l.is_empty()).collect();
    let Some(&tld) = labels.last() else {
        return true;
    };
    let tld_is_cyrillic = !tld.is_ascii()
        && tld
            .chars()
            .filter_map(classify_idn_char)
            .all(|s| s == LabelScript::Cyrillic);

    for &label in &labels {
        if label.is_ascii() {
            continue;
        }
        let mut seen: Option<LabelScript> = None;
        for ch in label.chars() {
            let Some(script) = classify_idn_char(ch) else {
                continue;
            };
            if script == LabelScript::OtherNonAscii {
                return false;
            }
            match seen {
                None => seen = Some(script),
                Some(prev) if prev != script => {
                    // Mixed scripts within a single label (e.g. Cyrillic `а` + Latin `pple`).
                    return false;
                }
                _ => {}
            }
        }
        match seen {
            // Whole-script Cyrillic labels are only safe under a Cyrillic TLD (e.g. `.рф`).
            Some(LabelScript::Cyrillic) if !tld_is_cyrillic => return false,
            // Whole-script Greek labels under non-Greek TLDs are classic homograph vectors.
            Some(LabelScript::Greek) => return false,
            _ => {}
        }
    }
    true
}

/// Formats an HTTP(S) URL for safe display in the address bar, forcing suspicious
/// mixed-script or confusable IDN hostnames (such as Cyrillic homographs under `.com`)
/// to Punycode (`xn--...`) while preserving legitimate single-script domains (e.g. `.рф`).
pub fn format_url_for_display(url: &str) -> String {
    let trimmed = url.trim();
    if let Some(inner) = strip_view_source_prefix(trimmed) {
        let inner_trimmed = inner.trim();
        if inner_trimmed.is_empty() {
            return "view-source:".to_string();
        }
        return format!("view-source:{}", format_url_for_display(inner_trimmed));
    }
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return trimmed.to_string();
    };
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return trimmed.to_string();
    }
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let suffix = &rest[authority_end..];
    if authority.is_empty() {
        return trimmed.to_string();
    }

    let (userinfo_prefix, host_port) = match authority.rsplit_once('@') {
        Some((user, hp)) => (&authority[..user.len() + 1], hp),
        None => ("", authority),
    };
    if host_port.starts_with('[') {
        return trimmed.to_string();
    }
    let (host, port_suffix) = match host_port.rsplit_once(':') {
        Some((h, p)) if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => {
            (h, &host_port[h.len()..])
        }
        _ => (host_port, ""),
    };

    if host.is_ascii() && !host.to_ascii_lowercase().contains("xn--") {
        return trimmed.to_string();
    }

    let ascii_host = match idna::domain_to_ascii_cow(host.as_bytes(), idna::AsciiDenyList::URL) {
        Ok(h) => h.into_owned(),
        Err(_) => return trimmed.to_string(),
    };
    let (unicode_host, unicode_res) = idna::domain_to_unicode(&ascii_host);
    let display_host = if unicode_res.is_ok() && is_safe_unicode_host(&unicode_host) {
        unicode_host
    } else {
        ascii_host
    };

    format!("{scheme}://{userinfo_prefix}{display_host}{port_suffix}{suffix}")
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
    !lower.starts_with("vetra://")
        && !lower.starts_with("javascript:")
        && !lower.starts_with("view-source:")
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
        assert_eq!(
            normalize_url("view-source:https://example.com/page"),
            "view-source:https://example.com/page"
        );
        assert_eq!(
            normalize_url("view-source:example.com/page"),
            "view-source:https://example.com/page"
        );
        assert_eq!(normalize_url("VETRA://NewTab/"), "vetra://newtab");
        assert_eq!(normalize_url("VETRA://Settings/"), "vetra://settings");
        assert_eq!(normalize_url("vetra://about"), "vetra://about");
        assert_eq!(normalize_url("VETRA://Credits/"), "vetra://credits");
        assert_eq!(normalize_url("VETRA://Licenses/"), "vetra://credits");
    }

    #[test]
    fn forces_homograph_idn_domains_to_punycode_and_allows_legitimate_cyrillic_tld() {
        // Mixed-script spoof: Cyrillic 'а' (U+0430) + Latin "pple.com"
        assert_eq!(
            format_url_for_display("https://\u{0430}pple.com/login"),
            "https://xn--pple-43d.com/login"
        );
        assert_eq!(
            format_url_for_display("view-source:https://\u{0430}pple.com/login"),
            "view-source:https://xn--pple-43d.com/login"
        );
        assert_eq!(
            format_url_for_display("view-source:https://example.com/docs"),
            "view-source:https://example.com/docs"
        );
        // Already-punycoded mixed-script spoof stays punycode
        assert_eq!(
            format_url_for_display("https://xn--pple-43d.com/login"),
            "https://xn--pple-43d.com/login"
        );
        // Whole-script Cyrillic spoof under Latin .com (Cyrillic "а" "р" "е")
        assert_eq!(
            format_url_for_display("https://\u{0430}\u{0440}\u{0435}.com/"),
            "https://xn--80ak6a.com/"
        );
        // Legitimate Cyrillic domain under Cyrillic .рф TLD displays as Unicode
        assert_eq!(
            format_url_for_display("https://xn--d1abbgf6aiiy.xn--p1ai/"),
            "https://\u{043f}\u{0440}\u{0435}\u{0437}\u{0438}\u{0434}\u{0435}\u{043d}\u{0442}.\u{0440}\u{0444}/"
        );
        // Plain ASCII URLs stay untouched
        assert_eq!(
            format_url_for_display("https://example.com:8443/path?a=1#frag"),
            "https://example.com:8443/path?a=1#frag"
        );
    }

    #[test]
    fn strips_javascript_scheme_on_address_bar_paste() {
        assert_eq!(
            sanitize_address_bar_paste("javascript:alert(1)"),
            "alert(1)"
        );
        assert_eq!(
            sanitize_address_bar_paste("  JaVa\tScRiPt:javascript:alert(1)"),
            "alert(1)"
        );
        assert_eq!(
            sanitize_address_bar_paste("https://example.com/?q=javascript:1"),
            "https://example.com/?q=javascript:1"
        );
    }
}
