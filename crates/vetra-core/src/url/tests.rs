use super::*;
use crate::bookmarks::BookmarkId;
use crate::i18n::Language;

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
