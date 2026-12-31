use crate::bookmarks::BookmarkId;
use crate::i18n::Language;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SettingsSection {
    #[default]
    General,
    Search,
    AddressBar,
    TabsAndPanels,
    Sites,
    Shortcuts,
}

impl SettingsSection {
    pub const ALL: &'static [Self] = &[
        Self::General,
        Self::Search,
        Self::AddressBar,
        Self::TabsAndPanels,
        Self::Sites,
        Self::Shortcuts,
    ];

    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::General => 0,
            Self::Search => 1,
            Self::AddressBar => 2,
            Self::TabsAndPanels => 3,
            Self::Sites => 4,
            Self::Shortcuts => 5,
        }
    }

    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Search => "search",
            Self::AddressBar => "address-bar",
            Self::TabsAndPanels => "tabs",
            Self::Sites => "sites",
            Self::Shortcuts => "shortcuts",
        }
    }

    #[must_use]
    pub const fn id_suffix(self) -> &'static str {
        self.slug()
    }

    #[must_use]
    pub fn parse_slug(raw: &str) -> Option<Self> {
        let s = raw.trim().trim_matches('/');
        if s.eq_ignore_ascii_case("general") {
            Some(Self::General)
        } else if s.eq_ignore_ascii_case("search") {
            Some(Self::Search)
        } else if s.eq_ignore_ascii_case("address-bar") {
            Some(Self::AddressBar)
        } else if s.eq_ignore_ascii_case("tabs") {
            Some(Self::TabsAndPanels)
        } else if s.eq_ignore_ascii_case("sites") {
            Some(Self::Sites)
        } else if s.eq_ignore_ascii_case("shortcuts") {
            Some(Self::Shortcuts)
        } else {
            None
        }
    }

    #[must_use]
    pub const fn url(self) -> &'static str {
        match self {
            Self::General => "vetra://settings/general",
            Self::Search => "vetra://settings/search",
            Self::AddressBar => "vetra://settings/address-bar",
            Self::TabsAndPanels => "vetra://settings/tabs",
            Self::Sites => "vetra://settings/sites",
            Self::Shortcuts => "vetra://settings/shortcuts",
        }
    }

    #[must_use]
    pub const fn title(self, language: Language) -> &'static str {
        let s = language.strings();
        match self {
            Self::General => s.settings_section_general,
            Self::Search => s.settings_section_search,
            Self::AddressBar => s.settings_section_address_bar,
            Self::TabsAndPanels => s.settings_section_tabs,
            Self::Sites => s.settings_section_sites,
            Self::Shortcuts => s.settings_section_shortcuts,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InternalPage {
    NewTab,
    Bookmarks(BookmarkId),
    History,
    Downloads,
    Settings(SettingsSection),
    About,
    Credits,
}

impl InternalPage {
    pub const BOOKMARKS_ROOT: Self = Self::Bookmarks(BookmarkId::ROOT);
    pub const SETTINGS_DEFAULT: Self = Self::Settings(SettingsSection::General);

    #[must_use]
    pub const fn is_bookmarks(self) -> bool {
        matches!(self, Self::Bookmarks(_))
    }

    #[must_use]
    pub const fn bookmarks_folder(self) -> Option<BookmarkId> {
        match self {
            Self::Bookmarks(id) => Some(id),
            _ => None,
        }
    }

    #[must_use]
    pub const fn is_settings(self) -> bool {
        matches!(self, Self::Settings(_))
    }

    #[must_use]
    pub const fn settings_section(self) -> Option<SettingsSection> {
        match self {
            Self::Settings(section) => Some(section),
            _ => None,
        }
    }

    #[must_use]
    pub fn parse(url: &str) -> Option<Self> {
        let trimmed = url.trim().trim_end_matches('/');
        if trimmed.eq_ignore_ascii_case("vetra://newtab") {
            Some(Self::NewTab)
        } else if trimmed.eq_ignore_ascii_case("vetra://bookmarks") {
            Some(Self::BOOKMARKS_ROOT)
        } else if trimmed
            .get(.."vetra://bookmarks/".len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("vetra://bookmarks/"))
        {
            let rest = trimmed["vetra://bookmarks/".len()..]
                .trim()
                .trim_matches('/');
            let folder_id = rest
                .parse::<u64>()
                .ok()
                .map_or(BookmarkId::ROOT, BookmarkId);
            Some(Self::Bookmarks(folder_id))
        } else if trimmed.eq_ignore_ascii_case("vetra://history") {
            Some(Self::History)
        } else if trimmed.eq_ignore_ascii_case("vetra://downloads") {
            Some(Self::Downloads)
        } else if trimmed.eq_ignore_ascii_case("vetra://settings") {
            Some(Self::Settings(SettingsSection::General))
        } else if trimmed
            .get(.."vetra://settings/".len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("vetra://settings/"))
        {
            let rest = &trimmed["vetra://settings/".len()..];
            let section = SettingsSection::parse_slug(rest).unwrap_or_default();
            Some(Self::Settings(section))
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

    #[must_use]
    pub fn url(self) -> Cow<'static, str> {
        match self {
            Self::NewTab => Cow::Borrowed("vetra://newtab"),
            Self::Bookmarks(folder_id) if folder_id.is_root() => Cow::Borrowed("vetra://bookmarks"),
            Self::Bookmarks(folder_id) => Cow::Owned(format!("vetra://bookmarks/{}", folder_id.0)),
            Self::History => Cow::Borrowed("vetra://history"),
            Self::Downloads => Cow::Borrowed("vetra://downloads"),
            Self::Settings(section) => Cow::Borrowed(section.url()),
            Self::About => Cow::Borrowed("vetra://about"),
            Self::Credits => Cow::Borrowed("vetra://credits"),
        }
    }

    #[must_use]
    pub fn title(self) -> String {
        self.title_in(Language::English)
    }

    #[must_use]
    pub fn title_in(self, language: Language) -> String {
        let s = language.strings();
        match self {
            Self::NewTab => s.new_tab.to_string(),
            Self::Bookmarks(_) => s.bookmarks_title.to_string(),
            Self::History => s.history_title.to_string(),
            Self::Downloads => s.downloads_title.to_string(),
            Self::Settings(section) => {
                format!("{} \u{2014} {}", s.settings_title, section.title(language))
            }
            Self::About => s.menu_about.to_string(),
            Self::Credits => s.credits_tab_title.to_string(),
        }
    }
}

#[must_use]
pub fn strip_view_source_prefix(url: &str) -> Option<&str> {
    const PREFIX: &str = "view-source:";
    let trimmed = url.trim();
    trimmed
        .get(..PREFIX.len())
        .filter(|prefix| prefix.eq_ignore_ascii_case(PREFIX))
        .map(|_| &trimmed[PREFIX.len()..])
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SearchEngine {
    #[default]
    Google,
    DuckDuckGo,
    Bing,
    Yandex,
    Brave,
    Startpage,
    Ecosia,
}

impl SearchEngine {
    pub const ALL: [Self; 7] = [
        Self::Google,
        Self::DuckDuckGo,
        Self::Bing,
        Self::Yandex,
        Self::Brave,
        Self::Startpage,
        Self::Ecosia,
    ];

    #[must_use]
    pub const fn config_key(self) -> &'static str {
        match self {
            Self::Google => "google",
            Self::DuckDuckGo => "duckduckgo",
            Self::Bing => "bing",
            Self::Yandex => "yandex",
            Self::Brave => "brave",
            Self::Startpage => "startpage",
            Self::Ecosia => "ecosia",
        }
    }

    #[must_use]
    pub fn parse_config_key(raw: &str) -> Option<Self> {
        let normalized = raw.trim().trim_matches(['"', '\'']).to_lowercase();
        match normalized.as_str() {
            "google" => Some(Self::Google),
            "duckduckgo" | "ddg" | "duck-duck-go" | "duck_duck_go" => Some(Self::DuckDuckGo),
            "bing" => Some(Self::Bing),
            "yandex" | "ya" | "яндекс" => Some(Self::Yandex),
            "brave" | "brave_search" | "brave-search" | "bravesearch" => Some(Self::Brave),
            "startpage" | "start-page" | "start_page" => Some(Self::Startpage),
            "ecosia" => Some(Self::Ecosia),
            _ => None,
        }
    }

    #[must_use]
    pub const fn display_name(self, language: Language) -> &'static str {
        match self {
            Self::Google => "Google",
            Self::DuckDuckGo => "DuckDuckGo",
            Self::Bing => "Bing",
            Self::Yandex => match language {
                Language::English => "Yandex",
                Language::Russian => "Яндекс",
            },
            Self::Brave => "Brave Search",
            Self::Startpage => "Startpage",
            Self::Ecosia => "Ecosia",
        }
    }

    #[must_use]
    pub const fn locative_name_ru(self) -> &'static str {
        match self {
            Self::Yandex => "Яндексе",
            _ => self.display_name(Language::Russian),
        }
    }

    #[must_use]
    pub const fn host_label(self) -> &'static str {
        match self {
            Self::Google => "google.com",
            Self::DuckDuckGo => "duckduckgo.com",
            Self::Bing => "bing.com",
            Self::Yandex => "ya.ru",
            Self::Brave => "search.brave.com",
            Self::Startpage => "startpage.com",
            Self::Ecosia => "ecosia.org",
        }
    }

    #[must_use]
    pub const fn origin_url(self) -> &'static str {
        match self {
            Self::Google => "https://www.google.com/",
            Self::DuckDuckGo => "https://duckduckgo.com/",
            Self::Bing => "https://www.bing.com/",
            Self::Yandex => "https://ya.ru/",
            Self::Brave => "https://search.brave.com/",
            Self::Startpage => "https://www.startpage.com/",
            Self::Ecosia => "https://www.ecosia.org/",
        }
    }

    #[must_use]
    pub const fn favicon_candidate_urls(self) -> &'static [&'static str] {
        match self {
            Self::Google => &[
                "https://www.gstatic.com/images/branding/searchlogo/ico/favicon.ico",
                "https://www.google.com/favicon.ico",
            ],
            Self::DuckDuckGo => &["https://duckduckgo.com/favicon.ico"],
            Self::Bing => &[
                "https://www.bing.com/sa/simg/favicon-trans-bg-blue-mg-png.png",
                "https://www.bing.com/favicon.ico",
            ],
            Self::Yandex => &["https://ya.ru/favicon.ico"],
            Self::Brave => &["https://brave.com/static-assets/images/brave-favicon.png"],
            Self::Startpage => &["https://www.startpage.com/favicon.ico"],
            Self::Ecosia => &["https://www.ecosia.org/favicon.ico"],
        }
    }

    #[must_use]
    pub const fn default_keyword(self) -> &'static str {
        match self {
            Self::Google => "g",
            Self::DuckDuckGo => "d",
            Self::Bing => "b",
            Self::Yandex => "ya",
            Self::Brave => "br",
            Self::Startpage => "s",
            Self::Ecosia => "e",
        }
    }

    #[must_use]
    pub const fn default_url_template(self) -> &'static str {
        match self {
            Self::Google => "https://www.google.com/search?q=%s",
            Self::DuckDuckGo => "https://duckduckgo.com/?q=%s",
            Self::Bing => "https://www.bing.com/search?q=%s",
            Self::Yandex => "https://ya.ru/search/?text=%s",
            Self::Brave => "https://search.brave.com/search?q=%s",
            Self::Startpage => "https://www.startpage.com/sp/search?query=%s",
            Self::Ecosia => "https://www.ecosia.org/search?q=%s",
        }
    }

    #[must_use]
    pub const fn default_suggest_url_template(self) -> &'static str {
        match self {
            Self::Google => "https://suggestqueries.google.com/complete/search?client=firefox&q=%s",
            Self::DuckDuckGo => "https://duckduckgo.com/ac/?q=%s&type=list",
            Self::Bing => "https://api.bing.com/osjson.aspx?query=%s",
            Self::Yandex => "https://suggest.yandex.ru/suggest-ff.cgi?part=%s",
            Self::Brave => "https://search.brave.com/api/suggest?q=%s",
            Self::Startpage => "https://www.startpage.com/osuggestions?q=%s",
            Self::Ecosia => "https://ac.ecosia.org/autocomplete?q=%s&type=list",
        }
    }

    #[must_use]
    pub fn search_url(self, raw_query: &str) -> String {
        let encoded = encode_search_query(raw_query);
        match self {
            Self::Google => format!("https://www.google.com/search?q={encoded}"),
            Self::DuckDuckGo => format!("https://duckduckgo.com/?q={encoded}"),
            Self::Bing => format!("https://www.bing.com/search?q={encoded}"),
            Self::Yandex => format!("https://ya.ru/search/?text={encoded}"),
            Self::Brave => format!("https://search.brave.com/search?q={encoded}"),
            Self::Startpage => format!("https://www.startpage.com/sp/search?query={encoded}"),
            Self::Ecosia => format!("https://www.ecosia.org/search?q={encoded}"),
        }
    }

    #[must_use]
    pub fn selection_search_url(self, selection_text: &str) -> Option<String> {
        let capped: String = selection_text.trim().chars().take(1024).collect();
        (!capped.is_empty()).then(|| self.search_url(&capped))
    }
}

#[must_use]
pub fn encode_search_query(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(trimmed.len() + 16);
    for &byte in trimmed.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b' ' => out.push('+'),
            other => {
                use std::fmt::Write;
                let _ = write!(out, "%{other:02X}");
            }
        }
    }
    out
}

fn is_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::Ipv4Addr>()
            .is_ok_and(|ip| ip.is_loopback() || ip.is_unspecified())
}

/// Returns the default scheme (`"http://"` or `"https://"`) when a trimmed,
/// whitespace-free address-bar token looks like a bare host, IP, or `host:port`
/// without an explicit scheme.
pub(crate) fn default_scheme_for_bare_host(trimmed: &str) -> Option<&'static str> {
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
        assert_eq!(normalize_url("localhost"), "http://localhost");
        assert_eq!(normalize_url("localhost:9876"), "http://localhost:9876");
        assert_eq!(
            normalize_url("LOCALHOST:3000/api?x=1"),
            "http://LOCALHOST:3000/api?x=1"
        );
        assert_eq!(normalize_url("localhost/status"), "http://localhost/status");
        assert_eq!(normalize_url("127.0.0.1:9876"), "http://127.0.0.1:9876");
        assert_eq!(normalize_url("[::1]:9876"), "http://[::1]:9876");
        assert_eq!(normalize_url("devbox:3000"), "http://devbox:3000");
        assert_eq!(
            normalize_url("view-source:localhost:9876"),
            "view-source:http://localhost:9876"
        );
        assert_eq!(
            normalize_url("foo:bar"),
            "https://www.google.com/search?q=foo%3Abar"
        );
        assert_eq!(
            normalize_url("rust gpui browser"),
            "https://www.google.com/search?q=rust+gpui+browser"
        );
        assert_eq!(
            normalize_url_with_search_engine("rust gpui browser", SearchEngine::DuckDuckGo),
            "https://duckduckgo.com/?q=rust+gpui+browser"
        );
        assert_eq!(
            normalize_url_with_search_engine("c++ & c# 100%", SearchEngine::Google),
            "https://www.google.com/search?q=c%2B%2B+%26+c%23+100%25"
        );
        assert_eq!(
            normalize_url_with_search_engine("привет мир", SearchEngine::Yandex),
            "https://ya.ru/search/?text=%D0%BF%D1%80%D0%B8%D0%B2%D0%B5%D1%82+%D0%BC%D0%B8%D1%80"
        );
        assert_eq!(
            normalize_url_with_search_engine("rust", SearchEngine::Bing),
            "https://www.bing.com/search?q=rust"
        );
        assert_eq!(
            normalize_url_with_search_engine("rust", SearchEngine::Brave),
            "https://search.brave.com/search?q=rust"
        );
        assert_eq!(
            normalize_url_with_search_engine("rust", SearchEngine::Startpage),
            "https://www.startpage.com/sp/search?query=rust"
        );
        assert_eq!(
            normalize_url_with_search_engine("rust", SearchEngine::Ecosia),
            "https://www.ecosia.org/search?q=rust"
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
        assert_eq!(
            normalize_url("VETRA://Settings/"),
            "vetra://settings/general"
        );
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
    fn decodes_readable_percent_escapes_for_file_and_http_display_urls() {
        assert_eq!(
            format_url_for_display(
                "file:///D:/Downloads/js%20download%20demo%20-%20Google%20mekl%C4%93%C5%A1ana.mhtml"
            ),
            "file:///D:/Downloads/js download demo - Google mekl\u{0113}\u{0161}ana.mhtml"
        );
        assert_eq!(
            format_url_for_display("file:///C:/Users/alexw/Desktop/photo%20100%25%20%232.png"),
            "file:///C:/Users/alexw/Desktop/photo 100%25 %232.png"
        );
        assert_eq!(
            format_url_for_display(
                "file:///D:/Projects/%D1%81%D1%82%D1%80%D0%B0%D0%BD%D0%B8%D1%86%D0%B0%3F.mhtml"
            ),
            "file:///D:/Projects/\u{0441}\u{0442}\u{0440}\u{0430}\u{043d}\u{0438}\u{0446}\u{0430}%3F.mhtml"
        );
        // Trailing %20 stays encoded so trimming on address-bar submit does not drop it.
        assert_eq!(
            format_url_for_display("file:///D:/Downloads/trailing%20"),
            "file:///D:/Downloads/trailing%20"
        );
        assert_eq!(
            format_url_for_display(
                "view-source:file:///D:/Downloads/my%20file%20%D1%82%D0%B5%D1%81%D1%82.html"
            ),
            "view-source:file:///D:/Downloads/my file \u{0442}\u{0435}\u{0441}\u{0442}.html"
        );
        // HTTP(S) decodes non-ASCII UTF-8 paths while keeping %20 encoded.
        assert_eq!(
            format_url_for_display(
                "https://ru.wikipedia.org/wiki/%D0%9F%D1%80%D0%B8%D0%B2%D0%B5%D1%82_%D0%BC%D0%B8%D1%80"
            ),
            "https://ru.wikipedia.org/wiki/\u{041f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442}_\u{043c}\u{0438}\u{0440}"
        );
        assert_eq!(
            format_url_for_display("https://example.com/a%20b/%D1%82%D0%B5%D1%81%D1%82"),
            "https://example.com/a%20b/\u{0442}\u{0435}\u{0441}\u{0442}"
        );
        // Bidi override (U+202E) and invalid UTF-8 bytes stay percent-encoded.
        assert_eq!(
            format_url_for_display("file:///D:/Downloads/test%E2%80%AEfdp.exe"),
            "file:///D:/Downloads/test%E2%80%AEfdp.exe"
        );
        assert_eq!(
            format_url_for_display("https://example.com/bad%FFpath"),
            "https://example.com/bad%FFpath"
        );
    }

    #[test]
    fn converts_local_paths_to_percent_encoded_file_urls() {
        use std::path::Path;

        assert_eq!(
            file_path_to_url(Path::new(r"C:\Users\alexw\Desktop\photo 100% #2.png")).as_deref(),
            Some("file:///C:/Users/alexw/Desktop/photo%20100%25%20%232.png")
        );
        assert_eq!(
            file_path_to_url(Path::new(r"\\?\D:\Projects\страница?.mhtml")).as_deref(),
            Some("file:///D:/Projects/%D1%81%D1%82%D1%80%D0%B0%D0%BD%D0%B8%D1%86%D0%B0%3F.mhtml")
        );
        assert_eq!(
            file_path_to_url(Path::new(r"\\fileserver\share\app.js")).as_deref(),
            Some("file://fileserver/share/app.js")
        );
        assert_eq!(
            file_path_to_url(Path::new(r"\\?\UNC\fileserver\share\my doc.html")).as_deref(),
            Some("file://fileserver/share/my%20doc.html")
        );
        assert_eq!(
            file_path_to_url(Path::new("/home/user/test file.js")).as_deref(),
            Some("file:///home/user/test%20file.js")
        );
        assert_eq!(file_path_to_url(Path::new("relative/file.txt")), None);
        assert_eq!(file_path_to_url(Path::new("")), None);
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

    #[test]
    fn parses_search_engine_keys_and_formats_selection_urls() {
        assert_eq!(SearchEngine::default(), SearchEngine::Google);
        for engine in SearchEngine::ALL {
            assert_eq!(
                SearchEngine::parse_config_key(engine.config_key()),
                Some(engine)
            );
        }
        assert_eq!(
            SearchEngine::parse_config_key("DDG"),
            Some(SearchEngine::DuckDuckGo)
        );
        assert_eq!(
            SearchEngine::parse_config_key("Яндекс"),
            Some(SearchEngine::Yandex)
        );
        assert_eq!(
            SearchEngine::parse_config_key("brave-search"),
            Some(SearchEngine::Brave)
        );
        assert_eq!(SearchEngine::parse_config_key("unknown"), None);

        assert_eq!(
            SearchEngine::Yandex.display_name(Language::English),
            "Yandex"
        );
        assert_eq!(
            SearchEngine::Yandex.display_name(Language::Russian),
            "Яндекс"
        );
        assert_eq!(SearchEngine::Google.selection_search_url("   "), None);
        let long_sel = "a".repeat(1200);
        let capped = SearchEngine::Google
            .selection_search_url(&long_sel)
            .expect("selection url");
        assert_eq!(
            capped,
            format!("https://www.google.com/search?q={}", "a".repeat(1024))
        );

        for engine in SearchEngine::ALL {
            assert_ne!(engine.host_label(), "");
            assert!(engine.origin_url().starts_with("https://"));
            assert!(url_origin_key(engine.origin_url()).is_some());
            let candidates = engine.favicon_candidate_urls();
            assert_ne!(candidates, &[] as &[&str]);
            for &url in candidates {
                assert!(url.starts_with("https://"));
            }
        }
        assert_eq!(SearchEngine::Google.host_label(), "google.com");
        assert_eq!(SearchEngine::Yandex.host_label(), "ya.ru");
        assert_eq!(SearchEngine::Brave.host_label(), "search.brave.com");
        assert_eq!(
            Language::English
                .strings()
                .settings_search_engine_default_badge,
            "Default"
        );
        assert_eq!(
            Language::Russian
                .strings()
                .settings_search_engine_default_badge,
            "По умолчанию"
        );
    }

    fn split_url_slices(url: &str, settings: UrlDisplaySettings) -> Vec<(&str, UrlDisplayTone)> {
        split_url_for_display_highlight(url, settings)
            .into_iter()
            .map(|seg| (&url[seg.range], seg.tone))
            .collect()
    }

    #[test]
    fn splits_http_and_vetra_urls_with_default_display_settings() {
        let defaults = UrlDisplaySettings::default();
        assert_eq!(defaults.scheme, UrlPartDisplayMode::Hide);
        assert_eq!(defaults.www, UrlPartDisplayMode::Hide);
        assert_eq!(defaults.port, UrlPartDisplayMode::Show);
        assert_eq!(defaults.path, UrlPartDisplayMode::Dim);
        assert_eq!(defaults.query, UrlPartDisplayMode::Dim);
        assert_eq!(defaults.fragment, UrlPartDisplayMode::Dim);

        assert_eq!(
            split_url_slices("https://www.example.com:8080/path?a=1#frag", defaults),
            vec![
                ("example.com:8080", UrlDisplayTone::Primary),
                ("/path?a=1#frag", UrlDisplayTone::Muted),
            ]
        );
        assert_eq!(
            split_url_slices("http://sub.example.com:8080/foo", defaults),
            vec![
                ("sub.example.com:8080", UrlDisplayTone::Primary),
                ("/foo", UrlDisplayTone::Muted),
            ]
        );
        assert_eq!(
            split_url_slices("https://user:pass@example.com/login", defaults),
            vec![
                ("user:pass@", UrlDisplayTone::Muted),
                ("example.com", UrlDisplayTone::Primary),
                ("/login", UrlDisplayTone::Muted),
            ]
        );
        assert_eq!(
            split_url_slices("http://[::1]:8080/api", defaults),
            vec![
                ("[::1]:8080", UrlDisplayTone::Primary),
                ("/api", UrlDisplayTone::Muted),
            ]
        );
        assert_eq!(
            split_url_slices("https://example.com", defaults),
            vec![("example.com", UrlDisplayTone::Primary)]
        );
        assert_eq!(
            split_url_slices("view-source:https://example.com/docs", defaults),
            vec![
                ("view-source:https://", UrlDisplayTone::Muted),
                ("example.com", UrlDisplayTone::Primary),
                ("/docs", UrlDisplayTone::Muted),
            ]
        );
        assert_eq!(
            split_url_slices("vetra://settings/general", defaults),
            vec![
                ("vetra://", UrlDisplayTone::Muted),
                ("settings", UrlDisplayTone::Primary),
                ("/general", UrlDisplayTone::Muted),
            ]
        );
        assert_eq!(
            split_url_slices("https://ru.wikipedia.org/wiki/Привет_мир", defaults),
            vec![
                ("ru.wikipedia.org", UrlDisplayTone::Primary),
                ("/wiki/Привет_мир", UrlDisplayTone::Muted),
            ]
        );
    }

    #[test]
    fn splits_url_parts_respecting_individual_mode_overrides() {
        let defaults = UrlDisplaySettings::default();
        let all_show = UrlDisplaySettings {
            scheme: UrlPartDisplayMode::Show,
            www: UrlPartDisplayMode::Show,
            port: UrlPartDisplayMode::Show,
            path: UrlPartDisplayMode::Show,
            query: UrlPartDisplayMode::Show,
            fragment: UrlPartDisplayMode::Show,
        };
        assert_eq!(
            split_url_slices("https://www.example.com:8080/docs?a=1#top", all_show),
            vec![(
                "https://www.example.com:8080/docs?a=1#top",
                UrlDisplayTone::Primary
            )]
        );
        // userinfo stays muted even when every configurable part is set to Show.
        assert_eq!(
            split_url_slices("https://user:pass@example.com/docs", all_show),
            vec![
                ("https://", UrlDisplayTone::Primary),
                ("user:pass@", UrlDisplayTone::Muted),
                ("example.com/docs", UrlDisplayTone::Primary),
            ]
        );

        let dim_port = UrlDisplaySettings {
            scheme: UrlPartDisplayMode::Dim,
            www: UrlPartDisplayMode::Dim,
            port: UrlPartDisplayMode::Dim,
            ..defaults
        };
        assert_eq!(
            split_url_slices("http://localhost:3000/api", dim_port),
            vec![
                ("http://", UrlDisplayTone::Muted),
                ("localhost", UrlDisplayTone::Primary),
                (":3000/api", UrlDisplayTone::Muted),
            ]
        );

        let show_query_only = UrlDisplaySettings {
            scheme: UrlPartDisplayMode::Dim,
            www: UrlPartDisplayMode::Dim,
            query: UrlPartDisplayMode::Show,
            ..defaults
        };
        assert_eq!(
            split_url_slices("https://example.com/docs?a=1#frag", show_query_only),
            vec![
                ("https://", UrlDisplayTone::Muted),
                ("example.com", UrlDisplayTone::Primary),
                ("/docs", UrlDisplayTone::Muted),
                ("?a=1", UrlDisplayTone::Primary),
                ("#frag", UrlDisplayTone::Muted),
            ]
        );

        let show_fragment_only = UrlDisplaySettings {
            scheme: UrlPartDisplayMode::Dim,
            www: UrlPartDisplayMode::Dim,
            fragment: UrlPartDisplayMode::Show,
            ..defaults
        };
        assert_eq!(
            split_url_slices("https://example.com#section?notquery", show_fragment_only),
            vec![
                ("https://", UrlDisplayTone::Muted),
                ("example.com#section?notquery", UrlDisplayTone::Primary),
            ]
        );

        let show_www_and_path = UrlDisplaySettings {
            scheme: UrlPartDisplayMode::Dim,
            www: UrlPartDisplayMode::Show,
            path: UrlPartDisplayMode::Show,
            ..defaults
        };
        assert_eq!(
            split_url_slices("https://WWW.example.com/docs?q=1", show_www_and_path),
            vec![
                ("https://", UrlDisplayTone::Muted),
                ("WWW.example.com/docs", UrlDisplayTone::Primary),
                ("?q=1", UrlDisplayTone::Muted),
            ]
        );
    }

    #[test]
    fn splits_url_parts_with_hide_mode() {
        let defaults = UrlDisplaySettings::default();
        let show_scheme_hide_www = UrlDisplaySettings {
            scheme: UrlPartDisplayMode::Show,
            www: UrlPartDisplayMode::Hide,
            path: UrlPartDisplayMode::Hide,
            query: UrlPartDisplayMode::Hide,
            fragment: UrlPartDisplayMode::Hide,
            ..defaults
        };
        assert_eq!(
            split_url_slices(
                "https://www.example.com:8080/docs?a=1#top",
                show_scheme_hide_www
            ),
            vec![
                ("https://", UrlDisplayTone::Primary),
                ("example.com:8080", UrlDisplayTone::Primary),
            ]
        );
        // userinfo stays muted and visible even when scheme and www are hidden.
        let all_hide = UrlDisplaySettings {
            scheme: UrlPartDisplayMode::Hide,
            www: UrlPartDisplayMode::Hide,
            port: UrlPartDisplayMode::Hide,
            path: UrlPartDisplayMode::Hide,
            query: UrlPartDisplayMode::Hide,
            fragment: UrlPartDisplayMode::Hide,
        };
        assert_eq!(
            split_url_slices(
                "https://user:pass@www.example.com:8080/docs?a=1#top",
                all_hide
            ),
            vec![
                ("user:pass@", UrlDisplayTone::Muted),
                ("example.com", UrlDisplayTone::Primary),
            ]
        );
    }

    #[test]
    fn splits_file_and_non_url_inputs_for_display_highlighting() {
        let defaults = UrlDisplaySettings::default();
        assert_eq!(
            split_url_slices("file:///D:/Downloads/отчёт.html", defaults),
            vec![
                ("D:/Downloads/", UrlDisplayTone::Muted),
                ("отчёт.html", UrlDisplayTone::Primary),
            ]
        );
        assert_eq!(
            split_url_slices("file:///D:/Downloads/", defaults),
            vec![("D:/Downloads/", UrlDisplayTone::Primary)]
        );
        let show_scheme = UrlDisplaySettings {
            scheme: UrlPartDisplayMode::Show,
            ..defaults
        };
        assert_eq!(
            split_url_slices("file:///D:/Downloads/отчёт.html", show_scheme),
            vec![
                ("file:///", UrlDisplayTone::Primary),
                ("D:/Downloads/", UrlDisplayTone::Muted),
                ("отчёт.html", UrlDisplayTone::Primary),
            ]
        );
        let dim_scheme = UrlDisplaySettings {
            scheme: UrlPartDisplayMode::Dim,
            ..defaults
        };
        assert_eq!(
            split_url_slices("file:///D:/Downloads/отчёт.html", dim_scheme),
            vec![
                ("file:///D:/Downloads/", UrlDisplayTone::Muted),
                ("отчёт.html", UrlDisplayTone::Primary),
            ]
        );
        assert_eq!(
            split_url_slices("rust gpui browser", defaults),
            vec![("rust gpui browser", UrlDisplayTone::Primary)]
        );
        assert_eq!(
            split_url_slices("about:blank", defaults),
            vec![("about:blank", UrlDisplayTone::Primary)]
        );
        assert_eq!(
            split_url_slices("https://", defaults),
            vec![("https://", UrlDisplayTone::Primary)]
        );
        assert_eq!(
            split_url_slices("", defaults),
            Vec::<(&str, UrlDisplayTone)>::new()
        );
    }

    #[test]
    fn settings_section_urls_redirect_root_and_format_localized_titles() {
        assert_eq!(
            InternalPage::parse("vetra://settings"),
            Some(InternalPage::Settings(SettingsSection::General))
        );
        assert_eq!(
            InternalPage::parse("VETRA://Settings/"),
            Some(InternalPage::Settings(SettingsSection::General))
        );
        assert_eq!(
            InternalPage::parse("vetra://settings/general"),
            Some(InternalPage::Settings(SettingsSection::General))
        );
        assert_eq!(
            InternalPage::parse("VETRA://Settings/Tabs/"),
            Some(InternalPage::Settings(SettingsSection::TabsAndPanels))
        );
        assert_eq!(
            InternalPage::parse("vetra://settings/address-bar"),
            Some(InternalPage::Settings(SettingsSection::AddressBar))
        );
        assert_eq!(
            InternalPage::parse("vetra://settings/search"),
            Some(InternalPage::Settings(SettingsSection::Search))
        );
        assert_eq!(
            InternalPage::parse("vetra://settings/sites"),
            Some(InternalPage::Settings(SettingsSection::Sites))
        );
        assert_eq!(
            InternalPage::parse("vetra://settings/shortcuts"),
            Some(InternalPage::Settings(SettingsSection::Shortcuts))
        );
        assert_eq!(
            InternalPage::parse("vetra://settings/unknown-future-section"),
            Some(InternalPage::Settings(SettingsSection::General))
        );

        assert_eq!(
            normalize_url("vetra://settings"),
            "vetra://settings/general"
        );
        assert_eq!(
            normalize_url("VETRA://Settings/"),
            "vetra://settings/general"
        );
        assert_eq!(
            normalize_url("VETRA://Settings/Tabs/"),
            "vetra://settings/tabs"
        );
        assert_eq!(
            normalize_url("vetra://settings/nonexistent"),
            "vetra://settings/general"
        );
        assert!(!is_recordable_history_url("vetra://settings/tabs"));

        let tabs_page = InternalPage::Settings(SettingsSection::TabsAndPanels);
        assert_eq!(tabs_page.url(), "vetra://settings/tabs");
        assert_eq!(
            tabs_page.title_in(Language::English),
            "Settings \u{2014} Tabs"
        );
        assert_eq!(
            tabs_page.title_in(Language::Russian),
            "Настройки \u{2014} Вкладки"
        );
    }

    #[test]
    fn bookmarks_folder_urls_parse_normalize_and_format() {
        assert_eq!(
            InternalPage::parse("vetra://bookmarks"),
            Some(InternalPage::Bookmarks(BookmarkId::ROOT))
        );
        assert_eq!(
            InternalPage::parse("VETRA://Bookmarks/"),
            Some(InternalPage::Bookmarks(BookmarkId::ROOT))
        );
        assert_eq!(
            InternalPage::parse("vetra://bookmarks/0"),
            Some(InternalPage::Bookmarks(BookmarkId::ROOT))
        );
        assert_eq!(
            InternalPage::parse("VETRA://Bookmarks/42/"),
            Some(InternalPage::Bookmarks(BookmarkId(42)))
        );
        assert_eq!(
            InternalPage::parse("vetra://bookmarks/not-a-number"),
            Some(InternalPage::Bookmarks(BookmarkId::ROOT))
        );
        assert_eq!(normalize_url("vetra://bookmarks/0"), "vetra://bookmarks");
        assert_eq!(
            normalize_url("VETRA://Bookmarks/42/"),
            "vetra://bookmarks/42"
        );
        assert_eq!(
            normalize_url("vetra://bookmarks/invalid"),
            "vetra://bookmarks"
        );
        assert!(!is_recordable_history_url("vetra://bookmarks/42"));
        assert_eq!(InternalPage::BOOKMARKS_ROOT.url(), "vetra://bookmarks");
        assert_eq!(
            InternalPage::Bookmarks(BookmarkId(42)).url(),
            "vetra://bookmarks/42"
        );
    }
}
