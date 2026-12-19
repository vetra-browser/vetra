use gpui::{
    Animation, AnimationExt, App, ClickEvent, IntoElement, MouseDownEvent, Window, div, prelude::*,
    px,
};
use std::rc::Rc;
use vetra_core::Language;

use crate::motion::{PAGE_ENTER_DURATION, m3_emphasized_decelerate};
use crate::widgets::{
    ClickHandler, Divider, KeyValueRow, SectionHeader, Select, SelectOption, SettingRow,
    SettingToggleRow, TextLink, UiPalette,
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

pub fn render_about_page(
    palette: UiPalette,
    language: Language,
    app_name: String,
    version: String,
    engine_name: String,
    profile_dir: String,
    on_open_profile_dir: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let s = language.strings();
    let body = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(
            div()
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
        )
        .child(Divider::dialog().palette(palette))
        .child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(KeyValueRow::new(s.about_version_label, version).palette(palette))
                .child(KeyValueRow::new(s.about_engine_label, engine_name).palette(palette))
                .child(
                    KeyValueRow::new(s.about_license_label, "MIT OR Apache-2.0").palette(palette),
                )
                .child(
                    KeyValueRow::new(s.about_profile_label, profile_dir)
                        .palette(palette)
                        .link("about-profile-dir-link", on_open_profile_dir),
                ),
        );

    page_shell("page-enter-about", palette, body)
}
