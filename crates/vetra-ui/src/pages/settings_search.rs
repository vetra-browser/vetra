use vetra_core::{
    HistoryRetention, IdleUnloadTimeout, Language, LinkClickGesture, LinkOpenAction,
    PageDialogPosition, SearchEngineCatalog, ShortcutAction, ShortcutBindings, SitePermission,
    SitePermissions, TabAudioIconPosition, format_permission_origin_for_display,
    format_shortcut_display, format_zoom_percent,
};

use super::{
    history_retention_label, idle_unload_timeout_label, page_dialog_position_label,
    shortcut_group_title, tab_audio_icon_position_label,
};

pub fn normalize_settings_search_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_space = true;
    for ch in input.chars().flat_map(char::to_lowercase) {
        let ch = if ch == 'ё' { 'е' } else { ch };
        if ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

pub fn settings_search_matches(query: &str, fields: &[&str]) -> bool {
    let norm_query = normalize_settings_search_text(query);
    if norm_query.is_empty() {
        return true;
    }
    let haystack = fields
        .iter()
        .map(|f| normalize_settings_search_text(f))
        .collect::<Vec<_>>()
        .join(" ");
    norm_query.split(' ').all(|term| haystack.contains(term))
}

const fn link_click_search_aliases(gesture: LinkClickGesture) -> &'static [&'static str] {
    match gesture {
        LinkClickGesture::MiddleClick => &["middle-click", "mmb", "скм", "средний клик", "колесо"],
        LinkClickGesture::ShiftMiddleClick => &[
            "shift+middle-click",
            "shift + middle-click",
            "shift+mmb",
            "shift+скм",
            "shift + скм",
        ],
        LinkClickGesture::CtrlClick => &[
            "ctrl+click",
            "ctrl + click",
            "ctrl+lmb",
            "ctrl+лкм",
            "ctrl + лкм",
        ],
        LinkClickGesture::ShiftClick => &[
            "shift+click",
            "shift + click",
            "shift+lmb",
            "shift+лкм",
            "shift + лкм",
        ],
        LinkClickGesture::CtrlShiftClick => &[
            "ctrl+shift+click",
            "ctrl + shift + click",
            "ctrl+shift+lmb",
            "ctrl+shift+лкм",
            "ctrl + shift + лкм",
        ],
    }
}

pub(crate) struct SettingsSearchMatches {
    pub general_language: bool,
    pub general_animations: bool,
    pub general_system_frame: bool,
    pub general_page_dialog_position: bool,
    pub general_history_retention: bool,
    pub general_file: bool,
    pub search_engine_ids: Vec<String>,
    pub address_bar_history_suggestions: bool,
    pub address_bar_inline_autocomplete: bool,
    pub address_bar_search_suggestions: bool,
    pub address_bar_search_suggestions_anonymous: bool,
    pub tabs_auto_hide: bool,
    pub tabs_min_width: bool,
    pub tabs_max_width: bool,
    pub tabs_audio_icon_position: bool,
    pub tabs_restore_on_startup: bool,
    pub tabs_unload_bg_on_startup: bool,
    pub tabs_defer_bg_media: bool,
    pub tabs_idle_unload: bool,
    pub tabs_auto_load: bool,
    pub shortcut_actions: Vec<ShortcutAction>,
    pub mouse_link_actions: Vec<LinkOpenAction>,
    pub mouse_alt_click: bool,
    pub mouse_close_tab: bool,
    pub mouse_tab_menu: bool,
    pub mouse_tab_drag: bool,
    pub mouse_nav_history: bool,
    pub mouse_bar_double_click: bool,
    pub mouse_bar_drag_move: bool,
    pub mouse_page_zoom_wheel: bool,
    pub mouse_tab_bar_wheel: bool,
    pub builtin_key_escape: bool,
    pub builtin_key_scroll: bool,
    pub sites_show_overrides: bool,
    pub sites_show_default_zoom: bool,
    pub sites_matched_origins: Vec<String>,
    pub sites_matched_defaults: Vec<SitePermission>,
}

impl SettingsSearchMatches {
    pub fn has_general(&self) -> bool {
        self.general_language
            || self.general_animations
            || self.general_system_frame
            || self.general_page_dialog_position
            || self.general_history_retention
            || self.general_file
    }

    pub fn has_search(&self) -> bool {
        !self.search_engine_ids.is_empty()
    }

    pub fn has_address_bar(&self) -> bool {
        self.address_bar_history_suggestions
            || self.address_bar_inline_autocomplete
            || self.address_bar_search_suggestions
            || self.address_bar_search_suggestions_anonymous
    }

    pub fn has_tabs_appearance(&self) -> bool {
        self.tabs_auto_hide
            || self.tabs_min_width
            || self.tabs_max_width
            || self.tabs_audio_icon_position
    }

    pub fn has_tabs_behavior(&self) -> bool {
        self.tabs_restore_on_startup
            || self.tabs_unload_bg_on_startup
            || self.tabs_defer_bg_media
            || self.tabs_idle_unload
            || self.tabs_auto_load
    }

    pub fn has_tabs(&self) -> bool {
        self.has_tabs_appearance() || self.has_tabs_behavior()
    }

    pub fn has_mouse(&self) -> bool {
        !self.mouse_link_actions.is_empty()
            || self.mouse_alt_click
            || self.mouse_close_tab
            || self.mouse_tab_menu
            || self.mouse_tab_drag
            || self.mouse_nav_history
            || self.mouse_bar_double_click
            || self.mouse_bar_drag_move
            || self.mouse_page_zoom_wheel
            || self.mouse_tab_bar_wheel
    }

    pub fn has_builtin_keys(&self) -> bool {
        self.builtin_key_escape || self.builtin_key_scroll
    }

    pub fn has_shortcuts(&self) -> bool {
        !self.shortcut_actions.is_empty() || self.has_mouse() || self.has_builtin_keys()
    }

    pub fn has_sites(&self) -> bool {
        self.sites_show_overrides
            || self.sites_show_default_zoom
            || !self.sites_matched_origins.is_empty()
            || !self.sites_matched_defaults.is_empty()
    }

    pub fn is_empty(&self) -> bool {
        !self.has_general()
            && !self.has_search()
            && !self.has_address_bar()
            && !self.has_tabs()
            && !self.has_shortcuts()
            && !self.has_sites()
    }
}

#[cfg(test)]
pub(super) fn collect_settings_search_matches(
    query: &str,
    language: Language,
    settings_path: &str,
    shortcuts: &ShortcutBindings,
) -> SettingsSearchMatches {
    let default_links = vetra_core::LinkClickBindings::default();
    let default_engines = SearchEngineCatalog::default();
    collect_settings_search_matches_with_links_and_engines(
        query,
        language,
        settings_path,
        shortcuts,
        &default_links,
        &default_engines,
    )
}

#[cfg(test)]
pub(super) fn collect_settings_search_matches_with_links(
    query: &str,
    language: Language,
    settings_path: &str,
    shortcuts: &ShortcutBindings,
    link_clicks: &vetra_core::LinkClickBindings,
) -> SettingsSearchMatches {
    let default_engines = SearchEngineCatalog::default();
    collect_settings_search_matches_with_links_and_engines(
        query,
        language,
        settings_path,
        shortcuts,
        link_clicks,
        &default_engines,
    )
}

pub(crate) fn collect_settings_search_matches_with_links_and_engines(
    query: &str,
    language: Language,
    settings_path: &str,
    shortcuts: &ShortcutBindings,
    link_clicks: &vetra_core::LinkClickBindings,
    search_engines: &SearchEngineCatalog,
) -> SettingsSearchMatches {
    let default_perms = SitePermissions::default();
    collect_settings_search_matches_full(
        query,
        language,
        settings_path,
        shortcuts,
        link_clicks,
        search_engines,
        &default_perms,
    )
}

const fn site_permission_search_aliases(perm: SitePermission) -> &'static [&'static str] {
    match perm {
        SitePermission::Geolocation => &["location", "gps", "geo", "местоположение", "гео"],
        SitePermission::Camera => &["webcam", "video", "вебкамера", "видео"],
        SitePermission::Microphone => &["mic", "audio", "микрофон", "голос"],
        SitePermission::Notifications => &["push", "alerts", "пуши", "оповещения"],
        SitePermission::Clipboard => &["copy", "paste", "буфер", "копирование"],
        SitePermission::ScreenCapture => &["screen", "share", "экран", "демонстрация"],
        SitePermission::Bluetooth => &["bt", "блютуз"],
        SitePermission::Usb => &["usb", "юсб"],
        SitePermission::Serial => &["com", "uart", "serial", "порт"],
        SitePermission::Hid => &["gamepad", "hid", "геймпад", "джойстик"],
        SitePermission::Midi => &["midi", "миди"],
        SitePermission::FileSystemAccess => &["files", "disk", "файлы"],
        SitePermission::Sound => &["audio", "mute", "звук"],
        SitePermission::Autoplay => &["video", "media", "автозапуск", "автовоспроизведение"],
        SitePermission::Popups => &["popup", "redirect", "попап", "всплывающие"],
        SitePermission::AutomaticDownloads => &["downloads", "загрузки", "скачивание"],
        SitePermission::AutoPictureInPicture => &["pip", "картинка в картинке"],
        SitePermission::AutomaticFullscreen => &["fullscreen", "полный экран"],
        SitePermission::WindowManagement => &["windows", "monitors", "окна", "мониторы"],
        SitePermission::ProtectedMedia => &["drm", "widevine", "защищенный"],
        SitePermission::Cookies => &["cookie", "куки"],
        SitePermission::StorageAccess => &["third-party", "embed", "сторонние"],
        SitePermission::InsecureContent => &["http", "mixed", "незащищенный"],
        SitePermission::LocalNetwork => &["lan", "private network", "локальная сеть"],
        SitePermission::LoopbackNetwork => &["localhost", "127.0.0.1", "устройство"],
        SitePermission::BackgroundSync => &["sync", "фоновая"],
        SitePermission::PaymentHandler => &["pay", "оплата", "платежи"],
        SitePermission::ThirdPartySignIn => &["fedcm", "oauth", "логин", "вход"],
        SitePermission::AutoVerify => &["captcha", "антибот", "проверка"],
        SitePermission::Images => &["img", "pictures", "картинки", "изображения"],
        SitePermission::JavaScript => &["js", "scripts", "скрипты"],
        SitePermission::JavaScriptOptimizer => &["jit", "v8", "js", "оптимизатор"],
        SitePermission::LocalFonts => &["fonts", "шрифты"],
        SitePermission::Sensors => &["gyroscope", "accelerometer", "датчики"],
        SitePermission::IdleDetection => &["idle", "активность"],
        SitePermission::PointerLock => &["mouse", "cursor", "мышь", "курсор"],
        SitePermission::KeyboardLock => &["keyboard", "клавиатура"],
        SitePermission::CapturedSurfaceControl => &["tabs", "вкладки"],
        SitePermission::VrSession => &["vr", "виртуальная"],
        SitePermission::ArSession => &["ar", "дополненная"],
    }
}

pub(crate) fn collect_settings_search_matches_full(
    query: &str,
    language: Language,
    settings_path: &str,
    shortcuts: &ShortcutBindings,
    link_clicks: &vetra_core::LinkClickBindings,
    search_engines: &SearchEngineCatalog,
    site_permissions: &SitePermissions,
) -> SettingsSearchMatches {
    let s = language.strings();
    let sites_title = s.settings_section_sites;
    let sites_matched_origins: Vec<String> = site_permissions
        .all_site_origins()
        .into_iter()
        .filter(|origin| {
            let display = format_permission_origin_for_display(origin);
            let perm_labels: Vec<&str> = site_permissions
                .sites
                .get(origin)
                .map(|perms| perms.keys().map(|p| p.label(language)).collect())
                .unwrap_or_default();
            let perm_joined = perm_labels.join(" ");
            let zoom_tokens = if let Some(z) = site_permissions.site_zoom_override(origin) {
                format!(
                    "{} {} zoom scale масштаб",
                    s.sites_page_zoom_label,
                    format_zoom_percent(z)
                )
            } else {
                String::new()
            };
            settings_search_matches(
                query,
                &[
                    sites_title,
                    s.sites_permissions_heading,
                    origin.as_str(),
                    display.as_str(),
                    perm_joined.as_str(),
                    zoom_tokens.as_str(),
                ],
            )
        })
        .collect();
    let sites_show_default_zoom = settings_search_matches(
        query,
        &[
            sites_title,
            s.sites_default_permissions_heading,
            s.sites_default_zoom_title,
            s.sites_default_zoom_description,
            s.sites_page_zoom_label,
            &format_zoom_percent(site_permissions.default_zoom()),
            "zoom",
            "scale",
            "масштаб",
            "лупа",
        ],
    );
    let sites_matched_defaults: Vec<SitePermission> = SitePermission::ALL
        .iter()
        .copied()
        .filter(|&perm| {
            let mut fields = vec![
                sites_title,
                s.sites_default_permissions_heading,
                s.sites_default_permissions_hint,
                perm.group().title(language),
                perm.label(language),
                perm.config_key(),
            ];
            fields.extend_from_slice(site_permission_search_aliases(perm));
            settings_search_matches(query, &fields)
        })
        .collect();
    let sites_show_overrides = !sites_matched_origins.is_empty()
        || settings_search_matches(
            query,
            &[
                sites_title,
                s.sites_permissions_heading,
                s.sites_permissions_empty,
            ],
        );
    let general_title = s.settings_section_general;
    let address_bar_title = s.settings_section_address_bar;
    let tabs_title = s.settings_section_tabs;
    let shortcuts_title = s.settings_section_shortcuts;

    let mut shortcut_actions = Vec::new();
    for &action in ShortcutAction::ALL {
        let group_title = shortcut_group_title(action.group(), s);
        let action_title = action.title(language);
        let mut fields: Vec<String> = vec![
            shortcuts_title.to_string(),
            group_title.to_string(),
            action_title.to_string(),
        ];
        for raw in shortcuts.shortcuts_for(action) {
            fields.push(raw.clone());
            if let Some(display) = format_shortcut_display(raw) {
                fields.push(display);
            }
        }
        let field_refs: Vec<&str> = fields.iter().map(String::as_str).collect();
        if settings_search_matches(query, &field_refs) {
            shortcut_actions.push(action);
        }
    }

    let mut mouse_link_actions = Vec::new();
    for &action in LinkOpenAction::ALL {
        let mut fields = vec![
            shortcuts_title,
            s.settings_shortcuts_group_mouse,
            action.title(language),
        ];
        for &gesture in link_clicks.gestures_for(action) {
            fields.push(gesture.display_label(language));
            fields.push(gesture.short_key());
            fields.extend_from_slice(link_click_search_aliases(gesture));
        }
        if settings_search_matches(query, &fields) {
            mouse_link_actions.push(action);
        }
    }

    SettingsSearchMatches {
        general_language: settings_search_matches(
            query,
            &[
                general_title,
                s.settings_language_title,
                s.settings_language_description,
                language.autonym(),
            ],
        ),
        general_animations: settings_search_matches(
            query,
            &[
                general_title,
                s.settings_animations_title,
                s.settings_animations_description,
            ],
        ),
        general_system_frame: settings_search_matches(
            query,
            &[
                general_title,
                s.settings_system_window_frame_title,
                s.settings_system_window_frame_description,
            ],
        ),
        general_page_dialog_position: {
            let mut fields = vec![
                general_title,
                s.settings_page_dialog_position_title,
                s.settings_page_dialog_position_description,
                "alert",
                "confirm",
                "prompt",
                "js dialog",
                "диалог",
                "всплывающ",
            ];
            for pos in PageDialogPosition::ALL {
                fields.push(page_dialog_position_label(pos, language));
            }
            settings_search_matches(query, &fields)
        },
        general_history_retention: {
            let mut fields = vec![
                general_title,
                s.settings_history_retention_title,
                s.settings_history_retention_description,
            ];
            for r in HistoryRetention::ALL {
                fields.push(history_retention_label(r, language));
            }
            settings_search_matches(query, &fields)
        },
        general_file: settings_search_matches(
            query,
            &[general_title, s.settings_file_label, settings_path],
        ),
        search_engine_ids: {
            let generic_search_match = settings_search_matches(
                query,
                &[
                    s.settings_section_search,
                    s.settings_search_engine_title,
                    s.settings_search_engine_description,
                    s.settings_search_engine_default_badge,
                    s.settings_search_engine_set_default,
                    s.settings_search_engine_add,
                    s.settings_search_engine_restore_defaults,
                    s.settings_search_engine_keyword_label,
                    s.settings_search_engine_url_label,
                    "search engine",
                    "default search",
                    "keyword",
                    "%s",
                    "поисковик",
                    "поисковая система",
                    "короткое слово",
                ],
            );
            if generic_search_match {
                search_engines
                    .entries()
                    .iter()
                    .map(|e| e.id.clone())
                    .collect()
            } else {
                let mut matched = Vec::new();
                for entry in search_engines.entries() {
                    let host = entry.host_label();
                    let disp_cur = entry.display_name(language);
                    let disp_en = entry.display_name(Language::English);
                    let mut fields: Vec<&str> = vec![
                        s.settings_section_search,
                        s.settings_search_engine_title,
                        disp_cur,
                        disp_en,
                        entry.name.as_str(),
                        entry.id.as_str(),
                        entry.keyword.as_str(),
                        host.as_str(),
                        entry.url_template.as_str(),
                    ];
                    if entry.id == "duckduckgo" {
                        fields.push("ddg");
                    } else if entry.id == "yandex" {
                        fields.push("ya");
                        fields.push("яндекс");
                    }
                    if settings_search_matches(query, &fields) {
                        matched.push(entry.id.clone());
                    }
                }
                matched
            }
        },
        address_bar_history_suggestions: settings_search_matches(
            query,
            &[
                address_bar_title,
                s.settings_address_bar_history_suggestions_title,
                s.settings_address_bar_history_suggestions_description,
                "autocomplete",
                "suggestions",
                "dropdown",
                "url",
                "history",
                "автодополнение",
                "подсказки",
                "выпадающий список",
                "история",
            ],
        ),
        address_bar_inline_autocomplete: settings_search_matches(
            query,
            &[
                address_bar_title,
                s.settings_address_bar_inline_autocomplete_title,
                s.settings_address_bar_inline_autocomplete_description,
                "inline",
                "autocomplete",
                "autofill",
                "автоподстановка",
                "автодополнение",
            ],
        ),
        address_bar_search_suggestions: settings_search_matches(
            query,
            &[
                address_bar_title,
                s.settings_address_bar_search_suggestions_title,
                s.settings_address_bar_search_suggestions_description,
                "search",
                "suggestions",
                "autocomplete",
                "dropdown",
                "поиск",
                "поисковые",
                "подсказки",
                "автодополнение",
                "выпадающий список",
            ],
        ),
        address_bar_search_suggestions_anonymous: settings_search_matches(
            query,
            &[
                address_bar_title,
                s.settings_address_bar_search_suggestions_anonymous_title,
                s.settings_address_bar_search_suggestions_anonymous_description,
                "search",
                "suggestions",
                "autocomplete",
                "anonymous",
                "private",
                "incognito",
                "поиск",
                "подсказки",
                "автодополнение",
                "анонимный",
                "инкогнито",
                "приватный",
            ],
        ),
        tabs_auto_hide: settings_search_matches(
            query,
            &[
                tabs_title,
                s.settings_tabs_group_appearance,
                s.settings_auto_hide_tabs_title,
                s.settings_auto_hide_tabs_description,
            ],
        ),
        tabs_min_width: settings_search_matches(
            query,
            &[
                tabs_title,
                s.settings_tabs_group_appearance,
                s.settings_tab_min_width_title,
                s.settings_tab_min_width_description,
                s.settings_tab_min_width_auto,
            ],
        ),
        tabs_max_width: settings_search_matches(
            query,
            &[
                tabs_title,
                s.settings_tabs_group_appearance,
                s.settings_tab_max_width_title,
                s.settings_tab_max_width_description,
            ],
        ),
        tabs_audio_icon_position: {
            let mut fields = vec![
                tabs_title,
                s.settings_tabs_group_appearance,
                s.settings_tab_audio_icon_position_title,
                s.settings_tab_audio_icon_position_description,
            ];
            for pos in TabAudioIconPosition::ALL {
                fields.push(tab_audio_icon_position_label(pos, language));
            }
            settings_search_matches(query, &fields)
        },
        tabs_restore_on_startup: settings_search_matches(
            query,
            &[
                tabs_title,
                s.settings_tabs_group_behavior,
                s.settings_restore_tabs_title,
                s.settings_restore_tabs_description,
            ],
        ),
        tabs_unload_bg_on_startup: settings_search_matches(
            query,
            &[
                tabs_title,
                s.settings_tabs_group_behavior,
                s.settings_unload_bg_tabs_on_startup_title,
                s.settings_unload_bg_tabs_on_startup_description,
            ],
        ),
        tabs_defer_bg_media: settings_search_matches(
            query,
            &[
                tabs_title,
                s.settings_tabs_group_behavior,
                s.settings_defer_bg_tab_media_title,
                s.settings_defer_bg_tab_media_description,
            ],
        ),
        tabs_idle_unload: {
            let mut fields = vec![
                tabs_title,
                s.settings_tabs_group_behavior,
                s.settings_idle_unload_title,
                s.settings_idle_unload_description,
            ];
            for t in IdleUnloadTimeout::ALL {
                fields.push(idle_unload_timeout_label(t, language));
            }
            settings_search_matches(query, &fields)
        },
        tabs_auto_load: settings_search_matches(
            query,
            &[
                tabs_title,
                s.settings_tabs_group_behavior,
                s.settings_auto_load_unloaded_tabs_title,
                s.settings_auto_load_unloaded_tabs_description,
            ],
        ),
        shortcut_actions,
        mouse_link_actions,
        mouse_alt_click: settings_search_matches(
            query,
            &[
                shortcuts_title,
                s.settings_shortcuts_group_mouse,
                s.settings_alt_click_toggle_tab_load_title,
                s.settings_alt_click_toggle_tab_load_description,
            ],
        ),
        mouse_close_tab: settings_search_matches(
            query,
            &[
                shortcuts_title,
                s.settings_shortcuts_group_mouse,
                s.gesture_close_tab_title,
                s.gesture_close_tab_badge,
            ],
        ),
        mouse_tab_menu: settings_search_matches(
            query,
            &[
                shortcuts_title,
                s.settings_shortcuts_group_mouse,
                s.gesture_tab_menu_title,
                s.gesture_tab_menu_badge,
            ],
        ),
        mouse_tab_drag: settings_search_matches(
            query,
            &[
                shortcuts_title,
                s.settings_shortcuts_group_mouse,
                s.gesture_tab_drag_title,
                s.gesture_tab_drag_badge,
            ],
        ),
        mouse_nav_history: settings_search_matches(
            query,
            &[
                shortcuts_title,
                s.settings_shortcuts_group_mouse,
                s.gesture_nav_history_title,
                s.gesture_nav_history_badge,
            ],
        ),
        mouse_bar_double_click: settings_search_matches(
            query,
            &[
                shortcuts_title,
                s.settings_shortcuts_group_mouse,
                s.gesture_bar_double_click_title,
                s.gesture_bar_double_click_badge,
            ],
        ),
        mouse_bar_drag_move: settings_search_matches(
            query,
            &[
                shortcuts_title,
                s.settings_shortcuts_group_mouse,
                s.gesture_bar_drag_move_title,
                s.gesture_bar_drag_move_badge,
            ],
        ),
        mouse_page_zoom_wheel: settings_search_matches(
            query,
            &[
                shortcuts_title,
                s.settings_shortcuts_group_mouse,
                s.gesture_page_zoom_wheel_title,
                s.gesture_page_zoom_wheel_badge,
                "zoom",
                "scale",
                "wheel",
                "масштаб",
                "колесо",
                "лупа",
            ],
        ),
        mouse_tab_bar_wheel: settings_search_matches(
            query,
            &[
                shortcuts_title,
                s.settings_shortcuts_group_mouse,
                s.gesture_tab_bar_wheel_title,
                s.gesture_tab_bar_wheel_badge,
            ],
        ),
        builtin_key_escape: settings_search_matches(
            query,
            &[
                shortcuts_title,
                s.settings_shortcuts_group_builtin_keys,
                s.builtin_key_escape_title,
                s.builtin_key_escape_badge,
            ],
        ),
        builtin_key_scroll: settings_search_matches(
            query,
            &[
                shortcuts_title,
                s.settings_shortcuts_group_builtin_keys,
                s.builtin_key_scroll_title,
                s.builtin_key_scroll_badge,
            ],
        ),
        sites_show_overrides,
        sites_show_default_zoom,
        sites_matched_origins,
        sites_matched_defaults,
    }
}
