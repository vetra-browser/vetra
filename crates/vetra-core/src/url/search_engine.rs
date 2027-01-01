use crate::i18n::Language;
use serde::{Deserialize, Serialize};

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
