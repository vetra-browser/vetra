use gpui::{IntoElement, SharedString, div, prelude::*, px};
use vetra_core::{HistoryRetention, Language};

use super::types::LanguageSelectHandler;
use super::{render_section_heading, settings_row_collapse};
use crate::pages::{
    HistoryRetentionSelectHandler, SelectDismissHandler, SettingsSearchMatches,
    history_retention_label,
};
use crate::widgets::{
    AnimatedCollapse, AnimatedHorizontalReveal, Button, ButtonSize, ClickHandler, IconButton,
    IconGlyph, Select, SelectOption, SettingRow, SettingToggleRow, TextLink, UiPalette,
};

#[expect(
    clippy::struct_excessive_bools,
    reason = "flat settings section visibility and toggle flags"
)]
pub(super) struct GeneralSectionInput {
    pub palette: UiPalette,
    pub language: Language,
    pub visible: bool,
    pub show_language: bool,
    pub show_animations: bool,
    pub show_system_frame: bool,
    pub show_history_retention: bool,
    pub show_downloads_folder: bool,
    pub show_downloads_ask: bool,
    pub show_file: bool,
    pub language_select_open: bool,
    pub history_retention_select_open: bool,
    pub animations: bool,
    pub system_window_frame: bool,
    pub history_retention: HistoryRetention,
    pub downloads_dir_display: String,
    pub downloads_dir_is_custom: bool,
    pub ask_where_to_save_downloads: bool,
    pub settings_path: String,
}

pub(super) struct GeneralSectionActions {
    pub toggle_language_select: ClickHandler,
    pub dismiss_language_select: SelectDismissHandler,
    pub select_language: LanguageSelectHandler,
    pub toggle_animations: ClickHandler,
    pub toggle_system_window_frame: ClickHandler,
    pub toggle_history_retention_select: ClickHandler,
    pub dismiss_history_retention_select: SelectDismissHandler,
    pub select_history_retention: HistoryRetentionSelectHandler,
    pub choose_downloads_dir: ClickHandler,
    pub reset_downloads_dir: ClickHandler,
    pub toggle_ask_where_to_save_downloads: ClickHandler,
    pub open_settings_file: ClickHandler,
}

impl GeneralSectionInput {
    pub(super) fn from_page_data(
        matches: &SettingsSearchMatches,
        data: &super::types::SettingsPageData,
    ) -> Self {
        Self {
            palette: data.palette,
            language: data.language,
            visible: matches.has_general(),
            show_language: matches.general_language,
            show_animations: matches.general_animations,
            show_system_frame: matches.general_system_frame,
            show_history_retention: matches.general_history_retention,
            show_downloads_folder: matches.general_downloads_folder,
            show_downloads_ask: matches.general_downloads_ask,
            show_file: matches.general_file,
            language_select_open: data.language_select_open,
            history_retention_select_open: data.history_retention_select_open,
            animations: data.animations,
            system_window_frame: data.system_window_frame,
            history_retention: data.history_retention,
            downloads_dir_display: data.downloads_dir_display.clone(),
            downloads_dir_is_custom: data.downloads_dir_is_custom,
            ask_where_to_save_downloads: data.ask_where_to_save_downloads,
            settings_path: data.settings_path.clone(),
        }
    }
}

fn build_language_select(
    language: Language,
    open: bool,
    palette: &UiPalette,
    on_toggle: ClickHandler,
    on_dismiss: SelectDismissHandler,
    on_select: &LanguageSelectHandler,
) -> Select {
    let mut control = Select::new("setting-language-select", open)
        .palette(*palette)
        .on_toggle(on_toggle)
        .on_dismiss(on_dismiss);
    for &candidate in Language::ALL {
        let opt_id = match candidate {
            Language::English => "setting-lang-en",
            Language::Russian => "setting-lang-ru",
        };
        let cb = on_select.clone();
        control = control.option(
            SelectOption::new(opt_id, candidate.autonym(), candidate == language)
                .on_click(move |_, window, cx| cb(&candidate, window, cx)),
        );
    }
    control
}

fn build_history_retention_select(
    language: Language,
    retention: HistoryRetention,
    open: bool,
    palette: &UiPalette,
    on_toggle: ClickHandler,
    on_dismiss: SelectDismissHandler,
    on_select: &HistoryRetentionSelectHandler,
) -> Select {
    let mut control = Select::new("setting-history-retention-select", open)
        .palette(*palette)
        .on_toggle(on_toggle)
        .on_dismiss(on_dismiss);
    for candidate in HistoryRetention::ALL {
        let opt_id = SharedString::from(format!(
            "setting-history-retention-{}",
            candidate.config_key()
        ));
        let cb = on_select.clone();
        control = control.option(
            SelectOption::new(
                opt_id,
                history_retention_label(candidate, language),
                candidate == retention,
            )
            .on_click(move |_, window, cx| cb(&candidate, window, cx)),
        );
    }
    control
}

fn render_downloads_folder_row(
    palette: &UiPalette,
    language: Language,
    downloads_dir_display: String,
    downloads_dir_is_custom: bool,
    on_choose: ClickHandler,
    on_reset: ClickHandler,
) -> impl IntoElement + use<> {
    let palette = *palette;
    let s = language.strings();
    let controls = div()
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_center()
        .child(
            Button::new(
                "setting-downloads-folder-choose",
                s.settings_downloads_folder_choose,
            )
            .size(ButtonSize::Lg)
            .icon(IconGlyph::FolderOpen)
            .palette(palette)
            .on_click(on_choose),
        )
        .child(
            AnimatedHorizontalReveal::new(
                "setting-downloads-folder-reset-reveal",
                downloads_dir_is_custom,
                move || {
                    IconButton::new("setting-downloads-folder-reset", IconGlyph::RotateCw)
                        .ghost()
                        .danger_on_hover()
                        .box_size(34.0)
                        .icon_size(14.0)
                        .palette(palette)
                        .tooltip(s.settings_downloads_folder_reset)
                        .on_click(on_reset)
                },
            )
            .leading_gap_px(6.0),
        );
    div().w_full().pb(px(16.0)).child(
        SettingRow::new(
            "setting-downloads-folder",
            s.settings_downloads_folder,
            controls,
        )
        .description(SharedString::from(downloads_dir_display))
        .palette(palette),
    )
}

fn render_settings_file_row(
    palette: &UiPalette,
    language: Language,
    settings_path: String,
    on_open: ClickHandler,
) -> impl IntoElement + use<> {
    let s = language.strings();
    div()
        .w_full()
        .pt(px(6.0))
        .pb(px(16.0))
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(6.0))
        .text_size(px(14.0))
        .line_height(px(20.0))
        .child(
            div()
                .flex_shrink_0()
                .text_color(palette.text_muted)
                .child(s.settings_file_label),
        )
        .child(
            TextLink::new("settings-file-link", settings_path)
                .palette(*palette)
                .on_click(on_open),
        )
}

struct ToggleRowState {
    visible: bool,
    checked: bool,
}

struct DownloadsFolderRowState {
    visible: bool,
    dir_display: String,
    is_custom: bool,
}

struct GeneralStorageRowsSpec {
    palette: UiPalette,
    language: Language,
    downloads_folder: DownloadsFolderRowState,
    downloads_ask: ToggleRowState,
    show_file: bool,
    settings_path: String,
    on_choose_downloads_dir: ClickHandler,
    on_reset_downloads_dir: ClickHandler,
    on_toggle_ask_where_to_save_downloads: ClickHandler,
    on_open_settings_file: ClickHandler,
}

fn render_general_storage_rows(spec: GeneralStorageRowsSpec) -> impl IntoElement + use<> {
    let palette = spec.palette;
    let language = spec.language;
    let s = language.strings();
    let downloads_folder = spec.downloads_folder;
    div()
        .w_full()
        .flex()
        .flex_col()
        .child(
            AnimatedCollapse::new(
                "search-row-downloads-folder",
                downloads_folder.visible,
                move || {
                    render_downloads_folder_row(
                        &palette,
                        language,
                        downloads_folder.dir_display,
                        downloads_folder.is_custom,
                        spec.on_choose_downloads_dir,
                        spec.on_reset_downloads_dir,
                    )
                },
            )
            .fast(true),
        )
        .child(settings_row_collapse(
            "search-row-downloads-ask",
            spec.downloads_ask.visible,
            move || {
                SettingToggleRow::new(
                    "setting-downloads-ask-where-to-save",
                    s.settings_downloads_ask_where_to_save,
                    spec.downloads_ask.checked,
                )
                .description(s.settings_downloads_ask_where_to_save_desc)
                .palette(palette)
                .on_click(spec.on_toggle_ask_where_to_save_downloads)
            },
        ))
        .child(
            AnimatedCollapse::new("search-row-settings-file", spec.show_file, move || {
                render_settings_file_row(
                    &palette,
                    language,
                    spec.settings_path,
                    spec.on_open_settings_file,
                )
            })
            .fast(true),
        )
}

struct GeneralCoreRowsSpec {
    palette: UiPalette,
    language: Language,
    show_language: bool,
    show_history_retention: bool,
    animations: ToggleRowState,
    system_frame: ToggleRowState,
    language_control: Select,
    retention_control: Select,
    on_toggle_animations: ClickHandler,
    on_toggle_system_window_frame: ClickHandler,
}

fn render_general_core_rows(spec: GeneralCoreRowsSpec) -> impl IntoElement + use<> {
    let palette = spec.palette;
    let s = spec.language.strings();
    div()
        .w_full()
        .flex()
        .flex_col()
        .child(settings_row_collapse(
            "search-row-language",
            spec.show_language,
            move || {
                SettingRow::new(
                    "setting-language",
                    s.settings_language_title,
                    spec.language_control,
                )
                .description(s.settings_language_description)
                .palette(palette)
            },
        ))
        .child(settings_row_collapse(
            "search-row-animations",
            spec.animations.visible,
            move || {
                SettingToggleRow::new(
                    "setting-animations",
                    s.settings_animations_title,
                    spec.animations.checked,
                )
                .description(s.settings_animations_description)
                .palette(palette)
                .on_click(spec.on_toggle_animations)
            },
        ))
        .child(settings_row_collapse(
            "search-row-system-frame",
            spec.system_frame.visible,
            move || {
                SettingToggleRow::new(
                    "setting-system-window-frame",
                    s.settings_system_window_frame_title,
                    spec.system_frame.checked,
                )
                .description(s.settings_system_window_frame_description)
                .palette(palette)
                .on_click(spec.on_toggle_system_window_frame)
            },
        ))
        .child(settings_row_collapse(
            "search-row-history-retention",
            spec.show_history_retention,
            move || {
                SettingRow::new(
                    "setting-history-retention",
                    s.settings_history_retention_title,
                    spec.retention_control,
                )
                .description(s.settings_history_retention_description)
                .palette(palette)
            },
        ))
}

pub(super) fn render_general_section(
    input: GeneralSectionInput,
    actions: GeneralSectionActions,
) -> impl IntoElement {
    let palette = input.palette;
    let language = input.language;
    let s = language.strings();
    let language_control = build_language_select(
        language,
        input.language_select_open,
        &palette,
        actions.toggle_language_select,
        actions.dismiss_language_select,
        &actions.select_language,
    );
    let retention_control = build_history_retention_select(
        language,
        input.history_retention,
        input.history_retention_select_open,
        &palette,
        actions.toggle_history_retention_select,
        actions.dismiss_history_retention_select,
        &actions.select_history_retention,
    );

    AnimatedCollapse::new("search-section-general", input.visible, move || {
        div()
            .w_full()
            .pb(px(12.0))
            .flex()
            .flex_col()
            .child(render_section_heading(s.settings_section_general, &palette))
            .child(render_general_core_rows(GeneralCoreRowsSpec {
                palette,
                language,
                show_language: input.show_language,
                show_history_retention: input.show_history_retention,
                animations: ToggleRowState {
                    visible: input.show_animations,
                    checked: input.animations,
                },
                system_frame: ToggleRowState {
                    visible: input.show_system_frame,
                    checked: input.system_window_frame,
                },
                language_control,
                retention_control,
                on_toggle_animations: actions.toggle_animations,
                on_toggle_system_window_frame: actions.toggle_system_window_frame,
            }))
            .child(render_general_storage_rows(GeneralStorageRowsSpec {
                palette,
                language,
                downloads_folder: DownloadsFolderRowState {
                    visible: input.show_downloads_folder,
                    dir_display: input.downloads_dir_display,
                    is_custom: input.downloads_dir_is_custom,
                },
                downloads_ask: ToggleRowState {
                    visible: input.show_downloads_ask,
                    checked: input.ask_where_to_save_downloads,
                },
                show_file: input.show_file,
                settings_path: input.settings_path,
                on_choose_downloads_dir: actions.choose_downloads_dir,
                on_reset_downloads_dir: actions.reset_downloads_dir,
                on_toggle_ask_where_to_save_downloads: actions.toggle_ask_where_to_save_downloads,
                on_open_settings_file: actions.open_settings_file,
            }))
    })
    .fast(true)
}
