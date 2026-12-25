use gpui::{IntoElement, ScrollHandle, div, prelude::*, px};
use vetra_core::Language;

use super::{PageShellConfig, about_header_app_icon, page_shell};
use crate::widgets::{
    ClickHandler, Divider, KeyValueRow, LinkClickHandler, SmoothScrollHandle, TextLink, UiPalette,
};

pub const APP_AUTHOR_LABEL: &str = "Alexander Popov (AlexWayfer)";
pub const APP_AUTHOR_URL: &str = "https://github.com/AlexWayfer";
pub const ABOUT_KEY_VALUE_LABEL_WIDTH_PX: f32 = 132.0;

pub struct AboutPageData {
    pub palette: UiPalette,
    pub language: Language,
    pub scroll_handle: ScrollHandle,
    pub smooth_scroll: SmoothScrollHandle,
    pub overlay_scrollbars: bool,
    pub app_name: String,
    pub version: String,
    pub author_label: String,
    pub engine_display: String,
    pub profile_dir: String,
}

pub struct AboutPageActions {
    pub on_open_author_url: LinkClickHandler,
    pub on_open_profile_dir: ClickHandler,
    pub on_open_credits: LinkClickHandler,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AboutRowAction {
    None,
    AuthorUrl,
    ProfileDir,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AboutRowSpec {
    pub label: &'static str,
    pub value: String,
    pub action: AboutRowAction,
}

pub(super) fn about_page_row_specs(data: &AboutPageData) -> Vec<AboutRowSpec> {
    let s = data.language.strings();
    vec![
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
        AboutRowSpec {
            label: s.about_license_label,
            value: "MIT OR Apache-2.0".to_string(),
            action: AboutRowAction::None,
        },
        AboutRowSpec {
            label: s.about_profile_label,
            value: data.profile_dir.clone(),
            action: AboutRowAction::ProfileDir,
        },
    ]
}

pub fn render_about_page(data: AboutPageData, actions: AboutPageActions) -> impl IntoElement {
    let row_specs = about_page_row_specs(&data);
    let AboutPageData {
        palette,
        language,
        scroll_handle,
        smooth_scroll,
        overlay_scrollbars,
        app_name,
        ..
    } = data;
    let AboutPageActions {
        on_open_author_url,
        on_open_profile_dir,
        on_open_credits,
    } = actions;
    let mut on_author = Some(on_open_author_url);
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
                    base_row.url_link("about-author-link", cb)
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
        .child(rows_col)
        .child(Divider::dialog().palette(palette))
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .text_size(px(15.0))
                .line_height(px(22.0))
                .child(
                    TextLink::new("about-credits-link", s.about_credits_link)
                        .palette(palette)
                        .on_link_click(on_open_credits),
                ),
        );

    page_shell(
        PageShellConfig {
            scroll_id: "page-scroll-about",
            scrollbar_id: "page-scrollbar-about",
            scroll_handle,
            smooth_scroll,
            overlay_scrollbars,
            anim_id: "page-enter-about",
            palette,
        },
        body,
    )
}
