use super::{InternalPage, SearchEngine, strip_view_source_prefix};

fn is_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::Ipv4Addr>()
            .is_ok_and(|ip| ip.is_loopback() || ip.is_unspecified())
}

/// Returns the default scheme (`"http://"` or `"https://"`) when a trimmed,
/// whitespace-free address-bar token looks like a bare host, IP, or `host:port`
/// without an explicit scheme.
fn default_scheme_for_bare_host(trimmed: &str) -> Option<&'static str> {
    if trimmed.is_empty() || trimmed.contains(char::is_whitespace) {
        return None;
    }
    let authority_end = trimmed.find(['/', '?', '#']).unwrap_or(trimmed.len());
    let authority = &trimmed[..authority_end];
    if authority.is_empty() {
        return None;
    }
    if authority.starts_with('[') && authority.contains(']') {
        return Some("http://");
    }
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, hp)| hp);
    if let Some((host, port)) = host_port.split_once(':')
        && !host.is_empty()
        && !port.is_empty()
        && port.chars().all(|c| c.is_ascii_digit())
    {
        return if is_loopback_host(host) || !host.contains('.') {
            Some("http://")
        } else {
            Some("https://")
        };
    }
    if is_loopback_host(host_port) {
        return Some("http://");
    }
    if trimmed.contains('.') {
        return Some("https://");
    }
    None
}

pub(crate) fn normalize_navigation_target(trimmed: &str) -> Option<String> {
    if trimmed.is_empty() {
        return Some("about:blank".to_string());
    }
    if let Some(page) = InternalPage::parse(trimmed) {
        return Some(page.url().to_string());
    }
    if let Some(raw_inner) = strip_view_source_prefix(trimmed) {
        let inner = raw_inner.trim();
        if inner.is_empty() {
            return Some("view-source:".to_string());
        }
        let inner_lower = inner.to_ascii_lowercase();
        if inner.contains("://")
            || inner_lower.starts_with("about:")
            || inner_lower.starts_with("data:")
        {
            return Some(format!("view-source:{inner}"));
        }
        if let Some(scheme) = default_scheme_for_bare_host(inner) {
            return Some(format!("view-source:{scheme}{inner}"));
        }
        return Some(format!("view-source:{inner}"));
    }
    let lower = trimmed.to_ascii_lowercase();
    if trimmed.contains("://") || lower.starts_with("about:") || lower.starts_with("data:") {
        return Some(trimmed.to_string());
    }
    if let Some(scheme) = default_scheme_for_bare_host(trimmed) {
        return Some(format!("{scheme}{trimmed}"));
    }
    None
}

#[must_use]
pub fn normalize_url(input: &str) -> String {
    normalize_url_with_search_engine(input, SearchEngine::default())
}

#[must_use]
pub fn normalize_url_with_search_engine(input: &str, search_engine: SearchEngine) -> String {
    let trimmed = input.trim();
    normalize_navigation_target(trimmed).unwrap_or_else(|| search_engine.search_url(trimmed))
}

/// Extracts a normalized `scheme://authority` key for `http://` and `https://` URLs so
/// same-site SPA / fragment navigations preserve the tab's favicon while cross-origin
/// or internal (`vetra://`, `about:`, `data:`) navigations clear stale favicons.
#[must_use]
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
#[must_use]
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
#[must_use]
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

#[must_use]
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

fn push_percent_encoded_path_segment(out: &mut String, segment: &str) {
    for &byte in segment.as_bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'~'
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
            | b'@' => out.push(byte as char),
            other => {
                use std::fmt::Write;
                let _ = write!(out, "%{other:02X}");
            }
        }
    }
}

/// Converts an absolute local filesystem path (Windows drive, extended-length `\\?\`,
/// UNC `\\server\share\...`, or POSIX `/...`) into a properly percent-encoded `file://` URL.
/// Returns `None` for empty or relative paths.
#[must_use]
pub fn file_path_to_url(path: &std::path::Path) -> Option<String> {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Handle Windows extended-length UNC (`\\?\UNC\server\share\...`) and regular UNC (`\\server\share\...`).
    if let Some(unc_rest) = trimmed
        .strip_prefix(r"\\?\UNC\")
        .or_else(|| trimmed.strip_prefix(r"\\?\unc\"))
        .or_else(|| trimmed.strip_prefix("//?/UNC/"))
        .or_else(|| trimmed.strip_prefix("//?/unc/"))
        .or_else(|| trimmed.strip_prefix(r"\\").filter(|r| !r.starts_with('?')))
        .or_else(|| trimmed.strip_prefix("//").filter(|r| !r.starts_with('/')))
    {
        let mut parts = unc_rest.split(['\\', '/']).filter(|s| !s.is_empty());
        let host = parts.next()?;
        let mut out = String::with_capacity(trimmed.len() + 16);
        out.push_str("file://");
        out.push_str(host);
        let mut has_segment = false;
        for seg in parts {
            out.push('/');
            push_percent_encoded_path_segment(&mut out, seg);
            has_segment = true;
        }
        if !has_segment {
            out.push('/');
        }
        return Some(out);
    }

    // Strip Windows extended-length drive prefix (`\\?\C:\...`).
    let normalized = trimmed
        .strip_prefix(r"\\?\")
        .or_else(|| trimmed.strip_prefix("//?/"))
        .unwrap_or(trimmed);

    let bytes = normalized.as_bytes();
    if bytes.len() >= 2
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes.len() == 2 || bytes[2] == b'\\' || bytes[2] == b'/')
    {
        let drive = bytes[0] as char;
        let rest = &normalized[2..];
        let mut out = String::with_capacity(normalized.len() + 16);
        out.push_str("file:///");
        out.push(drive);
        out.push(':');
        let mut has_segment = false;
        for seg in rest.split(['\\', '/']).filter(|s| !s.is_empty()) {
            out.push('/');
            push_percent_encoded_path_segment(&mut out, seg);
            has_segment = true;
        }
        if !has_segment {
            out.push('/');
        }
        return Some(out);
    }

    if let Some(posix_rest) = normalized.strip_prefix('/') {
        let mut out = String::with_capacity(normalized.len() + 16);
        out.push_str("file:///");
        let mut first = true;
        for seg in posix_rest.split('/').filter(|s| !s.is_empty()) {
            if !first {
                out.push('/');
            }
            first = false;
            push_percent_encoded_path_segment(&mut out, seg);
        }
        return Some(out);
    }

    None
}
