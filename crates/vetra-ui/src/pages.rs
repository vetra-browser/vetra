use gpui::{
    Animation, AnimationExt, App, IntoElement, MouseDownEvent, Window, div, prelude::*, px,
};
use std::rc::Rc;
use vetra_core::Language;

use crate::motion::{PAGE_ENTER_DURATION, m3_emphasized_decelerate};
use crate::widgets::{
    ABOUT_APP_ICON_SIZE_PX, AppIcon, ClickHandler, Divider, KeyValueRow, SectionHeader, Select,
    SelectOption, SettingRow, SettingToggleRow, TextLink, UiPalette,
};

pub type SelectDismissHandler = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;
pub type LanguageSelectHandler = Rc<dyn Fn(&Language, &mut Window, &mut App)>;

fn page_shell(
    anim_id: &'static str,
    palette: UiPalette,
    content: impl IntoElement,
) -> impl IntoElement {
    div()
        .size_full()
        .bg(palette.window_bg)
        .text_color(palette.text_primary)
        .flex()
        .justify_center()
        .overflow_hidden()
        .child(
            div()
                .w_full()
                .max_w(px(760.0))
                .px(px(36.0))
                .py(px(32.0))
                .flex()
                .flex_col()
                .gap(px(18.0))
                .child(content)
                .with_animation(
                    anim_id,
                    Animation::new(PAGE_ENTER_DURATION).with_easing(m3_emphasized_decelerate),
                    |el, t| el.opacity(t).mt(px(8.0 * (1.0 - t))),
                ),
        )
}

pub struct SettingsPageData {
    pub palette: UiPalette,
    pub language: Language,
    pub language_select_open: bool,
    pub animations: bool,
    pub restore_previous_tabs: bool,
    pub auto_hide_tabs: bool,
    pub settings_path: String,
}

pub struct SettingsPageActions {
    pub on_toggle_language_select: ClickHandler,
    pub on_dismiss_language_select: SelectDismissHandler,
    pub on_select_language: LanguageSelectHandler,
    pub on_toggle_animations: ClickHandler,
    pub on_toggle_restore_tabs: ClickHandler,
    pub on_toggle_auto_hide: ClickHandler,
    pub on_open_settings_file: ClickHandler,
}

pub fn render_settings_page(
    data: SettingsPageData,
    actions: SettingsPageActions,
) -> impl IntoElement {
    let SettingsPageData {
        palette,
        language,
        language_select_open,
        animations,
        restore_previous_tabs,
        auto_hide_tabs,
        settings_path,
    } = data;
    let SettingsPageActions {
        on_toggle_language_select,
        on_dismiss_language_select,
        on_select_language,
        on_toggle_animations,
        on_toggle_restore_tabs,
        on_toggle_auto_hide,
        on_open_settings_file,
    } = actions;
    let s = language.strings();

    let mut language_control = Select::new("setting-language-select", language_select_open)
        .palette(palette)
        .on_toggle(on_toggle_language_select)
        .on_dismiss(on_dismiss_language_select);
    for &candidate in Language::ALL {
        let opt_id = match candidate {
            Language::English => "setting-lang-en",
            Language::Russian => "setting-lang-ru",
        };
        let cb = on_select_language.clone();
        language_control = language_control.option(
            SelectOption::new(opt_id, candidate.autonym(), candidate == language)
                .on_click(move |_, window, cx| cb(&candidate, window, cx)),
        );
    }

    let body = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(
            div()
                .text_size(px(28.0))
                .line_height(px(36.0))
                .text_color(palette.text_strong)
                .child(s.settings_title),
        )
        .child(Divider::dialog().palette(palette))
        .child(SectionHeader::new(s.settings_section_general).palette(palette))
        .child(
            SettingRow::new(
                "setting-language",
                s.settings_language_title,
                language_control,
            )
            .description(s.settings_language_description)
            .palette(palette),
        )
        .child(
            SettingToggleRow::new(
                "setting-animations",
                s.settings_animations_title,
                animations,
            )
            .description(s.settings_animations_description)
            .palette(palette)
            .on_click(on_toggle_animations),
        )
        .child(
            SettingToggleRow::new(
                "setting-restore-previous-tabs",
                s.settings_restore_tabs_title,
                restore_previous_tabs,
            )
            .description(s.settings_restore_tabs_description)
            .palette(palette)
            .on_click(on_toggle_restore_tabs),
        )
        .child(SectionHeader::new(s.settings_section_tabs).palette(palette))
        .child(
            SettingToggleRow::new(
                "setting-auto-hide-tabs",
                s.settings_auto_hide_tabs_title,
                auto_hide_tabs,
            )
            .description(s.settings_auto_hide_tabs_description)
            .palette(palette)
            .on_click(on_toggle_auto_hide),
        )
        .child(
            div()
                .w_full()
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
                        .palette(palette)
                        .on_click(on_open_settings_file),
                ),
        );

    page_shell("page-enter-settings", palette, body)
}

pub const APP_AUTHOR_LABEL: &str = "Alexander Popov (AlexWayfer)";
pub const APP_AUTHOR_URL: &str = "https://github.com/AlexWayfer";
pub const ABOUT_KEY_VALUE_LABEL_WIDTH_PX: f32 = 132.0;

pub struct AboutPageData {
    pub palette: UiPalette,
    pub language: Language,
    pub app_name: String,
    pub version: String,
    pub author_label: String,
    pub engine_display: String,
    pub engine_source_label: Option<String>,
    pub profile_dir: String,
}

pub struct AboutPageActions {
    pub on_open_author_url: ClickHandler,
    pub on_open_engine_source_url: Option<ClickHandler>,
    pub on_open_profile_dir: ClickHandler,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AboutRowAction {
    None,
    AuthorUrl,
    EngineSourceUrl,
    ProfileDir,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct AboutRowSpec {
    label: &'static str,
    value: String,
    action: AboutRowAction,
}

fn about_page_row_specs(data: &AboutPageData) -> Vec<AboutRowSpec> {
    let s = data.language.strings();
    let mut rows = vec![
        AboutRowSpec {
            label: s.about_version_label,
            value: data.version.clone(),
            action: AboutRowAction::None,
        },
        AboutRowSpec {
            label: s.about_author_label,
            value: data.author_label.clone(),
            action: AboutRowAction::AuthorUrl,
        },
        AboutRowSpec {
            label: s.about_engine_label,
            value: data.engine_display.clone(),
            action: AboutRowAction::None,
        },
    ];
    if let Some(ref source_label) = data.engine_source_label
        && !source_label.is_empty()
    {
        rows.push(AboutRowSpec {
            label: s.about_engine_source_label,
            value: source_label.clone(),
            action: AboutRowAction::EngineSourceUrl,
        });
    }
    rows.push(AboutRowSpec {
        label: s.about_license_label,
        value: "MIT OR Apache-2.0".to_string(),
        action: AboutRowAction::None,
    });
    rows.push(AboutRowSpec {
        label: s.about_profile_label,
        value: data.profile_dir.clone(),
        action: AboutRowAction::ProfileDir,
    });
    rows
}

pub fn render_about_page(data: AboutPageData, actions: AboutPageActions) -> impl IntoElement {
    let row_specs = about_page_row_specs(&data);
    let AboutPageData {
        palette,
        language,
        app_name,
        ..
    } = data;
    let AboutPageActions {
        on_open_author_url,
        on_open_engine_source_url,
        on_open_profile_dir,
    } = actions;
    let mut on_author = Some(on_open_author_url);
    let mut on_engine_source = on_open_engine_source_url;
    let mut on_profile = Some(on_open_profile_dir);
    let s = language.strings();

    let mut rows_col = div().w_full().flex().flex_col().gap(px(10.0));
    for spec in row_specs {
        let base_row = KeyValueRow::new(spec.label, spec.value)
            .label_width(ABOUT_KEY_VALUE_LABEL_WIDTH_PX)
            .palette(palette);
        let row = match spec.action {
            AboutRowAction::None => base_row,
            AboutRowAction::AuthorUrl => {
                if let Some(cb) = on_author.take() {
                    base_row.link("about-author-link", cb)
                } else {
                    base_row
                }
            }
            AboutRowAction::EngineSourceUrl => {
                if let Some(cb) = on_engine_source.take() {
                    base_row.link("about-engine-source-link", cb)
                } else {
                    base_row
                }
            }
            AboutRowAction::ProfileDir => {
                if let Some(cb) = on_profile.take() {
                    base_row.link("about-profile-dir-link", cb)
                } else {
                    base_row
                }
            }
        };
        rows_col = rows_col.child(row);
    }

    let body = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(16.0))
                .when_some(about_header_app_icon(), |row, icon| row.child(icon))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(28.0))
                                .line_height(px(36.0))
                                .text_color(palette.text_strong)
                                .child(app_name),
                        )
                        .child(
                            div()
                                .text_size(px(15.0))
                                .line_height(px(22.0))
                                .text_color(palette.text_secondary)
                                .child(s.about_subtitle),
                        ),
                ),
        )
        .child(Divider::dialog().palette(palette))
        .child(rows_col);

    page_shell("page-enter-about", palette, body)
}

fn about_header_app_icon() -> Option<AppIcon> {
    Some(AppIcon::new(ABOUT_APP_ICON_SIZE_PX))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::SvgRenderer;
    use std::sync::Arc;

    #[test]
    fn about_page_header_includes_app_icon_matched_to_heading_block() {
        let icon = about_header_app_icon()
            .expect("expected About page header to include the application icon");
        // Heading block height is 36px title + 4px gap + 22px subtitle = 62px, paired with a 64px icon slot.
        assert_eq!(icon.size_px(), 64.0);

        let renderer = SvgRenderer::new(Arc::new(()));
        let image = icon
            .rasterize(1.0, &renderer)
            .expect("expected About page header icon to rasterize cleanly");
        assert_eq!(i32::from(image.size(0).width), 64);
        assert_eq!(i32::from(image.size(0).height), 64);

        for lang in Language::ALL {
            let _element = render_about_page(
                AboutPageData {
                    palette: UiPalette::dark(),
                    language: *lang,
                    app_name: "Vetra".to_string(),
                    version: "0.1.0".to_string(),
                    author_label: APP_AUTHOR_LABEL.to_string(),
                    engine_display: "CEF 158.0.7+g8900448 (Chromium 158.0.8127.108)".to_string(),
                    engine_source_label: Some("github.com/anomalyco/cef-builds".to_string()),
                    profile_dir: "D:\\Projects\\Vetra\\profile".to_string(),
                },
                AboutPageActions {
                    on_open_author_url: Box::new(|_, _, _| {}),
                    on_open_engine_source_url: Some(Box::new(|_, _, _| {})),
                    on_open_profile_dir: Box::new(|_, _, _| {}),
                },
            )
            .into_any_element();
        }
    }

    #[test]
    fn about_page_rows_include_version_author_cef_version_cef_source_license_and_profile() {
        let ru_data = AboutPageData {
            palette: UiPalette::dark(),
            language: Language::Russian,
            app_name: "Vetra".to_string(),
            version: "0.1.0".to_string(),
            author_label: APP_AUTHOR_LABEL.to_string(),
            engine_display: "CEF 158.0.7+g8900448 (Chromium 158.0.8127.108)".to_string(),
            engine_source_label: Some("github.com/anomalyco/cef-builds".to_string()),
            profile_dir: "D:\\Projects\\Vetra\\profile".to_string(),
        };
        let ru_rows = about_page_row_specs(&ru_data);
        assert_eq!(
            ru_rows,
            vec![
                AboutRowSpec {
                    label: "Версия:",
                    value: "0.1.0".to_string(),
                    action: AboutRowAction::None,
                },
                AboutRowSpec {
                    label: "Автор:",
                    value: "Alexander Popov (AlexWayfer)".to_string(),
                    action: AboutRowAction::AuthorUrl,
                },
                AboutRowSpec {
                    label: "Движок:",
                    value: "CEF 158.0.7+g8900448 (Chromium 158.0.8127.108)".to_string(),
                    action: AboutRowAction::None,
                },
                AboutRowSpec {
                    label: "Источник CEF:",
                    value: "github.com/anomalyco/cef-builds".to_string(),
                    action: AboutRowAction::EngineSourceUrl,
                },
                AboutRowSpec {
                    label: "Лицензия:",
                    value: "MIT OR Apache-2.0".to_string(),
                    action: AboutRowAction::None,
                },
                AboutRowSpec {
                    label: "Профиль:",
                    value: "D:\\Projects\\Vetra\\profile".to_string(),
                    action: AboutRowAction::ProfileDir,
                },
            ]
        );

        // Stub engine without an external CEF source cleanly omits the CEF source row.
        let stub_data = AboutPageData {
            language: Language::English,
            engine_display: "stub".to_string(),
            engine_source_label: None,
            ..ru_data
        };
        let en_rows = about_page_row_specs(&stub_data);
        assert_eq!(en_rows.len(), 5);
        assert_eq!(en_rows[1].label, "Author:");
        assert_eq!(en_rows[1].action, AboutRowAction::AuthorUrl);
        assert!(en_rows.iter().all(|r| r.label != "CEF source:"));
    }
}
