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
    pub menu_new_window: &'static str,
    pub menu_settings: &'static str,
    pub menu_about: &'static str,
    pub menu_exit: &'static str,
    pub settings_title: &'static str,
    pub settings_search_placeholder: &'static str,
    pub settings_search_empty: &'static str,
    pub settings_section_general: &'static str,
    pub settings_language_title: &'static str,
    pub settings_language_description: &'static str,
    pub settings_animations_title: &'static str,
    pub settings_animations_description: &'static str,
    pub settings_system_window_frame_title: &'static str,
    pub settings_system_window_frame_description: &'static str,
    pub settings_restart_required_message: &'static str,
    pub settings_restart_button: &'static str,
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
    pub settings_section_shortcuts: &'static str,
    pub settings_shortcuts_description: &'static str,
    pub settings_shortcuts_reset_all: &'static str,
    pub settings_shortcuts_reset_action: &'static str,
    pub settings_shortcuts_group_tabs: &'static str,
    pub settings_shortcuts_group_navigation: &'static str,
    pub settings_shortcuts_group_numbered_tabs: &'static str,
    pub settings_shortcut_not_set: &'static str,
    pub settings_shortcut_recording: &'static str,
    pub settings_shortcut_replace: &'static str,
    pub settings_shortcut_cancel: &'static str,
    pub shortcut_new_tab: &'static str,
    pub shortcut_close_tab: &'static str,
    pub shortcut_next_tab: &'static str,
    pub shortcut_previous_tab: &'static str,
    pub shortcut_reload_tab: &'static str,
    pub shortcut_go_back: &'static str,
    pub shortcut_go_forward: &'static str,
    pub shortcut_focus_address_bar: &'static str,
    pub shortcut_toggle_fullscreen: &'static str,
    pub shortcut_open_settings: &'static str,
    pub shortcut_new_window: &'static str,
    pub shortcut_exit_app: &'static str,
    pub shortcut_duplicate_tab: &'static str,
    pub shortcut_unload_tab: &'static str,
    pub shortcut_unload_other_tabs: &'static str,
    pub shortcut_close_other_tabs: &'static str,
    pub shortcut_close_tabs_to_right: &'static str,
    pub shortcut_select_tab_1: &'static str,
    pub shortcut_select_tab_2: &'static str,
    pub shortcut_select_tab_3: &'static str,
    pub shortcut_select_tab_4: &'static str,
    pub shortcut_select_tab_5: &'static str,
    pub shortcut_select_tab_6: &'static str,
    pub shortcut_select_tab_7: &'static str,
    pub shortcut_select_tab_8: &'static str,
    pub shortcut_select_last_tab: &'static str,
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
    pub fullscreen_exit_click_prefix: &'static str,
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
    pub nav_menu_empty: &'static str,
    pub nav_menu_hide_when_empty: &'static str,
    pub menu_customize_toolbar: &'static str,
    pub menu_done_customizing: &'static str,
    pub menu_remove_toolbar_item: &'static str,
    pub toolbar_customize_title: &'static str,
    pub toolbar_customize_hint: &'static str,
    pub toolbar_customize_drop_hint: &'static str,
    pub toolbar_customize_reset: &'static str,
    pub toolbar_customize_done: &'static str,
    pub toolbar_item_tab_strip: &'static str,
    pub toolbar_item_back: &'static str,
    pub toolbar_item_forward: &'static str,
    pub toolbar_item_reload: &'static str,
    pub toolbar_item_address_bar: &'static str,
    pub toolbar_item_menu: &'static str,
    pub toolbar_item_spacer: &'static str,
    pub toolbar_item_repeatable_badge: &'static str,
    pub close_confirm_title: &'static str,
    pub close_confirm_message: &'static str,
    pub close_confirm_close_window: &'static str,
    pub close_confirm_exit_browser: &'static str,
    pub close_confirm_cancel: &'static str,
}

const EN_STRINGS: UiStrings = UiStrings {
    new_tab: "New Tab",
    address_placeholder: "Enter URL or search...",
    menu_new_window: "New window",
    menu_settings: "Settings",
    menu_about: "About",
    menu_exit: "Exit",
    settings_title: "Settings",
    settings_search_placeholder: "Search settings...",
    settings_search_empty: "No matching settings found",
    settings_section_general: "General",
    settings_language_title: "Language",
    settings_language_description: "Interface language",
    settings_animations_title: "Interface animations",
    settings_animations_description: "Smooth transitions for panels, tabs, menus, and controls",
    settings_system_window_frame_title: "System window frame",
    settings_system_window_frame_description: "Use the operating system's standard title bar and window borders (applies after restart)",
    settings_restart_required_message: "Restart the browser to apply changes",
    settings_restart_button: "Restart",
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
    settings_section_shortcuts: "Keyboard shortcuts",
    settings_shortcuts_description: "Click a shortcut to replace it, or press + to add another key combination",
    settings_shortcuts_reset_all: "Reset all",
    settings_shortcuts_reset_action: "Reset",
    settings_shortcuts_group_tabs: "Tabs",
    settings_shortcuts_group_navigation: "Navigation and window",
    settings_shortcuts_group_numbered_tabs: "Switch to tab by number",
    settings_shortcut_not_set: "Not set",
    settings_shortcut_recording: "Press keys...",
    settings_shortcut_replace: "Replace",
    settings_shortcut_cancel: "Cancel",
    shortcut_new_tab: "New tab",
    shortcut_close_tab: "Close tab",
    shortcut_next_tab: "Next tab",
    shortcut_previous_tab: "Previous tab",
    shortcut_reload_tab: "Reload page",
    shortcut_go_back: "Back",
    shortcut_go_forward: "Forward",
    shortcut_focus_address_bar: "Focus address bar",
    shortcut_toggle_fullscreen: "Full screen",
    shortcut_open_settings: "Open settings",
    shortcut_new_window: "New window",
    shortcut_exit_app: "Exit browser",
    shortcut_duplicate_tab: "Duplicate tab",
    shortcut_unload_tab: "Unload tab",
    shortcut_unload_other_tabs: "Unload other tabs",
    shortcut_close_other_tabs: "Close other tabs",
    shortcut_close_tabs_to_right: "Close tabs to the right",
    shortcut_select_tab_1: "Switch to tab 1",
    shortcut_select_tab_2: "Switch to tab 2",
    shortcut_select_tab_3: "Switch to tab 3",
    shortcut_select_tab_4: "Switch to tab 4",
    shortcut_select_tab_5: "Switch to tab 5",
    shortcut_select_tab_6: "Switch to tab 6",
    shortcut_select_tab_7: "Switch to tab 7",
    shortcut_select_tab_8: "Switch to tab 8",
    shortcut_select_last_tab: "Switch to last tab",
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
    fullscreen_exit_click_prefix: "Click ",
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
    nav_menu_empty: "No pages",
    nav_menu_hide_when_empty: "Hide when empty",
    menu_customize_toolbar: "Customize toolbar",
    menu_done_customizing: "Done customizing",
    menu_remove_toolbar_item: "Remove from toolbar",
    toolbar_customize_title: "Customize toolbars",
    toolbar_customize_hint: "Drag items between toolbars and this panel to rearrange or hide them",
    toolbar_customize_drop_hint: "Drop here to remove from toolbar",
    toolbar_customize_reset: "Reset",
    toolbar_customize_done: "Done",
    toolbar_item_tab_strip: "Tabs",
    toolbar_item_back: "Back",
    toolbar_item_forward: "Forward",
    toolbar_item_reload: "Reload",
    toolbar_item_address_bar: "Address bar",
    toolbar_item_menu: "Menu",
    toolbar_item_spacer: "Spacer",
    toolbar_item_repeatable_badge: "Multiple",
    close_confirm_title: "Multiple windows are open",
    close_confirm_message: "Do you want to close just this window or exit the entire browser?",
    close_confirm_close_window: "Close window",
    close_confirm_exit_browser: "Exit browser",
    close_confirm_cancel: "Cancel",
};

const RU_STRINGS: UiStrings = UiStrings {
    new_tab: "Новая вкладка",
    address_placeholder: "Введите адрес или поисковый запрос...",
    menu_new_window: "Новое окно",
    menu_settings: "Настройки",
    menu_about: "О программе",
    menu_exit: "Выйти",
    settings_title: "Настройки",
    settings_search_placeholder: "Поиск настроек...",
    settings_search_empty: "Ничего не найдено",
    settings_section_general: "Общие",
    settings_language_title: "Язык",
    settings_language_description: "Язык интерфейса браузера",
    settings_animations_title: "Анимации интерфейса",
    settings_animations_description: "Плавные переходы панелей, вкладок, меню и элементов управления",
    settings_system_window_frame_title: "Системная рамка окна",
    settings_system_window_frame_description: "Использовать стандартный заголовок и рамку окна системы (применится после перезапуска)",
    settings_restart_required_message: "Чтобы изменения вступили в силу, перезапустите браузер",
    settings_restart_button: "Перезапустить",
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
    settings_section_shortcuts: "Горячие клавиши",
    settings_shortcuts_description: "Нажмите на комбинацию, чтобы заменить её, или «+», чтобы добавить ещё одну",
    settings_shortcuts_reset_all: "Сбросить все",
    settings_shortcuts_reset_action: "Сбросить",
    settings_shortcuts_group_tabs: "Вкладки",
    settings_shortcuts_group_navigation: "Навигация и окно",
    settings_shortcuts_group_numbered_tabs: "Переход к вкладкам по номеру",
    settings_shortcut_not_set: "Не назначено",
    settings_shortcut_recording: "Нажмите клавиши...",
    settings_shortcut_replace: "Заменить",
    settings_shortcut_cancel: "Отмена",
    shortcut_new_tab: "Новая вкладка",
    shortcut_close_tab: "Закрыть вкладку",
    shortcut_next_tab: "Следующая вкладка",
    shortcut_previous_tab: "Предыдущая вкладка",
    shortcut_reload_tab: "Обновить страницу",
    shortcut_go_back: "Назад",
    shortcut_go_forward: "Вперёд",
    shortcut_focus_address_bar: "Фокус на адресную строку",
    shortcut_toggle_fullscreen: "Полноэкранный режим",
    shortcut_open_settings: "Открыть настройки",
    shortcut_new_window: "Новое окно",
    shortcut_exit_app: "Выйти из браузера",
    shortcut_duplicate_tab: "Дублировать вкладку",
    shortcut_unload_tab: "Выгрузить вкладку",
    shortcut_unload_other_tabs: "Выгрузить другие вкладки",
    shortcut_close_other_tabs: "Закрыть другие вкладки",
    shortcut_close_tabs_to_right: "Закрыть вкладки справа",
    shortcut_select_tab_1: "Перейти ко вкладке 1",
    shortcut_select_tab_2: "Перейти ко вкладке 2",
    shortcut_select_tab_3: "Перейти ко вкладке 3",
    shortcut_select_tab_4: "Перейти ко вкладке 4",
    shortcut_select_tab_5: "Перейти ко вкладке 5",
    shortcut_select_tab_6: "Перейти ко вкладке 6",
    shortcut_select_tab_7: "Перейти ко вкладке 7",
    shortcut_select_tab_8: "Перейти ко вкладке 8",
    shortcut_select_last_tab: "Перейти к последней вкладке",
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
    fullscreen_exit_click_prefix: "Нажмите ",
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
    nav_menu_empty: "Нет страниц",
    nav_menu_hide_when_empty: "Скрывать, когда пусто",
    menu_customize_toolbar: "Настроить панель",
    menu_done_customizing: "Завершить настройку",
    menu_remove_toolbar_item: "Удалить с панели",
    toolbar_customize_title: "Настройка панелей",
    toolbar_customize_hint: "Перетаскивайте элементы между панелями и этим окном",
    toolbar_customize_drop_hint: "Отпустите, чтобы убрать с панели",
    toolbar_customize_reset: "Сбросить",
    toolbar_customize_done: "Готово",
    toolbar_item_tab_strip: "Вкладки",
    toolbar_item_back: "Назад",
    toolbar_item_forward: "Вперёд",
    toolbar_item_reload: "Обновить",
    toolbar_item_address_bar: "Адресная строка",
    toolbar_item_menu: "Меню",
    toolbar_item_spacer: "Разделитель",
    toolbar_item_repeatable_badge: "Сколько угодно",
    close_confirm_title: "Открыто несколько окон",
    close_confirm_message: "Закрыть только это окно или выйти из всего браузера?",
    close_confirm_close_window: "Закрыть окно",
    close_confirm_exit_browser: "Выйти из браузера",
    close_confirm_cancel: "Отмена",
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

    pub fn format_shortcut_conflict(self, shortcut_display: &str, action_title: &str) -> String {
        match self {
            Self::English => {
                format!("\"{shortcut_display}\" is already assigned to \"{action_title}\"")
            }
            Self::Russian => {
                format!("«{shortcut_display}» уже назначено на «{action_title}»")
            }
        }
    }

    pub fn format_fullscreen_key_prefix(self, key_display: Option<&str>) -> String {
        let s = self.strings();
        match key_display {
            Some(key) => match self {
                Self::English => format!("Press {key} or "),
                Self::Russian => format!("Нажмите {key} или "),
            },
            None => s.fullscreen_exit_click_prefix.to_string(),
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
            s.menu_new_window,
            s.menu_settings,
            s.menu_about,
            s.menu_exit,
            s.menu_customize_toolbar,
            s.menu_done_customizing,
            s.toolbar_customize_hint,
            s.toolbar_customize_reset,
            s.toolbar_customize_done,
            s.settings_title,
            s.settings_section_general,
            s.settings_language_title,
            s.settings_language_description,
            s.settings_animations_title,
            s.settings_animations_description,
            s.settings_system_window_frame_title,
            s.settings_system_window_frame_description,
            s.settings_restart_required_message,
            s.settings_restart_button,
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
            s.settings_section_shortcuts,
            s.settings_shortcuts_description,
            s.settings_shortcuts_reset_all,
            s.settings_shortcuts_reset_action,
            s.settings_shortcuts_group_tabs,
            s.settings_shortcuts_group_navigation,
            s.settings_shortcuts_group_numbered_tabs,
            s.settings_shortcut_not_set,
            s.settings_shortcut_recording,
            s.settings_shortcut_replace,
            s.settings_shortcut_cancel,
            s.shortcut_new_tab,
            s.shortcut_close_tab,
            s.shortcut_next_tab,
            s.shortcut_previous_tab,
            s.shortcut_reload_tab,
            s.shortcut_go_back,
            s.shortcut_go_forward,
            s.shortcut_focus_address_bar,
            s.shortcut_toggle_fullscreen,
            s.shortcut_open_settings,
            s.shortcut_new_window,
            s.shortcut_exit_app,
            s.shortcut_duplicate_tab,
            s.shortcut_unload_tab,
            s.shortcut_unload_other_tabs,
            s.shortcut_close_other_tabs,
            s.shortcut_close_tabs_to_right,
            s.shortcut_select_tab_1,
            s.shortcut_select_tab_2,
            s.shortcut_select_tab_3,
            s.shortcut_select_tab_4,
            s.shortcut_select_tab_5,
            s.shortcut_select_tab_6,
            s.shortcut_select_tab_7,
            s.shortcut_select_tab_8,
            s.shortcut_select_last_tab,
            s.fullscreen_exit_click_prefix,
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

    #[test]
    fn main_menu_exit_labels_match_languages() {
        assert_eq!(Language::English.strings().menu_new_window, "New window");
        assert_eq!(Language::Russian.strings().menu_new_window, "Новое окно");
        assert_eq!(Language::English.strings().menu_exit, "Exit");
        assert_eq!(Language::Russian.strings().menu_exit, "Выйти");
    }
}
