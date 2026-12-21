use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Language {
    #[default]
    English,
    Russian,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiStrings {
    pub new_tab: &'static str,
    pub address_placeholder: &'static str,
    pub menu_settings: &'static str,
    pub menu_about: &'static str,
    pub settings_title: &'static str,
    pub settings_section_general: &'static str,
    pub settings_language_title: &'static str,
    pub settings_language_description: &'static str,
    pub settings_animations_title: &'static str,
    pub settings_animations_description: &'static str,
    pub settings_restore_tabs_title: &'static str,
    pub settings_restore_tabs_description: &'static str,
    pub settings_section_tabs: &'static str,
    pub settings_auto_hide_tabs_title: &'static str,
    pub settings_auto_hide_tabs_description: &'static str,
    pub settings_auto_load_unloaded_tabs_title: &'static str,
    pub settings_auto_load_unloaded_tabs_description: &'static str,
    pub settings_tab_min_width_title: &'static str,
    pub settings_tab_min_width_description: &'static str,
    pub settings_tab_min_width_auto: &'static str,
    pub settings_tab_max_width_title: &'static str,
    pub settings_tab_max_width_description: &'static str,
    pub settings_px_unit: &'static str,
    pub settings_file_label: &'static str,
    pub about_subtitle: &'static str,
    pub about_version_label: &'static str,
    pub about_author_label: &'static str,
    pub about_engine_label: &'static str,
    pub about_license_label: &'static str,
    pub about_profile_label: &'static str,
    pub about_credits_link: &'static str,
    pub credits_tab_title: &'static str,
    pub credits_title: &'static str,
    pub credits_subtitle: &'static str,
    pub credits_section_core: &'static str,
    pub credits_section_all_libraries: &'static str,
    pub credits_show_license: &'static str,
    pub credits_cef_source_prefix: &'static str,
    pub credits_cef_upstream_prefix: &'static str,
    pub credits_cef_license_link: &'static str,
    pub credits_chromium_credits_link: &'static str,
    pub credits_chromium_note: &'static str,
    pub credits_all_rust_crates_prefix: &'static str,
    pub credits_standard_licenses_title: &'static str,
    pub stub_viewport_hint: &'static str,
    pub fullscreen_exit_f11_prefix: &'static str,
    pub fullscreen_exit_esc_prefix: &'static str,
    pub fullscreen_exit_action: &'static str,
    pub fullscreen_exit_suffix: &'static str,
    pub tab_menu_new_tab_right: &'static str,
    pub tab_menu_reload: &'static str,
    pub tab_menu_duplicate: &'static str,
    pub tab_menu_copy_url: &'static str,
    pub tab_menu_unload: &'static str,
    pub tab_menu_unload_others: &'static str,
    pub tab_menu_close: &'static str,
    pub tab_menu_close_others: &'static str,
    pub tab_menu_close_right: &'static str,
    pub unloaded_tab_description: &'static str,
    pub unloaded_tab_load_button: &'static str,
}

const EN_STRINGS: UiStrings = UiStrings {
    new_tab: "New Tab",
    address_placeholder: "Enter URL or search...",
    menu_settings: "Settings",
    menu_about: "About",
    settings_title: "Settings",
    settings_section_general: "General",
    settings_language_title: "Language",
    settings_language_description: "Interface language",
    settings_animations_title: "Interface animations",
    settings_animations_description: "Smooth transitions for panels, tabs, menus, and controls",
    settings_restore_tabs_title: "Open previous tabs on startup",
    settings_restore_tabs_description: "Restore tabs from the previous session when launching the browser",
    settings_section_tabs: "Tabs and panels",
    settings_auto_hide_tabs_title: "Auto-hide tab bar",
    settings_auto_hide_tabs_description: "Hides the tab bar when the cursor leaves the top edge of the window",
    settings_auto_load_unloaded_tabs_title: "Load unloaded tabs immediately on switch",
    settings_auto_load_unloaded_tabs_description: "When turned off, switching to an unloaded tab opens a placeholder with a Load button first",
    settings_tab_min_width_title: "Minimum tab width",
    settings_tab_min_width_description: "Smallest width tabs shrink to before horizontal scrolling begins",
    settings_tab_min_width_auto: "Auto",
    settings_tab_max_width_title: "Maximum tab width",
    settings_tab_max_width_description: "Width of each tab while there is free space on the tab bar",
    settings_px_unit: "px",
    settings_file_label: "Settings file:",
    about_subtitle: "Native browser built with Rust and GPUI",
    about_version_label: "Version:",
    about_author_label: "Author:",
    about_engine_label: "Engine:",
    about_license_label: "License:",
    about_profile_label: "Profile:",
    about_credits_link: "Third-party software and licenses",
    credits_tab_title: "Licenses",
    credits_title: "Third-party software and licenses",
    credits_subtitle: "Open-source components, vector icons, and libraries used in Vetra",
    credits_section_core: "Core components and assets",
    credits_section_all_libraries: "Complete dependency inventory",
    credits_show_license: "License notice",
    credits_cef_source_prefix: "Binary build:",
    credits_cef_upstream_prefix: "Upstream project:",
    credits_cef_license_link: "CEF license (chrome://license)",
    credits_chromium_credits_link: "Chromium components (chrome://credits)",
    credits_chromium_note: "Blink, V8, Skia, BoringSSL, FFmpeg (LGPL-2.1+), and hundreds of other libraries bundled inside Chromium are listed on the built-in chrome://credits page.",
    credits_all_rust_crates_prefix: "Rust libraries included in this build",
    credits_standard_licenses_title: "Full texts of standard open-source licenses",
    stub_viewport_hint: "(Launch with CEF binaries to render live Chromium)",
    fullscreen_exit_f11_prefix: "Press F11 or ",
    fullscreen_exit_esc_prefix: "Press Esc or ",
    fullscreen_exit_action: "Exit",
    fullscreen_exit_suffix: " to leave full screen",
    tab_menu_new_tab_right: "New tab to the right",
    tab_menu_reload: "Reload",
    tab_menu_duplicate: "Duplicate",
    tab_menu_copy_url: "Copy address",
    tab_menu_unload: "Unload tab",
    tab_menu_unload_others: "Unload other tabs",
    tab_menu_close: "Close tab",
    tab_menu_close_others: "Close other tabs",
    tab_menu_close_right: "Close tabs to the right",
    unloaded_tab_description: "This page was unloaded from memory. Load it again whenever you need it.",
    unloaded_tab_load_button: "Load",
};

const RU_STRINGS: UiStrings = UiStrings {
    new_tab: "Новая вкладка",
    address_placeholder: "Введите адрес или поисковый запрос...",
    menu_settings: "Настройки",
    menu_about: "О программе",
    settings_title: "Настройки",
    settings_section_general: "Общие",
    settings_language_title: "Язык",
    settings_language_description: "Язык интерфейса браузера",
    settings_animations_title: "Анимации интерфейса",
    settings_animations_description: "Плавные переходы панелей, вкладок, меню и элементов управления",
    settings_restore_tabs_title: "Открывать предыдущие вкладки при запуске",
    settings_restore_tabs_description: "Восстанавливает открытые вкладки прошлой сессии при старте браузера",
    settings_section_tabs: "Вкладки и панели",
    settings_auto_hide_tabs_title: "Автосворачивание панели вкладок",
    settings_auto_hide_tabs_description: "Скрывает панель вкладок, когда курсор уходит от верхнего края окна",
    settings_auto_load_unloaded_tabs_title: "Загружать выгруженные вкладки сразу при переходе",
    settings_auto_load_unloaded_tabs_description: "Если выключено, при переходе на выгруженную вкладку сначала открывается заглушка с кнопкой «Загрузить»",
    settings_tab_min_width_title: "Минимальная ширина вкладки",
    settings_tab_min_width_description: "Предел сжатия вкладок, после которого включается прокрутка панели",
    settings_tab_min_width_auto: "Авто",
    settings_tab_max_width_title: "Максимальная ширина вкладки",
    settings_tab_max_width_description: "Ширина каждой вкладки, пока на панели достаточно свободного места",
    settings_px_unit: "пикс.",
    settings_file_label: "Файл настроек:",
    about_subtitle: "Нативный браузер на Rust и GPUI",
    about_version_label: "Версия:",
    about_author_label: "Автор:",
    about_engine_label: "Движок:",
    about_license_label: "Лицензия:",
    about_profile_label: "Профиль:",
    about_credits_link: "Используемое ПО и лицензии",
    credits_tab_title: "Лицензии",
    credits_title: "Используемое ПО и лицензии",
    credits_subtitle: "Открытые компоненты, векторные иконки и библиотеки, используемые в Vetra",
    credits_section_core: "Основные компоненты и ресурсы",
    credits_section_all_libraries: "Полный перечень библиотек",
    credits_show_license: "Текст лицензии",
    credits_cef_source_prefix: "Сборка движка:",
    credits_cef_upstream_prefix: "Исходный проект:",
    credits_cef_license_link: "Лицензия CEF (chrome://license)",
    credits_chromium_credits_link: "Компоненты Chromium (chrome://credits)",
    credits_chromium_note: "Blink, V8, Skia, BoringSSL, FFmpeg (LGPL-2.1+) и сотни других библиотек внутри самого Chromium перечислены на встроенной странице chrome://credits.",
    credits_all_rust_crates_prefix: "Библиотеки Rust в составе сборки",
    credits_standard_licenses_title: "Полные тексты стандартных лицензий",
    stub_viewport_hint: "(Запустите с библиотеками CEF для рендеринга Chromium)",
    fullscreen_exit_f11_prefix: "Нажмите F11 или ",
    fullscreen_exit_esc_prefix: "Нажмите Esc или ",
    fullscreen_exit_action: "Выйти",
    fullscreen_exit_suffix: ", чтобы покинуть полноэкранный режим",
    tab_menu_new_tab_right: "Новая вкладка справа",
    tab_menu_reload: "Обновить",
    tab_menu_duplicate: "Дублировать",
    tab_menu_copy_url: "Скопировать адрес",
    tab_menu_unload: "Выгрузить вкладку",
    tab_menu_unload_others: "Выгрузить другие вкладки",
    tab_menu_close: "Закрыть вкладку",
    tab_menu_close_others: "Закрыть другие вкладки",
    tab_menu_close_right: "Закрыть вкладки справа",
    unloaded_tab_description: "Страница выгружена из памяти. Загрузите её снова, когда она понадобится.",
    unloaded_tab_load_button: "Загрузить",
};

impl Language {
    pub const ALL: &'static [Self] = &[Self::English, Self::Russian];

    pub const fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Russian => "ru",
        }
    }

    pub const fn autonym(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Russian => "Русский",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim().trim_matches(|c| c == '"' || c == '\'').trim();
        if trimmed.is_empty() {
            return None;
        }
        match trimmed.to_lowercase().as_str() {
            "en" | "en-us" | "en_us" | "en-gb" | "en_gb" | "english" => Some(Self::English),
            "ru" | "ru-ru" | "ru_ru" | "russian" | "русский" => Some(Self::Russian),
            _ => None,
        }
    }

    pub const fn strings(self) -> &'static UiStrings {
        match self {
            Self::English => &EN_STRINGS,
            Self::Russian => &RU_STRINGS,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Language;

    #[test]
    fn defaults_to_english() {
        assert_eq!(Language::default(), Language::English);
        assert_eq!(Language::English.code(), "en");
        assert_eq!(Language::Russian.code(), "ru");
        assert_eq!(Language::English.autonym(), "English");
        assert_eq!(Language::Russian.autonym(), "Русский");
    }

    #[test]
    fn parses_codes_locales_and_names_case_insensitively() {
        for raw in ["en", "EN", "en-US", "en_us", "en-GB", "english", " \"en\" "] {
            assert_eq!(
                Language::parse(raw),
                Some(Language::English),
                "failed on {raw:?}"
            );
        }
        for raw in ["ru", "RU", "ru-RU", "ru_ru", "russian", "Русский", " 'ru' "] {
            assert_eq!(
                Language::parse(raw),
                Some(Language::Russian),
                "failed on {raw:?}"
            );
        }
        for invalid in ["", "   ", "de", "fr-FR", "123"] {
            assert_eq!(
                Language::parse(invalid),
                None,
                "unexpected match for {invalid:?}"
            );
        }
    }

    #[test]
    fn english_strings_contain_no_cyrillic() {
        let s = Language::English.strings();
        let fields = [
            s.new_tab,
            s.address_placeholder,
            s.menu_settings,
            s.menu_about,
            s.settings_title,
            s.settings_section_general,
            s.settings_language_title,
            s.settings_language_description,
            s.settings_animations_title,
            s.settings_animations_description,
            s.settings_restore_tabs_title,
            s.settings_restore_tabs_description,
            s.settings_section_tabs,
            s.settings_auto_hide_tabs_title,
            s.settings_auto_hide_tabs_description,
            s.settings_tab_min_width_title,
            s.settings_tab_min_width_description,
            s.settings_tab_min_width_auto,
            s.settings_tab_max_width_title,
            s.settings_tab_max_width_description,
            s.settings_px_unit,
            s.settings_file_label,
            s.about_subtitle,
            s.about_version_label,
            s.about_author_label,
            s.about_engine_label,
            s.about_license_label,
            s.about_profile_label,
            s.about_credits_link,
            s.credits_tab_title,
            s.credits_title,
            s.credits_subtitle,
            s.credits_section_core,
            s.credits_section_all_libraries,
            s.credits_show_license,
            s.credits_cef_source_prefix,
            s.credits_cef_upstream_prefix,
            s.credits_cef_license_link,
            s.credits_chromium_credits_link,
            s.credits_chromium_note,
            s.credits_all_rust_crates_prefix,
            s.credits_standard_licenses_title,
            s.stub_viewport_hint,
            s.fullscreen_exit_f11_prefix,
            s.fullscreen_exit_esc_prefix,
            s.fullscreen_exit_action,
            s.fullscreen_exit_suffix,
            s.settings_auto_load_unloaded_tabs_title,
            s.settings_auto_load_unloaded_tabs_description,
            s.tab_menu_new_tab_right,
            s.tab_menu_reload,
            s.tab_menu_duplicate,
            s.tab_menu_copy_url,
            s.tab_menu_unload,
            s.tab_menu_unload_others,
            s.tab_menu_close,
            s.tab_menu_close_others,
            s.tab_menu_close_right,
            s.unloaded_tab_description,
            s.unloaded_tab_load_button,
        ];
        for field in fields {
            assert!(!field.is_empty());
            assert!(
                !field
                    .chars()
                    .any(|c| ('\u{0400}'..='\u{04FF}').contains(&c)),
                "unexpected Cyrillic in English string: {field:?}"
            );
        }
    }

    #[test]
    fn fullscreen_exit_toast_phrases_compose_cleanly_in_all_languages() {
        let en = Language::English.strings();
        assert_eq!(
            format!(
                "{}{}{}",
                en.fullscreen_exit_esc_prefix, en.fullscreen_exit_action, en.fullscreen_exit_suffix
            ),
            "Press Esc or Exit to leave full screen"
        );
        assert_eq!(
            format!(
                "{}{}{}",
                en.fullscreen_exit_f11_prefix, en.fullscreen_exit_action, en.fullscreen_exit_suffix
            ),
            "Press F11 or Exit to leave full screen"
        );

        let ru = Language::Russian.strings();
        assert_eq!(
            format!(
                "{}{}{}",
                ru.fullscreen_exit_esc_prefix, ru.fullscreen_exit_action, ru.fullscreen_exit_suffix
            ),
            "Нажмите Esc или Выйти, чтобы покинуть полноэкранный режим"
        );
        assert_eq!(
            format!(
                "{}{}{}",
                ru.fullscreen_exit_f11_prefix, ru.fullscreen_exit_action, ru.fullscreen_exit_suffix
            ),
            "Нажмите F11 или Выйти, чтобы покинуть полноэкранный режим"
        );
    }
}
