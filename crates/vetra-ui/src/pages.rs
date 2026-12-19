use gpui::{App, ClickEvent, IntoElement, Window, div, prelude::*, px};

use crate::widgets::{
    CaptionText, Divider, KeyValueRow, SectionHeader, SettingToggleRow, UiPalette,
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
                .max_w(px(680.0))
                .px(px(32.0))
                .py(px(28.0))
                .flex()
                .flex_col()
                .gap(px(16.0))
                .child(content),
        )
}

pub fn render_settings_page(
    palette: UiPalette,
    auto_hide_tabs: bool,
    settings_path: String,
    on_toggle_auto_hide: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let body = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(
            div()
                .text_size(px(22.0))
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
        .child(CaptionText::new(format!("Файл настроек: {settings_path}")).palette(palette));

    page_shell(palette, body)
}

pub fn render_about_page(
    palette: UiPalette,
    app_name: String,
    version: String,
    engine_name: String,
    profile_dir: String,
) -> impl IntoElement {
    let body = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(24.0))
                        .text_color(palette.text_strong)
                        .child(app_name),
                )
                .child(
                    div()
                        .text_size(px(13.0))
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
                .gap(px(8.0))
                .child(KeyValueRow::new("Версия:", version).palette(palette))
                .child(KeyValueRow::new("Движок:", engine_name).palette(palette))
                .child(KeyValueRow::new("Лицензия:", "MIT OR Apache-2.0").palette(palette))
                .child(KeyValueRow::new("Профиль:", profile_dir).palette(palette)),
        );

    page_shell(palette, body)
}
