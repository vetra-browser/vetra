use vetra_core::{
    CloseTabActivation, FindBarPosition, HistoryRetention, IdleUnloadTimeout, Language,
    LinkClickGesture, LinkOpenAction, SearchEngineCatalog, ShortcutAction, ShortcutBindings,
    SitePermission, SitePermissions, format_permission_origin_for_display, format_shortcut_display,
    format_zoom_percent,
};

use super::{
    close_tab_activation_label, find_bar_position_label, history_retention_label,
    idle_unload_timeout_label, shortcut_group_title,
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

#[expect(
    clippy::struct_excessive_bools,
    reason = "flat per-setting search-match visibility flags"
)]
#[derive(Default)]
pub(crate) struct SettingsSearchMatches {
    pub general_language: bool,
    pub general_animations: bool,
    pub general_system_frame: bool,
    pub general_history_retention: bool,
    pub general_downloads_folder: bool,
    pub general_downloads_ask: bool,
    pub general_file: bool,
    pub search_engine_ids: Vec<String>,
    pub search_find_bar_position: bool,
    pub search_find_toggle_on_shortcut: bool,
    pub address_bar_history_suggestions: bool,
    pub address_bar_bookmark_suggestions: bool,
    pub address_bar_inline_autocomplete: bool,
    pub address_bar_search_suggestions: bool,
    pub address_bar_search_suggestions_anonymous: bool,
    pub address_bar_url_parts: [bool; 6],
    pub tabs_restore_on_startup: bool,
    pub tabs_unload_bg_on_startup: bool,
    pub tabs_defer_bg_media: bool,
    pub tabs_idle_unload: bool,
    pub tabs_auto_load: bool,
    pub tabs_prefer_related_on_close: bool,
    pub tabs_close_tab_activation: bool,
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
            || self.general_history_retention
            || self.general_downloads_folder
            || self.general_downloads_ask
            || self.general_file
    }

    pub fn has_search(&self) -> bool {
        !self.search_engine_ids.is_empty()
            || self.search_find_bar_position
            || self.search_find_toggle_on_shortcut
    }

    pub fn has_address_bar(&self) -> bool {
        self.address_bar_history_suggestions
            || self.address_bar_bookmark_suggestions
            || self.address_bar_inline_autocomplete
            || self.address_bar_search_suggestions
            || self.address_bar_search_suggestions_anonymous
            || self.address_bar_url_parts.iter().any(|&v| v)
    }

    pub fn has_tabs(&self) -> bool {
        self.tabs_restore_on_startup
            || self.tabs_unload_bg_on_startup
            || self.tabs_defer_bg_media
            || self.tabs_idle_unload
            || self.tabs_auto_load
            || self.tabs_prefer_related_on_close
            || self.tabs_close_tab_activation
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

struct SettingsSearchMatcher<'a> {
    query: &'a str,
    language: Language,
    s: &'static vetra_core::UiStrings,
}

impl SettingsSearchMatcher<'_> {
    fn matches(&self, fields: &[&str]) -> bool {
        settings_search_matches(self.query, fields)
    }

    fn fill_sites(&self, out: &mut SettingsSearchMatches, site_permissions: &SitePermissions) {
        let s = self.s;
        let sites_title = s.settings_section_sites;
        out.sites_matched_origins = site_permissions
            .all_site_origins()
            .into_iter()
            .filter(|origin| {
                let display = format_permission_origin_for_display(origin);
                let perm_labels: Vec<&str> = site_permissions
                    .sites
                    .get(origin)
                    .map_or_default(|perms| perms.keys().map(|p| p.label(self.language)).collect());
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
                self.matches(&[
                    sites_title,
                    s.sites_permissions_heading,
                    origin.as_str(),
                    display.as_str(),
                    perm_joined.as_str(),
                    zoom_tokens.as_str(),
                ])
            })
            .collect();
        out.sites_show_default_zoom = self.matches(&[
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
        ]);
        out.sites_matched_defaults = SitePermission::ALL
            .iter()
            .copied()
            .filter(|&perm| {
                let mut fields = vec![
                    sites_title,
                    s.sites_default_permissions_heading,
                    s.sites_default_permissions_hint,
                    perm.group().title(self.language),
                    perm.label(self.language),
                    perm.config_key(),
                ];
                fields.extend_from_slice(site_permission_search_aliases(perm));
                self.matches(&fields)
            })
            .collect();
        out.sites_show_overrides = !out.sites_matched_origins.is_empty()
            || self.matches(&[
                sites_title,
                s.sites_permissions_heading,
                s.sites_permissions_empty,
            ]);
    }

    fn fill_general(&self, out: &mut SettingsSearchMatches, settings_path: &str) {
        let s = self.s;
        let title = s.settings_section_general;
        out.general_language = self.matches(&[
            title,
            s.settings_language_title,
            s.settings_language_description,
            self.language.autonym(),
        ]);
        out.general_animations = self.matches(&[
            title,
            s.settings_animations_title,
            s.settings_animations_description,
        ]);
        out.general_system_frame = self.matches(&[
            title,
            s.settings_system_window_frame_title,
            s.settings_system_window_frame_description,
        ]);
        let mut retention_fields = vec![
            title,
            s.settings_history_retention_title,
            s.settings_history_retention_description,
        ];
        for r in HistoryRetention::ALL {
            retention_fields.push(history_retention_label(r, self.language));
        }
        out.general_history_retention = self.matches(&retention_fields);
        out.general_downloads_folder = self.matches(&[
            title,
            s.settings_downloads_header,
            s.settings_downloads_folder,
            s.settings_downloads_folder_desc,
            s.settings_downloads_folder_choose,
        ]);
        out.general_downloads_ask = self.matches(&[
            title,
            s.settings_downloads_header,
            s.settings_downloads_ask_where_to_save,
            s.settings_downloads_ask_where_to_save_desc,
        ]);
        out.general_file = self.matches(&[title, s.settings_file_label, settings_path]);
    }

    fn fill_search_engines(
        &self,
        out: &mut SettingsSearchMatches,
        search_engines: &SearchEngineCatalog,
    ) {
        let s = self.s;
        let generic_search_match = self.matches(&[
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
        ]);
        if generic_search_match {
            out.search_engine_ids = search_engines
                .entries()
                .iter()
                .map(|e| e.id.clone())
                .collect();
            return;
        }
        for entry in search_engines.entries() {
            let host = entry.host_label();
            let disp_cur = entry.display_name(self.language);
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
            if self.matches(&fields) {
                out.search_engine_ids.push(entry.id.clone());
            }
        }
    }

    fn fill_find_in_page(&self, out: &mut SettingsSearchMatches) {
        let s = self.s;
        let title = s.settings_section_search;
        let group = s.settings_find_in_page_group;
        let mut position_fields = vec![
            title,
            group,
            s.settings_find_bar_position_title,
            s.settings_find_bar_position_description,
            "ctrl+f",
            "find",
            "position",
            "popup",
            "left",
            "center",
            "right",
            "поиск по странице",
            "панель поиска",
            "попап",
            "расположение",
            "слева",
            "по центру",
            "справа",
        ];
        for pos in FindBarPosition::ALL {
            position_fields.push(find_bar_position_label(pos, self.language));
        }
        out.search_find_bar_position = self.matches(&position_fields);
        out.search_find_toggle_on_shortcut = self.matches(&[
            title,
            group,
            s.settings_find_toggle_on_shortcut_title,
            s.settings_find_toggle_on_shortcut_description,
            "ctrl+f",
            "find",
            "toggle",
            "close",
            "hide",
            "shortcut",
            "поиск по странице",
            "панель поиска",
            "закрывать",
            "скрывать",
            "повторно",
            "сочетание",
        ]);
    }

    fn fill_address_bar(&self, out: &mut SettingsSearchMatches) {
        let s = self.s;
        let title = s.settings_section_address_bar;
        out.address_bar_history_suggestions = self.matches(&[
            title,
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
        ]);
        out.address_bar_bookmark_suggestions = self.matches(&[
            title,
            s.settings_address_bar_bookmark_suggestions_title,
            s.settings_address_bar_bookmark_suggestions_description,
            "autocomplete",
            "suggestions",
            "dropdown",
            "url",
            "bookmark",
            "bookmarks",
            "автодополнение",
            "подсказки",
            "выпадающий список",
            "закладка",
            "закладки",
        ]);
        out.address_bar_inline_autocomplete = self.matches(&[
            title,
            s.settings_address_bar_inline_autocomplete_title,
            s.settings_address_bar_inline_autocomplete_description,
            "inline",
            "autocomplete",
            "autofill",
            "автоподстановка",
            "автодополнение",
        ]);
        out.address_bar_search_suggestions = self.matches(&[
            title,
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
        ]);
        out.address_bar_search_suggestions_anonymous = self.matches(&[
            title,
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
        ]);
        self.fill_address_bar_url_parts(out);
    }

    fn fill_address_bar_url_parts(&self, out: &mut SettingsSearchMatches) {
        let s = self.language.strings();
        let title = s.settings_section_address_bar;
        let group = s.settings_address_bar_url_parts_group;
        let part_keywords: [&[&str]; 6] = [
            &[
                title,
                group,
                s.settings_url_part_scheme_title,
                "protocol",
                "scheme",
                "https",
                "http",
                "протокол",
                "схема",
                "приглушать",
                "скрывать",
            ],
            &[
                title,
                group,
                s.settings_url_part_www_title,
                "www",
                "prefix",
                "префикс",
                "приглушать",
                "скрывать",
            ],
            &[
                title,
                group,
                s.settings_url_part_port_title,
                "port",
                "порт",
                "приглушать",
                "скрывать",
            ],
            &[
                title,
                group,
                s.settings_url_part_path_title,
                "path",
                "путь",
                "приглушать",
                "скрывать",
            ],
            &[
                title,
                group,
                s.settings_url_part_query_title,
                "query",
                "parameters",
                "params",
                "параметры",
                "запрос",
                "приглушать",
                "скрывать",
            ],
            &[
                title,
                group,
                s.settings_url_part_fragment_title,
                "fragment",
                "hash",
                "anchor",
                "якорь",
                "хэш",
                "приглушать",
                "скрывать",
            ],
        ];
        for (slot, keywords) in out.address_bar_url_parts.iter_mut().zip(part_keywords) {
            *slot = self.matches(keywords);
        }
    }

    fn fill_tabs(&self, out: &mut SettingsSearchMatches) {
        let s = self.s;
        let title = s.settings_section_tabs;
        out.tabs_restore_on_startup = self.matches(&[
            title,
            s.settings_restore_tabs_title,
            s.settings_restore_tabs_description,
        ]);
        out.tabs_unload_bg_on_startup = self.matches(&[
            title,
            s.settings_unload_bg_tabs_on_startup_title,
            s.settings_unload_bg_tabs_on_startup_description,
        ]);
        out.tabs_defer_bg_media = self.matches(&[
            title,
            s.settings_defer_bg_tab_media_title,
            s.settings_defer_bg_tab_media_description,
        ]);
        let mut idle_fields = vec![
            title,
            s.settings_idle_unload_title,
            s.settings_idle_unload_description,
        ];
        for t in IdleUnloadTimeout::ALL {
            idle_fields.push(idle_unload_timeout_label(t, self.language));
        }
        out.tabs_idle_unload = self.matches(&idle_fields);
        out.tabs_auto_load = self.matches(&[
            title,
            s.settings_auto_load_unloaded_tabs_title,
            s.settings_auto_load_unloaded_tabs_description,
        ]);
        out.tabs_prefer_related_on_close = self.matches(&[
            title,
            s.settings_prefer_related_tab_on_close_title,
            s.settings_prefer_related_tab_on_close_description,
        ]);
        let mut close_activation_fields = vec![
            title,
            s.settings_close_tab_activation_title,
            s.settings_close_tab_activation_description,
        ];
        for mode in CloseTabActivation::ALL {
            close_activation_fields.push(close_tab_activation_label(mode, self.language));
        }
        out.tabs_close_tab_activation = self.matches(&close_activation_fields);
    }

    fn fill_shortcuts_and_mouse(
        &self,
        out: &mut SettingsSearchMatches,
        shortcuts: &ShortcutBindings,
        link_clicks: &vetra_core::LinkClickBindings,
    ) {
        let s = self.s;
        let title = s.settings_section_shortcuts;
        for &action in ShortcutAction::ALL {
            let mut fields: Vec<String> = vec![
                title.to_string(),
                shortcut_group_title(action.group(), s).to_string(),
                action.title(self.language).to_string(),
            ];
            for raw in shortcuts.shortcuts_for(action) {
                fields.push(raw.clone());
                if let Some(display) = format_shortcut_display(raw) {
                    fields.push(display);
                }
            }
            let field_refs: Vec<&str> = fields.iter().map(String::as_str).collect();
            if self.matches(&field_refs) {
                out.shortcut_actions.push(action);
            }
        }
        for &action in LinkOpenAction::ALL {
            let mut fields = vec![
                title,
                s.settings_shortcuts_group_mouse,
                action.title(self.language),
            ];
            for &gesture in link_clicks.gestures_for(action) {
                fields.push(gesture.display_label(self.language));
                fields.push(gesture.short_key());
                fields.extend_from_slice(link_click_search_aliases(gesture));
            }
            if self.matches(&fields) {
                out.mouse_link_actions.push(action);
            }
        }
        self.fill_mouse_and_builtin_gestures(out);
    }

    fn fill_mouse_and_builtin_gestures(&self, out: &mut SettingsSearchMatches) {
        let s = self.s;
        let title = s.settings_section_shortcuts;
        let mouse = s.settings_shortcuts_group_mouse;
        let keys = s.settings_shortcuts_group_builtin_keys;
        out.mouse_alt_click = self.matches(&[
            title,
            mouse,
            s.settings_alt_click_toggle_tab_load_title,
            s.settings_alt_click_toggle_tab_load_description,
        ]);
        out.mouse_close_tab = self.matches(&[
            title,
            mouse,
            s.gesture_close_tab_title,
            s.gesture_close_tab_badge,
        ]);
        out.mouse_tab_menu = self.matches(&[
            title,
            mouse,
            s.gesture_tab_menu_title,
            s.gesture_tab_menu_badge,
        ]);
        out.mouse_tab_drag = self.matches(&[
            title,
            mouse,
            s.gesture_tab_drag_title,
            s.gesture_tab_drag_badge,
        ]);
        out.mouse_nav_history = self.matches(&[
            title,
            mouse,
            s.gesture_nav_history_title,
            s.gesture_nav_history_badge,
        ]);
        out.mouse_bar_double_click = self.matches(&[
            title,
            mouse,
            s.gesture_bar_double_click_title,
            s.gesture_bar_double_click_badge,
        ]);
        out.mouse_bar_drag_move = self.matches(&[
            title,
            mouse,
            s.gesture_bar_drag_move_title,
            s.gesture_bar_drag_move_badge,
        ]);
        out.mouse_page_zoom_wheel = self.matches(&[
            title,
            mouse,
            s.gesture_page_zoom_wheel_title,
            s.gesture_page_zoom_wheel_badge,
            "zoom",
            "scale",
            "wheel",
            "масштаб",
            "колесо",
            "лупа",
        ]);
        out.mouse_tab_bar_wheel = self.matches(&[
            title,
            mouse,
            s.gesture_tab_bar_wheel_title,
            s.gesture_tab_bar_wheel_badge,
        ]);
        out.builtin_key_escape = self.matches(&[
            title,
            keys,
            s.builtin_key_escape_title,
            s.builtin_key_escape_badge,
        ]);
        out.builtin_key_scroll = self.matches(&[
            title,
            keys,
            s.builtin_key_scroll_title,
            s.builtin_key_scroll_badge,
        ]);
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
    let matcher = SettingsSearchMatcher {
        query,
        language,
        s: language.strings(),
    };
    let mut out = SettingsSearchMatches::default();
    matcher.fill_sites(&mut out, site_permissions);
    matcher.fill_general(&mut out, settings_path);
    matcher.fill_search_engines(&mut out, search_engines);
    matcher.fill_find_in_page(&mut out);
    matcher.fill_address_bar(&mut out);
    matcher.fill_tabs(&mut out);
    matcher.fill_shortcuts_and_mouse(&mut out, shortcuts, link_clicks);
    out
}
