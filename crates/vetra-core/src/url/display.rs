use super::strip_view_source_prefix;
use serde::{Deserialize, Serialize};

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

fn decode_hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn decode_percent_byte(bytes: &[u8], index: usize) -> Option<u8> {
    if index + 2 >= bytes.len() || bytes[index] != b'%' {
        return None;
    }
    let hi = decode_hex_nibble(bytes[index + 1])?;
    let lo = decode_hex_nibble(bytes[index + 2])?;
    Some((hi << 4) | lo)
}

fn is_safe_display_unicode_char(ch: char) -> bool {
    if ch.is_control() || ch.is_whitespace() {
        return false;
    }
    !matches!(
        ch,
        '\u{00AD}'
            | '\u{034F}'
            | '\u{061C}'
            | '\u{115F}'..='\u{1160}'
            | '\u{17B4}'..='\u{17B5}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}'
            | '\u{3164}'
            | '\u{FEFF}'
            | '\u{FFA0}'
            | '\u{FFF9}'..='\u{FFFC}'
    )
}

fn decode_percent_utf8_char(bytes: &[u8], index: usize, first: u8) -> Option<(char, usize)> {
    let seq_len = match first {
        0xC2..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF4 => 4,
        _ => return None,
    };
    let mut buf = [0u8; 4];
    buf[0] = first;
    for (offset, slot) in buf[..seq_len].iter_mut().enumerate().skip(1) {
        *slot = decode_percent_byte(bytes, index + offset * 3)?;
    }
    let decoded = std::str::from_utf8(&buf[..seq_len]).ok()?;
    let ch = decoded.chars().next()?;
    if ch.len_utf8() != seq_len || !is_safe_display_unicode_char(ch) {
        return None;
    }
    Some((ch, seq_len * 3))
}

fn decode_percent_for_display(input: &str, decode_spaces: bool) -> String {
    if !input.contains('%') {
        return input.to_string();
    }
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'%' {
            if let Some(ch) = input[i..].chars().next() {
                out.push(ch);
                i += ch.len_utf8();
            } else {
                break;
            }
            continue;
        }
        let Some(first) = decode_percent_byte(bytes, i) else {
            out.push('%');
            i += 1;
            continue;
        };
        if first == b' ' && decode_spaces && i + 3 < bytes.len() {
            out.push(' ');
            i += 3;
            continue;
        }
        if first >= 0x80
            && let Some((ch, consumed)) = decode_percent_utf8_char(bytes, i, first)
        {
            out.push(ch);
            i += consumed;
            continue;
        }
        out.push_str(&input[i..i + 3]);
        i += 3;
    }
    out
}

/// Formats a URL for safe, readable display in the address bar:
/// - Forces suspicious mixed-script or confusable IDN hostnames (such as Cyrillic homographs
///   under `.com`) to Punycode (`xn--...`) while preserving legitimate single-script domains.
/// - Decodes readable non-ASCII UTF-8 percent-escapes in `http(s)://` and `file://` paths
///   (and `%20` spaces in `file://` paths) while keeping reserved/control/bidi escapes intact.
#[must_use]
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
    if scheme.eq_ignore_ascii_case("file") {
        let display_rest = decode_percent_for_display(rest, true);
        return format!("{scheme}://{display_rest}");
    }
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return trimmed.to_string();
    }
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let suffix = &rest[authority_end..];
    if authority.is_empty() {
        return trimmed.to_string();
    }
    let display_suffix = decode_percent_for_display(suffix, false);

    let (userinfo_prefix, host_port) = match authority.rsplit_once('@') {
        Some((user, hp)) => (&authority[..=user.len()], hp),
        None => ("", authority),
    };
    if host_port.starts_with('[') {
        return format!("{scheme}://{authority}{display_suffix}");
    }
    let (host, port_suffix) = match host_port.rsplit_once(':') {
        Some((h, p)) if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => {
            (h, &host_port[h.len()..])
        }
        _ => (host_port, ""),
    };

    if host.is_ascii() && !host.to_ascii_lowercase().contains("xn--") {
        return format!("{scheme}://{userinfo_prefix}{host}{port_suffix}{display_suffix}");
    }

    let ascii_host = match idna::domain_to_ascii_cow(host.as_bytes(), idna::AsciiDenyList::URL) {
        Ok(h) => h.into_owned(),
        Err(_) => return format!("{scheme}://{authority}{display_suffix}"),
    };
    let (unicode_host, unicode_res) = idna::domain_to_unicode(&ascii_host);
    let display_host = if unicode_res.is_ok() && is_safe_unicode_host(&unicode_host) {
        unicode_host
    } else {
        ascii_host
    };

    format!("{scheme}://{userinfo_prefix}{display_host}{port_suffix}{display_suffix}")
}

/// Visual emphasis tone for a display segment inside the address bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrlDisplayTone {
    /// Host / domain, local filename, or entire non-URL text.
    Primary,
    /// Dimmed URL component (or userinfo for security).
    Muted,
}

/// Display mode for an individual configurable URL part in the address bar.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UrlPartDisplayMode {
    Show,
    #[default]
    Dim,
    Hide,
}

impl UrlPartDisplayMode {
    pub const ALL: [Self; 3] = [Self::Show, Self::Dim, Self::Hide];

    #[must_use]
    pub const fn config_key(self) -> &'static str {
        match self {
            Self::Show => "show",
            Self::Dim => "dim",
            Self::Hide => "hide",
        }
    }

    #[must_use]
    pub fn parse_config_key(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "show" | "normal" | "visible" => Some(Self::Show),
            "dim" | "muted" => Some(Self::Dim),
            "hide" | "hidden" => Some(Self::Hide),
            _ => None,
        }
    }

    #[must_use]
    pub const fn tone(self) -> Option<UrlDisplayTone> {
        match self {
            Self::Show => Some(UrlDisplayTone::Primary),
            Self::Dim => Some(UrlDisplayTone::Muted),
            Self::Hide => None,
        }
    }
}

/// Configurable URL component in the address bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UrlPart {
    Scheme,
    Www,
    Port,
    Path,
    Query,
    Fragment,
}

impl UrlPart {
    pub const ALL: [Self; 6] = [
        Self::Scheme,
        Self::Www,
        Self::Port,
        Self::Path,
        Self::Query,
        Self::Fragment,
    ];

    #[must_use]
    pub const fn config_key(self) -> &'static str {
        match self {
            Self::Scheme => "scheme",
            Self::Www => "www",
            Self::Port => "port",
            Self::Path => "path",
            Self::Query => "query",
            Self::Fragment => "fragment",
        }
    }
}

/// Per-part display configuration for unfocused URLs in the address bar.
///
/// Userinfo (`user:pass@`) is always dimmed for security.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct UrlDisplaySettings {
    pub scheme: UrlPartDisplayMode,
    pub www: UrlPartDisplayMode,
    pub port: UrlPartDisplayMode,
    pub path: UrlPartDisplayMode,
    pub query: UrlPartDisplayMode,
    pub fragment: UrlPartDisplayMode,
}

impl Default for UrlDisplaySettings {
    fn default() -> Self {
        Self {
            scheme: UrlPartDisplayMode::Hide,
            www: UrlPartDisplayMode::Hide,
            port: UrlPartDisplayMode::Show,
            path: UrlPartDisplayMode::Dim,
            query: UrlPartDisplayMode::Dim,
            fragment: UrlPartDisplayMode::Dim,
        }
    }
}

impl UrlDisplaySettings {
    #[must_use]
    pub const fn mode(self, part: UrlPart) -> UrlPartDisplayMode {
        match part {
            UrlPart::Scheme => self.scheme,
            UrlPart::Www => self.www,
            UrlPart::Port => self.port,
            UrlPart::Path => self.path,
            UrlPart::Query => self.query,
            UrlPart::Fragment => self.fragment,
        }
    }

    pub const fn set_mode(&mut self, part: UrlPart, mode: UrlPartDisplayMode) {
        match part {
            UrlPart::Scheme => self.scheme = mode,
            UrlPart::Www => self.www = mode,
            UrlPart::Port => self.port = mode,
            UrlPart::Path => self.path = mode,
            UrlPart::Query => self.query = mode,
            UrlPart::Fragment => self.fragment = mode,
        }
    }
}

/// Byte-range slice of a displayed URL paired with its visual tone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UrlDisplaySegment {
    pub range: std::ops::Range<usize>,
    pub tone: UrlDisplayTone,
}

fn push_url_segment(
    segments: &mut Vec<UrlDisplaySegment>,
    start: usize,
    end: usize,
    tone: Option<UrlDisplayTone>,
) {
    let Some(tone) = tone else {
        return;
    };
    if start >= end {
        return;
    }
    if let Some(last) = segments.last_mut()
        && last.tone == tone
        && last.range.end == start
    {
        last.range.end = end;
        return;
    }
    segments.push(UrlDisplaySegment {
        range: start..end,
        tone,
    });
}

fn push_url_suffix_segments(
    segments: &mut Vec<UrlDisplaySegment>,
    text: &str,
    suffix_start: usize,
    settings: UrlDisplaySettings,
) {
    let suffix = &text[suffix_start..];
    if suffix.is_empty() {
        return;
    }
    let frag_rel = suffix.find('#');
    let before_frag = frag_rel.map_or(suffix, |idx| &suffix[..idx]);
    let query_rel = before_frag.find('?');

    let path_end = suffix_start + query_rel.unwrap_or(before_frag.len());
    push_url_segment(segments, suffix_start, path_end, settings.path.tone());
    if let Some(q_rel) = query_rel {
        let query_start = suffix_start + q_rel;
        let query_end = suffix_start + before_frag.len();
        push_url_segment(segments, query_start, query_end, settings.query.tone());
    }
    if let Some(f_rel) = frag_rel {
        push_url_segment(
            segments,
            suffix_start + f_rel,
            text.len(),
            settings.fragment.tone(),
        );
    }
}

fn scheme_display_tone(mode: UrlPartDisplayMode, can_hide: bool) -> Option<UrlDisplayTone> {
    match mode {
        UrlPartDisplayMode::Show => Some(UrlDisplayTone::Primary),
        UrlPartDisplayMode::Hide if can_hide => None,
        UrlPartDisplayMode::Dim | UrlPartDisplayMode::Hide => Some(UrlDisplayTone::Muted),
    }
}

fn authority_host_len(host_port: &str) -> usize {
    if let Some(bracket_end) = host_port.find(']')
        && host_port.starts_with('[')
    {
        bracket_end + 1
    } else if let Some((host, port)) = host_port.rsplit_once(':')
        && !host.is_empty()
        && !port.is_empty()
        && port.chars().all(|c| c.is_ascii_digit())
    {
        host.len()
    } else {
        host_port.len()
    }
}

fn split_file_url_highlight(
    text: &str,
    rest_offset: usize,
    after_scheme: &str,
    settings: UrlDisplaySettings,
) -> Option<Vec<UrlDisplaySegment>> {
    let after_slash = after_scheme.strip_prefix('/')?;
    let prefix_end = rest_offset + 1;
    if prefix_end >= text.len() {
        return None;
    }
    let mut segments = Vec::with_capacity(3);
    push_url_segment(
        &mut segments,
        0,
        prefix_end,
        scheme_display_tone(settings.scheme, true),
    );

    let trimmed_dir = after_slash.strip_suffix('/');
    if trimmed_dir.is_none()
        && let Some(slash_pos) = after_slash.rfind('/')
    {
        let name_start = prefix_end + slash_pos + 1;
        if name_start < text.len() {
            push_url_segment(&mut segments, prefix_end, name_start, settings.path.tone());
            push_url_segment(
                &mut segments,
                name_start,
                text.len(),
                Some(UrlDisplayTone::Primary),
            );
            return Some(segments);
        }
    }
    push_url_segment(
        &mut segments,
        prefix_end,
        text.len(),
        Some(UrlDisplayTone::Primary),
    );
    Some(segments)
}

/// Splits a displayed URL string into visible UTF-8 byte ranges tagged as
/// [`UrlDisplayTone::Primary`] or [`UrlDisplayTone::Muted`] according to `settings`.
///
/// Parts configured as [`UrlPartDisplayMode::Hide`] are omitted, except for non-common schemes
/// (`vetra://`, `view-source:`), which fall back to [`UrlDisplayTone::Muted`] so
/// internal pages and source views never look like plain search queries. Adjacent visible ranges
/// with the same tone and contiguous byte bounds are merged. Userinfo (`user:pass@`) is
/// always visible and muted for security. Non-URL text returns a single `Primary` segment;
/// empty input returns an empty vector.
#[must_use]
pub fn split_url_for_display_highlight(
    text: &str,
    settings: UrlDisplaySettings,
) -> Vec<UrlDisplaySegment> {
    if text.is_empty() {
        return Vec::new();
    }

    let primary_only = || {
        vec![UrlDisplaySegment {
            range: 0..text.len(),
            tone: UrlDisplayTone::Primary,
        }]
    };

    let (base_offset, rest_after_vs) = if text
        .get(.."view-source:".len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("view-source:"))
    {
        ("view-source:".len(), &text["view-source:".len()..])
    } else {
        (0, text)
    };

    let Some((scheme, after_scheme)) = rest_after_vs.split_once("://") else {
        return primary_only();
    };
    let rest_offset = base_offset + scheme.len() + "://".len();

    if scheme.eq_ignore_ascii_case("file") {
        return split_file_url_highlight(text, rest_offset, after_scheme, settings)
            .unwrap_or_else(primary_only);
    }

    if !scheme.eq_ignore_ascii_case("http")
        && !scheme.eq_ignore_ascii_case("https")
        && !scheme.eq_ignore_ascii_case("vetra")
    {
        return primary_only();
    }

    let authority_end = after_scheme
        .find(['/', '?', '#'])
        .unwrap_or(after_scheme.len());
    let authority = &after_scheme[..authority_end];
    if authority.is_empty() {
        return primary_only();
    }

    let (userinfo_len, host_port) = match authority.rsplit_once('@') {
        Some((user, hp)) => (user.len() + 1, hp),
        None => (0, authority),
    };
    if host_port.is_empty() {
        return primary_only();
    }

    let host_len = authority_host_len(host_port);
    if host_len == 0 {
        return primary_only();
    }

    let host_start = rest_offset + userinfo_len;
    let host_end = host_start + host_len;
    let suffix_start = rest_offset + authority_end;
    let host = &text[host_start..host_end];
    let www_len = if host.len() > 4
        && host
            .get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("www."))
    {
        4
    } else {
        0
    };

    let can_hide_scheme = base_offset == 0
        && (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"));
    let mut segments = Vec::with_capacity(6);
    push_url_segment(
        &mut segments,
        0,
        rest_offset,
        scheme_display_tone(settings.scheme, can_hide_scheme),
    );
    push_url_segment(
        &mut segments,
        rest_offset,
        host_start,
        Some(UrlDisplayTone::Muted),
    );
    push_url_segment(
        &mut segments,
        host_start,
        host_start + www_len,
        settings.www.tone(),
    );
    push_url_segment(
        &mut segments,
        host_start + www_len,
        host_end,
        Some(UrlDisplayTone::Primary),
    );
    push_url_segment(&mut segments, host_end, suffix_start, settings.port.tone());
    push_url_suffix_segments(&mut segments, text, suffix_start, settings);
    segments
}
