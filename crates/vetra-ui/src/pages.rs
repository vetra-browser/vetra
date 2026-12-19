use gpui::{App, ClickEvent, IntoElement, Window, div, prelude::*, px};

use crate::widgets::{
    Divider, KeyValueRow, SectionHeader, SettingToggleRow, TextLink, UiPalette,
};

fn page_shell(palette: UiPalette, content: impl IntoElement) -> impl IntoElement {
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
                .child(content),
        )
}

pub fn render_settings_page(
    palette: UiPalette,
    auto_hide_tabs: bool,
    settings_path: String,
    on_toggle_auto_hide: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_open_settings_file: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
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
                .child("Настройки"),
        )
        .child(Divider::dialog().palette(palette))
        .child(SectionHeader::new("Вкладки и панели").palette(palette))
        .child(
            SettingToggleRow::new(
                "setting-auto-hide-tabs",
                "Автосворачивание панели вкладок",
                auto_hide_tabs,
            )
            .description("Скрывает панель вкладок, когда курсор уходит от верхнего края окна")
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
                        .child("Файл настроек:"),
                )
                .child(
                    TextLink::new("settings-file-link", settings_path)
                        .palette(palette)
                        .on_click(on_open_settings_file),
                ),
        );

    page_shell(palette, body)
}

pub fn render_about_page(
    palette: UiPalette,
    app_name: String,
    version: String,
    engine_name: String,
    profile_dir: String,
    on_open_profile_dir: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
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
                        .child("Нативный браузер на Rust и GPUI"),
                ),
        )
        .child(Divider::dialog().palette(palette))
        .child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(KeyValueRow::new("Версия:", version).palette(palette))
                .child(KeyValueRow::new("Движок:", engine_name).palette(palette))
                .child(KeyValueRow::new("Лицензия:", "MIT OR Apache-2.0").palette(palette))
                .child(
                    KeyValueRow::new("Профиль:", profile_dir)
                        .palette(palette)
                        .link("about-profile-dir-link", on_open_profile_dir),
                ),
        );

    page_shell(palette, body)
}
