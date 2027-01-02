use super::{
    AppSettings, BookmarksBarDisplayMode, ChromePanelConfig, CloseTabActivation, FindBarPosition,
    MAX_PANELS_PER_EDGE, MenuButtonIcon, PanelEdge, TabAudioIconPosition, TabMinWidth, ToolbarItem,
};
use crate::bookmarks::BookmarkId;
use crate::history::HistoryRetention;
use crate::i18n::Language;
use crate::paths::{ProfileHostOs, resolve_profile_dir_from_env};
use crate::search_engines::SearchEngineCatalog;
use crate::shortcuts::{ShortcutAction, ShortcutBindings};
use crate::tabs::IdleUnloadTimeout;
use crate::url::{SearchEngine, UrlDisplaySettings, UrlPartDisplayMode};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

#[test]
fn defaults_to_english_animations_enabled_auto_hide_disabled_and_restore_tabs_enabled() {
    let settings = AppSettings::default();
    assert_eq!(settings.language, Language::English);
    assert!(settings.address_bar_history_suggestions);
    assert!(settings.address_bar_bookmark_suggestions);
    assert!(settings.address_bar_inline_autocomplete);
    assert!(settings.address_bar_search_suggestions);
    assert!(!settings.address_bar_search_suggestions_in_anonymous);
    assert_eq!(settings.url_display, UrlDisplaySettings::default());
    assert!(settings.animations);
    assert!(!settings.system_window_frame);
    assert_eq!(settings.panels, ChromePanelConfig::default_panels());
    assert!(settings.panels.iter().all(|p| !p.auto_hide));
    assert!(settings.restore_previous_tabs);
    assert!(!settings.unload_background_tabs_on_startup);
    assert!(settings.defer_background_tab_media);
    assert!(settings.auto_load_unloaded_tabs);
    assert_eq!(settings.tab_min_width, TabMinWidth::Px(80));
    assert_eq!(settings.tab_max_width_px, 240);
}

#[test]
fn round_trips_search_engine_and_defaults_to_google_on_legacy_files() {
    let default_settings = AppSettings::default();
    assert_eq!(default_settings.search_engines.default_id(), "google");
    assert_eq!(default_settings.search_engines.entries().len(), 7);

    let legacy = "language = ru\nanimations = true\n";
    let parsed_legacy = AppSettings::parse(legacy);
    assert_eq!(parsed_legacy.search_engines.default_id(), "google");
    assert_eq!(parsed_legacy.search_engines.entries().len(), 7);

    let legacy_ddg = "language = en\nsearch_engine = duckduckgo\n";
    let parsed_ddg = AppSettings::parse(legacy_ddg);
    assert_eq!(parsed_ddg.search_engines.default_id(), "duckduckgo");
    assert_eq!(parsed_ddg.search_engines.entries().len(), 7);

    for engine in SearchEngine::ALL {
        let custom = AppSettings {
            search_engines: SearchEngineCatalog::with_builtin_default(engine),
            ..Default::default()
        };
        let serialized = custom.serialize();
        assert!(
            serialized.contains(&format!("search_engine = {}\n", engine.config_key())),
            "missing search_engine key in:\n{serialized}"
        );
        assert_eq!(AppSettings::parse(&serialized), custom);
    }

    // Custom added + edited + deleted engines round-trip losslessly (including `|` in names/URLs).
    let mut catalog = SearchEngineCatalog::default();
    catalog.remove_entry("bing");
    let custom_id = catalog
        .add_custom(
            &crate::SearchEngineDraft {
                name: "YouTube | Video".to_string(),
                keyword: "yt".to_string(),
                url_template: "https://www.youtube.com/results?search_query=%s&sp=a|b".to_string(),
            },
            Language::Russian,
        )
        .expect("add custom engine");
    assert!(catalog.set_default(&custom_id));
    let with_custom = AppSettings {
        search_engines: catalog,
        ..Default::default()
    };
    let serialized_custom = with_custom.serialize();
    assert_eq!(AppSettings::parse(&serialized_custom), with_custom);
}

#[test]
fn round_trips_unload_background_tabs_on_startup_and_defaults_false_on_legacy_files() {
    let legacy = "language = ru\nrestore_previous_tabs = true\n";
    let parsed_legacy = AppSettings::parse(legacy);
    assert!(!parsed_legacy.unload_background_tabs_on_startup);

    let custom = AppSettings {
        unload_background_tabs_on_startup: true,
        ..Default::default()
    };
    let serialized = custom.serialize();
    assert!(serialized.contains("unload_background_tabs_on_startup = true\n"));
    assert_eq!(AppSettings::parse(&serialized), custom);
}

#[test]
fn round_trips_defer_background_tab_media_and_defaults_true_on_legacy_files() {
    let legacy = "language = ru\nrestore_previous_tabs = true\n";
    let parsed_legacy = AppSettings::parse(legacy);
    assert!(parsed_legacy.defer_background_tab_media);

    let custom = AppSettings {
        defer_background_tab_media: false,
        ..Default::default()
    };
    let serialized = custom.serialize();
    assert!(serialized.contains("defer_background_tab_media = false\n"));
    assert_eq!(AppSettings::parse(&serialized), custom);
}

#[test]
fn round_trips_auto_load_unloaded_tabs_and_defaults_true_on_legacy_files() {
    let legacy = "language = ru\nrestore_previous_tabs = true\n";
    let parsed_legacy = AppSettings::parse(legacy);
    assert!(parsed_legacy.auto_load_unloaded_tabs);

    let custom = AppSettings {
        auto_load_unloaded_tabs: false,
        ..Default::default()
    };
    let serialized = custom.serialize();
    assert!(serialized.contains("auto_load_unloaded_tabs = false\n"));
    assert_eq!(AppSettings::parse(&serialized), custom);
}

#[test]
fn round_trips_close_tab_activation_and_defaults_chrome_on_legacy_files() {
    let legacy = "language = ru\nrestore_previous_tabs = true\n";
    let parsed_legacy = AppSettings::parse(legacy);
    assert!(parsed_legacy.prefer_related_tab_on_close);
    assert_eq!(
        parsed_legacy.close_tab_activation,
        CloseTabActivation::Right
    );

    for mode in CloseTabActivation::ALL {
        let custom = AppSettings {
            prefer_related_tab_on_close: false,
            close_tab_activation: mode,
            ..Default::default()
        };
        let serialized = custom.serialize();
        assert!(serialized.contains("prefer_related_tab_on_close = false\n"));
        assert!(serialized.contains(&format!("close_tab_activation = {}\n", mode.config_key())));
        assert_eq!(AppSettings::parse(&serialized), custom);
    }
}

#[test]
fn round_trips_alt_click_toggle_tab_load_and_defaults_true_on_legacy_files() {
    let legacy = "language = ru\nrestore_previous_tabs = true\n";
    let parsed_legacy = AppSettings::parse(legacy);
    assert!(parsed_legacy.alt_click_toggle_tab_load);
    assert!(parsed_legacy.middle_click_close_tab);
    assert!(parsed_legacy.tab_drag_reorder);
    assert!(parsed_legacy.tab_bar_wheel_scroll);

    let custom = AppSettings {
        alt_click_toggle_tab_load: false,
        middle_click_close_tab: false,
        tab_drag_reorder: false,
        tab_bar_wheel_scroll: false,
        ..Default::default()
    };
    let serialized = custom.serialize();
    assert!(serialized.contains("alt_click_toggle_tab_load = false\n"));
    assert!(serialized.contains("middle_click_close_tab = false\n"));
    assert!(serialized.contains("tab_drag_reorder = false\n"));
    assert!(serialized.contains("tab_bar_wheel_scroll = false\n"));
    assert_eq!(AppSettings::parse(&serialized), custom);
}

#[test]
fn round_trips_system_window_frame_and_defaults_false_on_legacy_files() {
    let legacy = "language = ru\nanimations = true\n";
    let parsed_legacy = AppSettings::parse(legacy);
    assert!(!parsed_legacy.system_window_frame);

    let startup = AppSettings::default();
    assert!(!startup.requires_restart_vs(&startup));

    let mut custom = AppSettings {
        system_window_frame: true,
        ..Default::default()
    };
    assert!(custom.requires_restart_vs(&startup));
    let serialized = custom.serialize();
    assert!(serialized.contains("system_window_frame = true\n"));
    assert_eq!(AppSettings::parse(&serialized), custom);

    custom.system_window_frame = false;
    assert!(!custom.requires_restart_vs(&startup));
}

#[test]
fn round_trips_english_enabled_settings_text() {
    let en_enabled = AppSettings {
        language: Language::English,
        search_engines: SearchEngineCatalog::with_builtin_default(SearchEngine::Google),
        find_bar_position: FindBarPosition::TopRight,
        find_in_page_toggle_on_shortcut: false,
        address_bar_history_suggestions: true,
        address_bar_bookmark_suggestions: true,
        address_bar_inline_autocomplete: true,
        address_bar_search_suggestions: true,
        address_bar_search_suggestions_in_anonymous: true,
        url_display: UrlDisplaySettings {
            scheme: UrlPartDisplayMode::Hide,
            www: UrlPartDisplayMode::Show,
            port: UrlPartDisplayMode::Dim,
            path: UrlPartDisplayMode::Show,
            query: UrlPartDisplayMode::Hide,
            fragment: UrlPartDisplayMode::Show,
        },
        animations: true,
        system_window_frame: true,
        restore_previous_tabs: true,
        unload_background_tabs_on_startup: true,
        defer_background_tab_media: true,
        history_retention: HistoryRetention::Month1,
        auto_load_unloaded_tabs: true,
        prefer_related_tab_on_close: true,
        close_tab_activation: CloseTabActivation::Left,
        idle_unload_timeout: IdleUnloadTimeout::Hour1,
        alt_click_toggle_tab_load: true,
        middle_click_close_tab: true,
        tab_drag_reorder: true,
        tab_bar_wheel_scroll: true,
        hide_back_when_empty: true,
        hide_forward_when_empty: false,
        hide_downloads_when_empty: true,
        bookmarks_bar_visible: true,
        hide_bookmarks_bar_when_empty: true,
        bookmarks_bar_folder_id: BookmarkId::ROOT,
        bookmarks_bar_display: BookmarksBarDisplayMode::IconAndTitle,
        downloads_dir: None,
        ask_where_to_save_downloads: true,
        panels: vec![
            ChromePanelConfig {
                id: "tab-bar".to_string(),
                edge: PanelEdge::Top,
                auto_hide: true,
                items: ToolbarItem::default_tab_bar_order(),
                width_px: None,
                full_height: false,
            },
            ChromePanelConfig {
                id: "url-bar".to_string(),
                edge: PanelEdge::Top,
                auto_hide: false,
                items: ToolbarItem::default_order(),
                width_px: None,
                full_height: false,
            },
        ],
        tab_min_width: TabMinWidth::Auto,
        tab_max_width_px: 280,
        tab_audio_icon_position: TabAudioIconPosition::LeftOfCloseButton,
        vertical_new_tab_show_label: true,
        menu_button_icon: MenuButtonIcon::Bars,
        menu_button_logo_color: false,
        menu_button_logo_chevron: true,
        pinned_extensions: Vec::new(),
        link_clicks: crate::LinkClickBindings::default(),
        shortcuts: ShortcutBindings::default(),
    };
    let en_text = en_enabled.serialize();
    assert!(en_text.contains("address_bar_history_suggestions = true\n"));
    assert!(en_text.contains("address_bar_bookmark_suggestions = true\n"));
    assert!(en_text.contains("address_bar_inline_autocomplete = true\n"));
    assert!(en_text.contains("address_bar_search_suggestions = true\n"));
    assert!(en_text.contains("address_bar_search_suggestions_in_anonymous = true\n"));
    assert!(en_text.contains("url_part_scheme = hide\n"));
    assert!(en_text.contains("url_part_www = show\n"));
    assert!(en_text.contains("url_part_port = dim\n"));
    assert!(en_text.contains("url_part_path = show\n"));
    assert!(en_text.contains("url_part_query = hide\n"));
    assert!(en_text.contains("url_part_fragment = show\n"));
    assert!(en_text.contains("tab_min_width = auto\n"));
    assert!(en_text.contains("hide_back_when_empty = true\n"));
    assert!(en_text.contains("hide_forward_when_empty = false\n"));
    assert_eq!(AppSettings::parse(&en_text), en_enabled);
}

#[test]
fn round_trips_russian_disabled_settings_text() {
    let ru_disabled = AppSettings {
        language: Language::Russian,
        search_engines: SearchEngineCatalog::with_builtin_default(SearchEngine::Yandex),
        find_bar_position: FindBarPosition::TopLeft,
        find_in_page_toggle_on_shortcut: true,
        address_bar_history_suggestions: false,
        address_bar_bookmark_suggestions: false,
        address_bar_inline_autocomplete: false,
        address_bar_search_suggestions: false,
        address_bar_search_suggestions_in_anonymous: false,
        url_display: UrlDisplaySettings {
            scheme: UrlPartDisplayMode::Show,
            www: UrlPartDisplayMode::Dim,
            port: UrlPartDisplayMode::Show,
            path: UrlPartDisplayMode::Dim,
            query: UrlPartDisplayMode::Show,
            fragment: UrlPartDisplayMode::Dim,
        },
        animations: false,
        system_window_frame: false,
        restore_previous_tabs: false,
        unload_background_tabs_on_startup: false,
        defer_background_tab_media: false,
        history_retention: HistoryRetention::Never,
        auto_load_unloaded_tabs: false,
        prefer_related_tab_on_close: false,
        close_tab_activation: CloseTabActivation::RecentlyUsed,
        idle_unload_timeout: IdleUnloadTimeout::Never,
        alt_click_toggle_tab_load: false,
        middle_click_close_tab: false,
        tab_drag_reorder: false,
        tab_bar_wheel_scroll: false,
        hide_back_when_empty: false,
        hide_forward_when_empty: true,
        hide_downloads_when_empty: false,
        bookmarks_bar_visible: false,
        hide_bookmarks_bar_when_empty: false,
        bookmarks_bar_folder_id: BookmarkId(7),
        bookmarks_bar_display: BookmarksBarDisplayMode::IconOnly,
        downloads_dir: Some(std::path::PathBuf::from("D:\\Downloads")),
        ask_where_to_save_downloads: false,
        panels: vec![
            ChromePanelConfig {
                id: "url-bar".to_string(),
                edge: PanelEdge::Top,
                auto_hide: false,
                items: vec![
                    ToolbarItem::WindowControls,
                    ToolbarItem::Menu,
                    ToolbarItem::AddressBar,
                    ToolbarItem::Back,
                    ToolbarItem::Forward,
                    ToolbarItem::Reload,
                    ToolbarItem::Separator,
                    ToolbarItem::Spacer,
                ],
                width_px: None,
                full_height: false,
            },
            ChromePanelConfig {
                id: "tab-bar".to_string(),
                edge: PanelEdge::Bottom,
                auto_hide: true,
                items: vec![ToolbarItem::TabStrip],
                width_px: None,
                full_height: false,
            },
        ],
        tab_min_width: TabMinWidth::Px(110),
        tab_max_width_px: 200,
        tab_audio_icon_position: TabAudioIconPosition::RightOfSiteIcon,
        vertical_new_tab_show_label: false,
        menu_button_icon: MenuButtonIcon::Logo,
        menu_button_logo_color: true,
        menu_button_logo_chevron: false,
        pinned_extensions: vec!["ext-alpha".to_string(), "ext-beta".to_string()],
        link_clicks: {
            let mut lc = crate::LinkClickBindings::default();
            lc.set_action(
                crate::LinkClickGesture::MiddleClick,
                Some(crate::LinkOpenAction::ForegroundTab),
            );
            lc.set_action(crate::LinkClickGesture::ShiftClick, None);
            lc
        },
        shortcuts: ShortcutBindings::default(),
    };
    assert_eq!(AppSettings::parse(&ru_disabled.serialize()), ru_disabled);
}

#[test]
fn clamps_and_couples_tab_min_and_max_widths() {
    let legacy = "language = en\nanimations = true\n";
    let parsed_legacy = AppSettings::parse(legacy);
    assert_eq!(parsed_legacy.tab_min_width, TabMinWidth::Px(80));
    assert_eq!(parsed_legacy.tab_max_width_px, 240);

    let auto_upper = "tab_min_width = AUTO\ntab_max_width = 180\n";
    let parsed_auto = AppSettings::parse(auto_upper);
    assert_eq!(parsed_auto.tab_min_width, TabMinWidth::Auto);
    assert_eq!(parsed_auto.tab_min_width.resolve_px(57, 180), 57);
    assert_eq!(parsed_auto.tab_min_width.resolve_px(66, 180), 66);

    let fixed_raw = "tab_min_width = fixed\ntab_max_width = 220\n";
    let parsed_fixed = AppSettings::parse(fixed_raw);
    assert_eq!(parsed_fixed.tab_min_width, TabMinWidth::Fixed);
    assert_eq!(parsed_fixed.tab_min_width.resolve_px(34, 220), 220);
    assert_eq!(parsed_fixed.tab_min_width.resolve_px(34, 300), 300);
    assert!(parsed_fixed.serialize().contains("tab_min_width = fixed\n"));

    let out_of_bounds = "tab_min_width = 12\ntab_max_width = 999\n";
    let clamped = AppSettings::parse(out_of_bounds);
    assert_eq!(clamped.tab_min_width, TabMinWidth::Px(34));
    assert_eq!(clamped.tab_max_width_px, 400);

    let inverted = "tab_min_width = 190\ntab_max_width = 120\n";
    let normalized = AppSettings::parse(inverted);
    assert_eq!(normalized.tab_min_width, TabMinWidth::Px(190));
    assert_eq!(normalized.tab_max_width_px, 190);

    let mut s = AppSettings::default();
    s.set_tab_max_width_px(120);
    assert_eq!(s.tab_min_width, TabMinWidth::Px(80));
    assert_eq!(s.tab_max_width_px, 120);

    // Dragging min width past max width pushes max width up with it.
    s.set_tab_min_width_px(165);
    assert_eq!(s.tab_min_width, TabMinWidth::Px(165));
    assert_eq!(s.tab_max_width_px, 165);

    // Dragging max width below min width pushes min width down with it.
    s.set_tab_max_width_px(56);
    assert_eq!(s.tab_min_width, TabMinWidth::Px(56));
    assert_eq!(s.tab_max_width_px, 56);

    // Dragging min slider to or below the theme's adaptive floor switches into `TabMinWidth::Auto`
    // so subsequent theme edits (e.g. 74px -> 57px) follow the theme down automatically.
    s.set_tab_min_width_with_floor_px(74, 74);
    assert_eq!(s.tab_min_width, TabMinWidth::Auto);
    assert_eq!(s.tab_min_width.resolve_px(57, 74), 57);
    assert_eq!(s.tab_max_width_px, 74);

    // Dragging 1px above the theme floor switches back to an explicit pixel width.
    s.set_tab_min_width_with_floor_px(75, 74);
    assert_eq!(s.tab_min_width, TabMinWidth::Px(75));

    s.set_tab_max_width_with_floor_px(60, 74);
    assert_eq!(s.tab_min_width, TabMinWidth::Auto);
    assert_eq!(s.tab_max_width_px, 74);

    // Dragging min slider to the current max width switches into `TabMinWidth::Fixed`,
    // which stays pinned to the max width when max width grows or shrinks.
    s.set_tab_max_width_with_floor_px(200, 34);
    s.set_tab_min_width_with_floor_px(200, 34);
    assert_eq!(s.tab_min_width, TabMinWidth::Fixed);
    s.set_tab_max_width_with_floor_px(320, 34);
    assert_eq!(s.tab_min_width, TabMinWidth::Fixed);
    assert_eq!(s.tab_min_width.resolve_px(34, s.tab_max_width_px), 320);
    s.set_tab_max_width_with_floor_px(140, 34);
    assert_eq!(s.tab_min_width, TabMinWidth::Fixed);
    assert_eq!(s.tab_min_width.resolve_px(34, s.tab_max_width_px), 140);

    // Numeric min width clamped by shrinking max width stays numeric when max grows back.
    s.set_tab_min_width_with_floor_px(120, 34);
    assert_eq!(s.tab_min_width, TabMinWidth::Px(120));
    s.set_tab_max_width_with_floor_px(120, 34);
    assert_eq!(s.tab_min_width, TabMinWidth::Px(120));
    s.set_tab_max_width_with_floor_px(240, 34);
    assert_eq!(s.tab_min_width, TabMinWidth::Px(120));

    s.set_tab_min_width_with_floor_px(250, 270);
    assert_eq!(s.tab_min_width, TabMinWidth::Auto);
    assert_eq!(s.tab_min_width.resolve_px(270, 270), 270);
    assert_eq!(s.tab_max_width_px, 270);
}

#[test]
fn parses_legacy_files_comments_whitespace_and_ignores_unknown_keys() {
    let legacy = "\n# Vetra settings\nunknown = 123\n  auto_hide_tabs = TRUE  \n";
    let settings = AppSettings::parse(legacy);
    assert_eq!(settings.language, Language::English);
    assert!(
        settings.animations,
        "legacy settings.cfg without animations must default to true"
    );
    assert!(
        settings.panels[0].auto_hide,
        "legacy auto_hide_tabs = TRUE must migrate onto the tab-bar panel"
    );
    assert!(
        settings.restore_previous_tabs,
        "legacy settings.cfg without restore_previous_tabs must default to true"
    );

    let ru_raw = "language = RU\nanimations = 0\nauto_hide_tabs = 0\nrestore_previous_tabs = 0\n";
    let ru_settings = AppSettings::parse(ru_raw);
    assert_eq!(ru_settings.language, Language::Russian);
    assert!(!ru_settings.animations);
    assert!(!ru_settings.panels[0].auto_hide);
    assert!(!ru_settings.restore_previous_tabs);

    let invalid = "language = klingon\nanimations = maybe\nauto_hide_tabs = maybe\nrestore_previous_tabs = maybe\n";
    let fallback = AppSettings::parse(invalid);
    assert_eq!(fallback.language, Language::English);
    assert!(fallback.animations);
    assert!(!fallback.panels[0].auto_hide);
    assert!(fallback.restore_previous_tabs);
}

#[test]
fn resolves_os_default_profile_dirs_and_vetra_profile_dir_override() {
    let cwd = Path::new("D:\\work");

    assert_eq!(
        resolve_profile_dir_from_env(
            ProfileHostOs::Windows,
            None,
            Some(OsStr::new("C:\\Users\\user\\AppData\\Local")),
            None,
            Some(OsStr::new("C:\\Users\\user")),
            cwd,
        ),
        PathBuf::from("C:\\Users\\user\\AppData\\Local")
            .join("Vetra")
            .join("profile")
    );

    assert_eq!(
        resolve_profile_dir_from_env(
            ProfileHostOs::Windows,
            Some(OsStr::new("   ")),
            None,
            None,
            Some(OsStr::new("C:\\Users\\user")),
            cwd,
        ),
        PathBuf::from("C:\\Users\\user")
            .join("AppData")
            .join("Local")
            .join("Vetra")
            .join("profile")
    );

    assert_eq!(
        resolve_profile_dir_from_env(
            ProfileHostOs::MacOs,
            None,
            None,
            None,
            Some(OsStr::new("/Users/user")),
            cwd,
        ),
        PathBuf::from("/Users/user")
            .join("Library")
            .join("Application Support")
            .join("Vetra")
            .join("profile")
    );

    assert_eq!(
        resolve_profile_dir_from_env(
            ProfileHostOs::LinuxOrOther,
            None,
            None,
            Some(OsStr::new("/home/user/.xdg-data")),
            Some(OsStr::new("/home/user")),
            cwd,
        ),
        PathBuf::from("/home/user/.xdg-data")
            .join("vetra")
            .join("profile")
    );

    assert_eq!(
        resolve_profile_dir_from_env(
            ProfileHostOs::LinuxOrOther,
            None,
            None,
            None,
            Some(OsStr::new("/home/user")),
            cwd,
        ),
        PathBuf::from("/home/user")
            .join(".local")
            .join("share")
            .join("vetra")
            .join("profile")
    );

    assert_eq!(
        resolve_profile_dir_from_env(
            ProfileHostOs::Windows,
            Some(OsStr::new("D:\\portable\\my-profile")),
            Some(OsStr::new("C:\\Users\\user\\AppData\\Local")),
            None,
            Some(OsStr::new("C:\\Users\\user")),
            cwd,
        ),
        PathBuf::from("D:\\portable\\my-profile")
    );

    assert_eq!(
        resolve_profile_dir_from_env(ProfileHostOs::Windows, None, None, None, None, cwd),
        cwd.join("profile")
    );
}

#[test]
fn shortcut_bindings_support_defaults_conflict_guard_steal_and_reset() {
    let mut bindings = ShortcutBindings::default();
    assert!(bindings.is_all_default());
    assert_eq!(
        bindings.shortcuts_for(ShortcutAction::ReloadTab),
        &["ctrl+r".to_string(), "f5".to_string()]
    );
    assert_eq!(
        bindings.shortcuts_for(ShortcutAction::ReloadTabIgnoreCache),
        &["ctrl+shift+r".to_string(), "ctrl+f5".to_string()]
    );
    assert_eq!(
        bindings
            .primary_display(ShortcutAction::ReloadTabIgnoreCache)
            .as_deref(),
        Some("Ctrl+Shift+R")
    );
    assert_eq!(
        bindings.action_for_shortcut("Ctrl+Shift+К"),
        Some(ShortcutAction::ReloadTabIgnoreCache)
    );
    assert_eq!(
        bindings.action_for_shortcut("Ctrl+F5"),
        Some(ShortcutAction::ReloadTabIgnoreCache)
    );
    assert_eq!(
        bindings.shortcuts_for(ShortcutAction::OpenSettings),
        &["ctrl+,".to_string()]
    );
    assert_eq!(
        bindings.shortcuts_for(ShortcutAction::NewWindow),
        &["ctrl+n".to_string()]
    );
    assert_eq!(
        bindings
            .primary_display(ShortcutAction::NewWindow)
            .as_deref(),
        Some("Ctrl+N")
    );
    assert_eq!(
        bindings.shortcuts_for(ShortcutAction::ExitApp),
        &["ctrl+shift+q".to_string()]
    );
    assert_eq!(
        bindings.primary_display(ShortcutAction::ExitApp).as_deref(),
        Some("Ctrl+Shift+Q")
    );
    assert_eq!(
        bindings.action_for_shortcut("Ctrl+Ц"),
        Some(ShortcutAction::CloseTab)
    );
    assert_eq!(
        bindings
            .primary_display(ShortcutAction::CloseTab)
            .as_deref(),
        Some("Ctrl+W")
    );

    // Assigning an occupied shortcut without force_steal returns Err(conflicting_action)
    // and leaves both actions untouched.
    assert_eq!(
        bindings.assign_shortcut(ShortcutAction::DuplicateTab, None, "Ctrl+T", false),
        Err(ShortcutAction::NewTab)
    );
    assert_eq!(
        bindings.shortcuts_for(ShortcutAction::NewTab),
        &["ctrl+t".to_string()]
    );
    assert_eq!(
        bindings.shortcuts_for(ShortcutAction::DuplicateTab),
        [] as [String; 0]
    );
}

#[test]
fn shortcut_bindings_support_force_steal_and_action_reset() {
    let mut bindings = ShortcutBindings::default();
    // Confirming replacement (force_steal = true) moves Ctrl+T from NewTab to DuplicateTab.
    assert_eq!(
        bindings.assign_shortcut(ShortcutAction::DuplicateTab, None, "Ctrl+T", true),
        Ok(())
    );
    assert_eq!(
        bindings.shortcuts_for(ShortcutAction::NewTab),
        [] as [String; 0]
    );
    assert_eq!(
        bindings.shortcuts_for(ShortcutAction::DuplicateTab),
        &["ctrl+t".to_string()]
    );
    assert!(!bindings.is_action_default(ShortcutAction::NewTab));
    assert!(!bindings.is_all_default());

    // Appending a second shortcut to DuplicateTab works; resetting NewTab detects conflict unless force_steal.
    assert_eq!(
        bindings.assign_shortcut(ShortcutAction::DuplicateTab, None, "Ctrl+Shift+D", false),
        Ok(())
    );
    assert_eq!(
        bindings.shortcuts_for(ShortcutAction::DuplicateTab),
        &["ctrl+t".to_string(), "ctrl+shift+d".to_string()]
    );
    assert_eq!(
        bindings.reset_action(ShortcutAction::NewTab, false),
        Err(("ctrl+t".to_string(), ShortcutAction::DuplicateTab))
    );
    assert_eq!(bindings.reset_action(ShortcutAction::NewTab, true), Ok(()));
    assert_eq!(
        bindings.shortcuts_for(ShortcutAction::NewTab),
        &["ctrl+t".to_string()]
    );
    assert_eq!(
        bindings.shortcuts_for(ShortcutAction::DuplicateTab),
        &["ctrl+shift+d".to_string()]
    );

    bindings.reset_all();
    assert!(bindings.is_all_default());
}

#[test]
fn shortcut_bindings_round_trip_empty_multi_key_and_comma_serialization() {
    let mut bindings = ShortcutBindings::default();
    assert_eq!(
        bindings.assign_shortcut(ShortcutAction::DuplicateTab, None, "Ctrl+Shift+D", false),
        Ok(())
    );
    assert!(bindings.remove_shortcut_at(ShortcutAction::CloseTab, 0));
    assert_eq!(
        bindings.shortcuts_for(ShortcutAction::CloseTab),
        &["ctrl+f4".to_string()]
    );
    assert!(bindings.remove_shortcut_at(ShortcutAction::CloseTab, 0));
    assert_eq!(
        bindings.shortcuts_for(ShortcutAction::CloseTab),
        [] as [String; 0]
    );

    let settings = AppSettings {
        shortcuts: bindings,
        ..AppSettings::default()
    };
    let text = settings.serialize();
    assert!(
        text.contains("shortcut.open_settings = Ctrl+,\n"),
        "serialized text:\n{text}"
    );
    assert!(
        text.contains("shortcut.reload_tab = Ctrl+R | F5\n"),
        "serialized text:\n{text}"
    );
    assert!(
        text.contains("shortcut.reload_tab_ignore_cache = Ctrl+Shift+R | Ctrl+F5\n"),
        "serialized text:\n{text}"
    );
    assert_eq!(AppSettings::parse(&text), settings);

    // Hand-edited comma-separated multi-shortcuts alongside `Ctrl+,` parse cleanly too,
    // and claiming a default shortcut on another action steals it from the untouched default.
    let hand_edited = "shortcut.open_settings = Ctrl+,, Alt+S\nshortcut.duplicate_tab = Ctrl+T\n";
    let parsed_hand = AppSettings::parse(hand_edited);
    assert_eq!(
        parsed_hand
            .shortcuts
            .shortcuts_for(ShortcutAction::OpenSettings),
        &["ctrl+,".to_string(), "alt+s".to_string()]
    );
    assert_eq!(
        parsed_hand
            .shortcuts
            .shortcuts_for(ShortcutAction::DuplicateTab),
        &["ctrl+t".to_string()]
    );
    assert!(
        parsed_hand
            .shortcuts
            .shortcuts_for(ShortcutAction::NewTab)
            .is_empty(),
        "explicitly claiming Ctrl+T in settings.cfg must unbind it from untouched NewTab default"
    );
}

#[test]
fn shortcut_actions_group_cleanly_into_tabs_pages_navigation_and_window() {
    use crate::shortcuts::ShortcutGroup;

    let in_group = |group: ShortcutGroup| -> Vec<ShortcutAction> {
        ShortcutAction::ALL
            .iter()
            .copied()
            .filter(|a| a.group() == group)
            .collect()
    };

    assert_eq!(
        in_group(ShortcutGroup::Tabs),
        vec![
            ShortcutAction::NewTab,
            ShortcutAction::NewTabLeft,
            ShortcutAction::NewTabRight,
            ShortcutAction::CloseTab,
            ShortcutAction::ReopenClosedTab,
            ShortcutAction::NextTab,
            ShortcutAction::PreviousTab,
            ShortcutAction::MoveTabLeft,
            ShortcutAction::MoveTabRight,
            ShortcutAction::MoveTabToBeginning,
            ShortcutAction::MoveTabToEnd,
            ShortcutAction::MoveTabToNewWindow,
            ShortcutAction::MuteTab,
            ShortcutAction::PinTab,
            ShortcutAction::DuplicateTab,
            ShortcutAction::CopyTabAddress,
            ShortcutAction::UnloadTab,
            ShortcutAction::UnloadOtherTabs,
            ShortcutAction::CloseOtherTabs,
            ShortcutAction::CloseTabsToRight,
        ]
    );
    assert_eq!(
        in_group(ShortcutGroup::Pages),
        vec![
            ShortcutAction::ReloadTab,
            ShortcutAction::ReloadTabIgnoreCache,
            ShortcutAction::FindInPage,
            ShortcutAction::FindNext,
            ShortcutAction::FindPrevious,
            ShortcutAction::BookmarkPage,
            ShortcutAction::ZoomIn,
            ShortcutAction::ZoomOut,
            ShortcutAction::ResetZoom,
        ]
    );
    assert_eq!(
        in_group(ShortcutGroup::Navigation),
        vec![
            ShortcutAction::GoBack,
            ShortcutAction::GoForward,
            ShortcutAction::FocusAddressBar,
            ShortcutAction::DeleteAddressSuggestion,
            ShortcutAction::OpenFile,
            ShortcutAction::OpenBookmarks,
            ShortcutAction::OpenHistory,
            ShortcutAction::OpenDownloads,
            ShortcutAction::OpenSettings,
        ]
    );
    assert_eq!(
        in_group(ShortcutGroup::Window),
        vec![
            ShortcutAction::ToggleFullscreen,
            ShortcutAction::ToggleBookmarksBar,
            ShortcutAction::ToggleSidePanels,
            ShortcutAction::ToggleLeftSidePanel,
            ShortcutAction::ToggleRightSidePanel,
            ShortcutAction::NewWindow,
            ShortcutAction::NewAnonymousWindow,
            ShortcutAction::CloseWindow,
            ShortcutAction::RestartApp,
            ShortcutAction::ExitApp,
        ]
    );
    let numbered = in_group(ShortcutGroup::NumberedTabs);
    assert_eq!(numbered.len(), 9);
    assert_eq!(numbered[0], ShortcutAction::SelectTab1);
    assert_eq!(numbered[8], ShortcutAction::SelectLastTab);

    // Each group forms one contiguous run in `ShortcutAction::ALL`.
    let group_runs: Vec<ShortcutGroup> =
        ShortcutAction::ALL
            .iter()
            .fold(Vec::new(), |mut acc, action| {
                let g = action.group();
                if acc.last().copied() != Some(g) {
                    acc.push(g);
                }
                acc
            });
    assert_eq!(
        group_runs,
        vec![
            ShortcutGroup::Tabs,
            ShortcutGroup::NumberedTabs,
            ShortcutGroup::Pages,
            ShortcutGroup::Navigation,
            ShortcutGroup::Window,
        ]
    );
}

#[test]
fn shortcut_group_and_zoom_wheel_labels_are_localized() {
    let en = Language::English.strings();
    let ru = Language::Russian.strings();
    assert_eq!(en.settings_shortcuts_group_tabs, "Tabs");
    assert_eq!(en.settings_shortcuts_group_pages, "Pages");
    assert_eq!(en.settings_shortcuts_group_navigation, "Navigation");
    assert_eq!(en.settings_shortcuts_group_window, "Window");
    assert_eq!(en.gesture_page_zoom_wheel_title, "Zoom page");
    assert_eq!(en.gesture_page_zoom_wheel_badge, "Ctrl + Mouse wheel");

    assert_eq!(ru.settings_shortcuts_group_tabs, "Вкладки");
    assert_eq!(ru.settings_shortcuts_group_pages, "Страницы");
    assert_eq!(ru.settings_shortcuts_group_navigation, "Навигация");
    assert_eq!(ru.settings_shortcuts_group_window, "Окно");
    assert_eq!(
        ru.gesture_page_zoom_wheel_title,
        "Изменить масштаб страницы"
    );
    assert_eq!(ru.gesture_page_zoom_wheel_badge, "Ctrl + колесо мыши");
}

#[test]
fn round_trips_panels_and_migrates_legacy_toolbar_layout() {
    let mut settings = AppSettings::default();
    assert_eq!(settings.panels.len(), 3);
    assert_eq!(settings.panels[0].id, "tab-bar");
    assert_eq!(settings.panels[0].edge, PanelEdge::Top);
    assert_eq!(
        settings.panels[0].items,
        ToolbarItem::default_tab_bar_order()
    );
    assert_eq!(settings.panels[1].id, "url-bar");
    assert_eq!(settings.panels[1].items, ToolbarItem::default_order());
    assert_eq!(settings.panels[2].id, "bookmarks-bar");
    assert_eq!(settings.panels[2].items, vec![ToolbarItem::BookmarksBar]);

    settings.panels.push(ChromePanelConfig {
        id: "panel-3".to_string(),
        edge: PanelEdge::Bottom,
        auto_hide: true,
        items: vec![
            ToolbarItem::History,
            ToolbarItem::Separator,
            ToolbarItem::Spacer,
        ],
        width_px: None,
        full_height: false,
    });
    settings.panels.push(ChromePanelConfig {
        id: "panel-4".to_string(),
        edge: PanelEdge::Left,
        auto_hide: true,
        items: vec![ToolbarItem::Separator],
        width_px: Some(280),
        full_height: true,
    });
    let parsed = AppSettings::parse(&settings.serialize());
    assert_eq!(parsed.panels, settings.panels);
    assert_eq!(parsed.panels[4].resolved_width_px(), 280);
    assert!(parsed.panels[4].full_height);
    assert!(parsed.has_full_height_panel_on_edge(PanelEdge::Left));
    assert!(!parsed.has_full_height_panel_on_edge(PanelEdge::Right));

    let partial = AppSettings::parse("url_bar_items = menu, unknown, menu, address_bar\n");
    assert_eq!(partial.panels.len(), 2);
    assert_eq!(
        partial.panels[0].items,
        vec![ToolbarItem::TabStrip, ToolbarItem::WindowControls]
    );
    assert_eq!(
        partial.panels[1].items,
        vec![ToolbarItem::Menu, ToolbarItem::AddressBar]
    );
}

#[test]
fn reconciles_panels_deduplicating_items_allowing_repeatables_and_capping_edge_count() {
    let parsed = AppSettings::parse(
        "panel.0 = top | p1 | fixed | menu, tab_strip, spacer, separator, menu, spacer, separator\n\
         panel.1 = top | p2 | auto_hide | tab_strip, address_bar, spacer, back\n\
         panel.2 = top | p3 | fixed | reload\n\
         panel.3 = top | p4 | fixed | history\n\
         panel.4 = top | p5 | fixed | downloads\n\
         panel.5 = bottom | p6 | auto_hide | downloads, window_controls\n",
    );
    assert_eq!(
        parsed.panel_count_on_edge(PanelEdge::Top),
        MAX_PANELS_PER_EDGE
    );
    assert_eq!(parsed.panel_count_on_edge(PanelEdge::Bottom), 1);
    assert_eq!(
        parsed.panels[0].items,
        vec![
            ToolbarItem::Menu,
            ToolbarItem::TabStrip,
            ToolbarItem::Spacer,
            ToolbarItem::Separator,
            ToolbarItem::Spacer,
            ToolbarItem::Separator,
        ]
    );
    assert_eq!(
        parsed.panels[1].items,
        vec![
            ToolbarItem::AddressBar,
            ToolbarItem::Spacer,
            ToolbarItem::Back,
        ]
    );
    assert!(parsed.panels[1].auto_hide);
    assert_eq!(parsed.panels[4].edge, PanelEdge::Bottom);
    assert_eq!(
        parsed.panels[4].items,
        vec![ToolbarItem::Downloads, ToolbarItem::WindowControls]
    );
}

#[test]
fn flexible_spacer_is_repeatable_round_trips_and_has_distinct_labels() {
    assert!(ToolbarItem::ALL_ITEMS.contains(&ToolbarItem::FlexibleSpacer));
    assert!(ToolbarItem::Spacer.is_repeatable());
    assert!(ToolbarItem::FlexibleSpacer.is_repeatable());
    assert_eq!(ToolbarItem::FlexibleSpacer.config_key(), "flexible_spacer");
    for alias in [
        "flexible_spacer",
        "flexible-spacer",
        "flex_spacer",
        "flex-spacer",
    ] {
        assert_eq!(
            ToolbarItem::from_config_key(alias),
            Some(ToolbarItem::FlexibleSpacer)
        );
    }

    let en = Language::English.strings();
    assert_eq!(en.toolbar_item_spacer, "Fixed spacer");
    assert_eq!(en.toolbar_item_flexible_spacer, "Flexible spacer");
    let ru = Language::Russian.strings();
    assert_eq!(ru.toolbar_item_spacer, "Фиксированный отступ");
    assert_eq!(ru.toolbar_item_flexible_spacer, "Гибкий отступ");

    let parsed = AppSettings::parse(
        "panel.0 = top | url-bar | fixed | back, flexible_spacer, address_bar, spacer, flexible_spacer, menu\n",
    );
    assert_eq!(
        parsed.panels[0].items,
        vec![
            ToolbarItem::Back,
            ToolbarItem::FlexibleSpacer,
            ToolbarItem::AddressBar,
            ToolbarItem::Spacer,
            ToolbarItem::FlexibleSpacer,
            ToolbarItem::Menu,
        ]
    );
    let serialized = parsed.serialize();
    assert!(serialized.contains("flexible_spacer"));
    assert_eq!(AppSettings::parse(&serialized).panels, parsed.panels);
}

#[test]
fn migrates_legacy_tab_bar_order_and_window_controls_side() {
    let migrated = AppSettings::parse(
        "tab_bar_above_url_bar = false\nwindow_controls_side = left\nauto_hide_tabs = true\n",
    );
    assert_eq!(migrated.panels.len(), 2);
    assert_eq!(migrated.panels[0].id, "url-bar");
    assert_eq!(migrated.panels[0].items[0], ToolbarItem::WindowControls);
    assert_eq!(migrated.panels[1].id, "tab-bar");
    assert!(migrated.panels[1].auto_hide);

    let fallback = AppSettings::parse("window_controls_side = center\n");
    assert_eq!(fallback.panels[0].id, "tab-bar");
    assert_eq!(
        fallback.panels[0].items.last().copied(),
        Some(ToolbarItem::WindowControls)
    );
}

#[test]
fn round_trips_history_retention_open_history_shortcut_and_optional_toolbar_button() {
    let defaults = AppSettings::default();
    assert_eq!(defaults.history_retention, HistoryRetention::Forever);
    assert_eq!(
        defaults
            .shortcuts
            .shortcuts_for(ShortcutAction::OpenHistory),
        &["ctrl+h".to_string()]
    );
    assert!(ToolbarItem::ALL_ITEMS.contains(&ToolbarItem::History));
    assert!(!ToolbarItem::DEFAULT_ORDER.contains(&ToolbarItem::History));

    let mut custom = defaults;
    custom.history_retention = HistoryRetention::Weeks2;
    custom.panels[1].items.push(ToolbarItem::History);
    let parsed = AppSettings::parse(&custom.serialize());
    assert_eq!(parsed.history_retention, HistoryRetention::Weeks2);
    assert!(parsed.contains_toolbar_item(ToolbarItem::History));
}

#[test]
fn round_trips_tab_audio_icon_position_and_default_ctrl_m_mute_shortcut() {
    let defaults = AppSettings::default();
    assert_eq!(
        defaults.tab_audio_icon_position,
        TabAudioIconPosition::LeftOfCloseButton
    );
    assert_eq!(
        defaults.shortcuts.shortcuts_for(ShortcutAction::MuteTab),
        &["ctrl+m".to_string()]
    );

    let mut custom = defaults;
    custom.tab_audio_icon_position = TabAudioIconPosition::RightOfSiteIcon;
    let serialized = custom.serialize();
    assert!(serialized.contains("tab_audio_icon_position = right_of_icon"));
    let parsed = AppSettings::parse(&serialized);
    assert_eq!(
        parsed.tab_audio_icon_position,
        TabAudioIconPosition::RightOfSiteIcon
    );
}

#[test]
fn round_trips_menu_button_icon_and_logo_options() {
    let defaults = AppSettings::default();
    assert_eq!(defaults.menu_button_icon, MenuButtonIcon::Bars);
    assert!(!defaults.menu_button_logo_color);
    assert!(defaults.menu_button_logo_chevron);

    let mut custom = defaults;
    custom.menu_button_icon = MenuButtonIcon::Logo;
    custom.menu_button_logo_color = true;
    custom.menu_button_logo_chevron = false;
    let serialized = custom.serialize();
    assert!(serialized.contains("menu_button_icon = logo"));
    assert!(serialized.contains("menu_button_logo_color = true"));
    assert!(serialized.contains("menu_button_logo_chevron = false"));

    let parsed = AppSettings::parse(&serialized);
    assert_eq!(parsed.menu_button_icon, MenuButtonIcon::Logo);
    assert!(parsed.menu_button_logo_color);
    assert!(!parsed.menu_button_logo_chevron);

    let fallback = AppSettings::parse("menu_button_icon = unknown_icon\n");
    assert_eq!(fallback.menu_button_icon, MenuButtonIcon::Bars);
}

#[test]
fn round_trips_link_click_bindings_and_defaults_to_chrome_standard() {
    use crate::{LinkClickBindings, LinkClickGesture, LinkOpenAction};

    let defaults = AppSettings::default();
    assert_eq!(defaults.link_clicks, LinkClickBindings::default());
    assert_eq!(
        defaults
            .link_clicks
            .action_for(LinkClickGesture::MiddleClick),
        Some(LinkOpenAction::BackgroundTab)
    );
    assert_eq!(
        defaults
            .link_clicks
            .action_for(LinkClickGesture::ShiftMiddleClick),
        Some(LinkOpenAction::ForegroundTab)
    );
    assert_eq!(
        defaults.link_clicks.action_for(LinkClickGesture::CtrlClick),
        Some(LinkOpenAction::BackgroundTab)
    );
    assert_eq!(
        defaults
            .link_clicks
            .action_for(LinkClickGesture::ShiftClick),
        Some(LinkOpenAction::NewWindow)
    );
    assert_eq!(
        defaults
            .link_clicks
            .action_for(LinkClickGesture::CtrlShiftClick),
        Some(LinkOpenAction::ForegroundTab)
    );

    let mut custom = defaults;
    assert!(custom.link_clicks.set_action(
        LinkClickGesture::MiddleClick,
        Some(LinkOpenAction::ForegroundTab),
    ));
    assert!(!custom.link_clicks.set_action(
        LinkClickGesture::MiddleClick,
        Some(LinkOpenAction::ForegroundTab),
    ));
    custom.link_clicks.set_action(
        LinkClickGesture::ShiftMiddleClick,
        Some(LinkOpenAction::BackgroundTab),
    );
    custom
        .link_clicks
        .set_action(LinkClickGesture::CtrlClick, Some(LinkOpenAction::NewWindow));
    custom.link_clicks.set_action(
        LinkClickGesture::ShiftClick,
        Some(LinkOpenAction::ForegroundTab),
    );
    custom.link_clicks.set_action(
        LinkClickGesture::CtrlShiftClick,
        Some(LinkOpenAction::NewWindow),
    );

    let serialized = custom.serialize();
    assert!(serialized.contains("link_open.background_tab = shift_middle_click\n"));
    assert!(serialized.contains("link_open.foreground_tab = middle_click | shift_click\n"));
    assert!(serialized.contains("link_open.new_window = ctrl_click | ctrl_shift_click\n"));

    let parsed = AppSettings::parse(&serialized);
    assert_eq!(parsed.link_clicks, custom.link_clicks);

    // Legacy per-gesture config keys still parse cleanly for backwards compatibility.
    let aliases = AppSettings::parse(
        "link_shift_click = active_tab\nlink_ctrl_shift_click = none\nlink_middle_click = invalid_mode\n",
    );
    assert_eq!(
        aliases.link_clicks.action_for(LinkClickGesture::ShiftClick),
        Some(LinkOpenAction::ForegroundTab)
    );
    assert_eq!(
        aliases
            .link_clicks
            .action_for(LinkClickGesture::CtrlShiftClick),
        None
    );
    assert_eq!(
        aliases
            .link_clicks
            .action_for(LinkClickGesture::MiddleClick),
        Some(LinkOpenAction::BackgroundTab)
    );
}

#[test]
fn link_click_bindings_group_by_action_detect_conflicts_support_unbinding_reset_and_round_trip() {
    use crate::{LinkClickBindings, LinkClickGesture, LinkOpenAction};

    let mut bindings = LinkClickBindings::default();
    assert!(bindings.is_all_default());
    assert_eq!(
        bindings.gestures_for(LinkOpenAction::BackgroundTab),
        &[LinkClickGesture::MiddleClick, LinkClickGesture::CtrlClick]
    );
    assert_eq!(
        bindings.gestures_for(LinkOpenAction::ForegroundTab),
        &[
            LinkClickGesture::ShiftMiddleClick,
            LinkClickGesture::CtrlShiftClick
        ]
    );
    assert_eq!(
        bindings.gestures_for(LinkOpenAction::NewWindow),
        &[LinkClickGesture::ShiftClick]
    );

    // Selecting Shift+Click for ForegroundTab without force_steal reports conflict with NewWindow.
    assert_eq!(
        bindings.assign_gesture(
            LinkOpenAction::ForegroundTab,
            Some(0),
            LinkClickGesture::ShiftClick,
            false,
        ),
        Err(LinkOpenAction::NewWindow)
    );
    // Confirming with force_steal steals Shift+Click from NewWindow and replaces slot 0 in place.
    assert_eq!(
        bindings.assign_gesture(
            LinkOpenAction::ForegroundTab,
            Some(0),
            LinkClickGesture::ShiftClick,
            true,
        ),
        Ok(())
    );
    assert_eq!(
        bindings.gestures_for(LinkOpenAction::ForegroundTab),
        &[
            LinkClickGesture::ShiftClick,
            LinkClickGesture::CtrlShiftClick
        ]
    );
    assert_eq!(bindings.gestures_for(LinkOpenAction::NewWindow), []);
    assert_eq!(
        bindings.action_for(LinkClickGesture::ShiftMiddleClick),
        None
    );
    assert!(!bindings.is_action_default(LinkOpenAction::ForegroundTab));
    assert!(!bindings.is_action_default(LinkOpenAction::NewWindow));
    assert!(!bindings.is_all_default());

    // Resetting NewWindow detects that its default (Shift+Click) is currently held by ForegroundTab.
    assert_eq!(
        bindings.reset_action(LinkOpenAction::NewWindow, false),
        Err((LinkClickGesture::ShiftClick, LinkOpenAction::ForegroundTab))
    );
    assert_eq!(
        bindings.reset_action(LinkOpenAction::NewWindow, true),
        Ok(())
    );
    assert!(bindings.is_action_default(LinkOpenAction::NewWindow));
    assert_eq!(
        bindings.gestures_for(LinkOpenAction::ForegroundTab),
        &[LinkClickGesture::CtrlShiftClick]
    );

    // Removing the remaining gesture on ForegroundTab leaves it unbound (`none`) and round-trips.
    assert!(bindings.remove_gesture_at(LinkOpenAction::ForegroundTab, 0));
    assert_eq!(bindings.gestures_for(LinkOpenAction::ForegroundTab), []);
    assert_eq!(bindings.action_for(LinkClickGesture::CtrlShiftClick), None);

    let mut settings = AppSettings {
        link_clicks: bindings,
        ..AppSettings::default()
    };
    let serialized = settings.serialize();
    assert!(serialized.contains("link_open.foreground_tab = none\n"));
    let reparsed = AppSettings::parse(&serialized);
    assert_eq!(reparsed.link_clicks, settings.link_clicks);

    settings.link_clicks.reset_all();
    assert!(settings.link_clicks.is_all_default());
}

#[test]
fn find_in_page_settings_default_parse_aliases_and_round_trip() {
    let defaults = AppSettings::default();
    assert_eq!(defaults.find_bar_position, FindBarPosition::TopRight);
    assert!(!defaults.find_in_page_toggle_on_shortcut);

    assert_eq!(
        FindBarPosition::parse_config_key("top_left"),
        Some(FindBarPosition::TopLeft)
    );
    assert_eq!(
        FindBarPosition::parse_config_key("left"),
        Some(FindBarPosition::TopLeft)
    );
    assert_eq!(
        FindBarPosition::parse_config_key("top-center"),
        Some(FindBarPosition::TopCenter)
    );
    assert_eq!(
        FindBarPosition::parse_config_key("center"),
        Some(FindBarPosition::TopCenter)
    );
    assert_eq!(
        FindBarPosition::parse_config_key("top_right"),
        Some(FindBarPosition::TopRight)
    );
    assert_eq!(FindBarPosition::parse_config_key("bottom"), None);

    let custom = AppSettings {
        find_bar_position: FindBarPosition::TopCenter,
        find_in_page_toggle_on_shortcut: true,
        ..AppSettings::default()
    };
    let serialized = custom.serialize();
    assert!(serialized.contains("find_bar_position = top_center\n"));
    assert!(serialized.contains("find_in_page_toggle_on_shortcut = true\n"));
    let reparsed = AppSettings::parse(&serialized);
    assert_eq!(reparsed.find_bar_position, FindBarPosition::TopCenter);
    assert!(reparsed.find_in_page_toggle_on_shortcut);
}

#[test]
fn bookmarks_bar_settings_default_parse_migration_and_round_trip() {
    let defaults = AppSettings::default();
    assert!(defaults.bookmarks_bar_visible);
    assert!(defaults.hide_bookmarks_bar_when_empty);
    assert_eq!(defaults.bookmarks_bar_folder_id, BookmarkId::ROOT);
    assert_eq!(
        defaults.bookmarks_bar_display,
        BookmarksBarDisplayMode::IconAndTitle
    );
    assert!(defaults.contains_toolbar_item(ToolbarItem::BookmarksBar));
    assert_eq!(defaults.panels.len(), 3);
    assert_eq!(defaults.panels[2].id, "bookmarks-bar");
    assert_eq!(defaults.panels[2].edge, PanelEdge::Top);
    assert_eq!(defaults.panels[2].items, vec![ToolbarItem::BookmarksBar]);

    assert_eq!(
        ToolbarItem::from_config_key("bookmarks_bar"),
        Some(ToolbarItem::BookmarksBar)
    );
    assert_eq!(
        ToolbarItem::from_config_key("bookmarks-bar"),
        Some(ToolbarItem::BookmarksBar)
    );
    assert_eq!(
        BookmarksBarDisplayMode::parse_config_key("icon_only"),
        Some(BookmarksBarDisplayMode::IconOnly)
    );
    assert_eq!(
        BookmarksBarDisplayMode::parse_config_key("icon-and-title"),
        Some(BookmarksBarDisplayMode::IconAndTitle)
    );

    let custom = AppSettings {
        bookmarks_bar_visible: false,
        hide_bookmarks_bar_when_empty: false,
        bookmarks_bar_folder_id: BookmarkId(42),
        bookmarks_bar_display: BookmarksBarDisplayMode::IconOnly,
        ..AppSettings::default()
    };
    let serialized = custom.serialize();
    assert!(serialized.contains("bookmarks_bar_visible = false\n"));
    assert!(serialized.contains("hide_bookmarks_bar_when_empty = false\n"));
    assert!(serialized.contains("bookmarks_bar_folder_id = 42\n"));
    assert!(serialized.contains("bookmarks_bar_display = icon_only\n"));
    let reparsed = AppSettings::parse(&serialized);
    assert!(!reparsed.bookmarks_bar_visible);
    assert!(!reparsed.hide_bookmarks_bar_when_empty);
    assert_eq!(reparsed.bookmarks_bar_folder_id, BookmarkId(42));
    assert_eq!(
        reparsed.bookmarks_bar_display,
        BookmarksBarDisplayMode::IconOnly
    );

    // Existing untouched 2-panel default layout migrates to include bookmarks-bar.
    let legacy_two_panel = AppSettings::parse(
        "panel.0 = top | tab-bar | fixed | tab_strip, window_controls\n\
         panel.1 = top | url-bar | fixed | back, forward, reload, address_bar, downloads, menu, spacer\n",
    );
    assert_eq!(legacy_two_panel.panels.len(), 3);
    assert_eq!(legacy_two_panel.panels[2].id, "bookmarks-bar");
    assert_eq!(
        legacy_two_panel.panels[2].items,
        vec![ToolbarItem::BookmarksBar]
    );

    // If the user explicitly saved bookmarks_bar_visible (i.e. already migrated and removed the
    // widget to the palette), do NOT re-add bookmarks-bar.
    let removed_by_user = AppSettings::parse(
        "bookmarks_bar_visible = true\n\
         panel.0 = top | tab-bar | fixed | tab_strip, window_controls\n\
         panel.1 = top | url-bar | fixed | back, forward, reload, address_bar, downloads, menu, spacer\n",
    );
    assert_eq!(removed_by_user.panels.len(), 2);
    assert!(!removed_by_user.contains_toolbar_item(ToolbarItem::BookmarksBar));
}
