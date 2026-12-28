use gpui::{
    Animation, AnimationExt, IntoElement, RenderImage, SharedString, div, img, prelude::*, px,
};
use std::sync::Arc;
use vetra_core::{Language, TabId};

use super::about_header_app_icon;
use crate::motion::{PAGE_ENTER_DURATION, m3_emphasized_decelerate};
use crate::widgets::{Button, ClickHandler, IconGlyph, UiLabel, UiPalette, VectorIcon};

pub struct UnloadedTabPageData {
    pub tab_id: TabId,
    pub palette: UiPalette,
    pub language: Language,
    pub title: String,
    pub url: String,
    pub favicon: Option<Arc<RenderImage>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct UnloadedTabCardSpec {
    pub display_title: String,
    pub url_subtitle: Option<String>,
    pub description: &'static str,
    pub load_button_label: &'static str,
}

pub(super) fn unloaded_tab_card_spec(data: &UnloadedTabPageData) -> UnloadedTabCardSpec {
    let s = data.language.strings();
    let trimmed_title = data.title.trim();
    let trimmed_url = data.url.trim();
    let display_title = if !trimmed_title.is_empty() {
        trimmed_title.to_string()
    } else if !trimmed_url.is_empty() {
        trimmed_url.to_string()
    } else {
        s.new_tab.to_string()
    };
    let url_subtitle =
        (!trimmed_url.is_empty() && trimmed_url != display_title).then(|| trimmed_url.to_string());

    UnloadedTabCardSpec {
        display_title,
        url_subtitle,
        description: s.unloaded_tab_description,
        load_button_label: s.unloaded_tab_load_button,
    }
}

fn render_unloaded_tab_title_block(
    display_title: String,
    url_subtitle: Option<String>,
    favicon: Option<Arc<RenderImage>>,
    palette: &UiPalette,
) -> impl IntoElement + use<> {
    let leading_icon = if let Some(fav_img) = favicon {
        div()
            .w(px(20.0))
            .h(px(20.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .child(img(fav_img).w(px(18.0)).h(px(18.0)).opacity(0.82))
    } else {
        div()
            .w(px(20.0))
            .h(px(20.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .text_color(palette.text_muted)
            .child(VectorIcon::new(IconGlyph::Globe).size(18.0))
    };

    let mut title_block = div()
        .w_full()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(leading_icon)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .truncate()
                        .text_size(px(20.0))
                        .line_height(px(28.0))
                        .text_color(palette.text_strong)
                        .child(UiLabel::new(SharedString::from(display_title))),
                ),
        );
    if let Some(url_text) = url_subtitle {
        title_block = title_block.child(
            div()
                .w_full()
                .min_w(px(0.0))
                .truncate()
                .text_size(px(14.0))
                .line_height(px(20.0))
                .text_color(palette.text_subtle)
                .child(UiLabel::new(SharedString::from(url_text))),
        );
    }
    title_block
}

pub fn render_unloaded_tab_page(
    data: UnloadedTabPageData,
    on_load: ClickHandler,
) -> impl IntoElement {
    let spec = unloaded_tab_card_spec(&data);
    let UnloadedTabPageData {
        tab_id,
        palette,
        favicon,
        ..
    } = data;

    let card = div()
        .w_full()
        .max_w(px(460.0))
        .px(px(28.0))
        .py(px(24.0))
        .flex()
        .flex_col()
        .gap(px(14.0))
        .bg(palette.card_bg)
        .border_1()
        .border_color(palette.card_border)
        .rounded(px(12.0))
        .child(render_unloaded_tab_title_block(
            spec.display_title,
            spec.url_subtitle,
            favicon,
            &palette,
        ))
        .child(
            div()
                .w_full()
                .text_size(px(14.0))
                .line_height(px(20.0))
                .text_color(palette.text_muted)
                .child(spec.description),
        )
        .child(
            div().pt(px(4.0)).flex().flex_row().items_center().child(
                Button::new(("unloaded-tab-load-btn", tab_id.0), spec.load_button_label)
                    .primary()
                    .icon(IconGlyph::RotateCw)
                    .palette(palette)
                    .on_click(on_load),
            ),
        )
        .with_animation(
            ("unloaded-tab-card-enter", tab_id.0),
            Animation::new(PAGE_ENTER_DURATION).with_easing(m3_emphasized_decelerate),
            |el, t| el.opacity(t).mt(px(8.0 * (1.0 - t))),
        );

    div()
        .id(("unloaded-tab-page", tab_id.0))
        .size_full()
        .px(px(24.0))
        .py(px(24.0))
        .flex()
        .items_center()
        .justify_center()
        .bg(palette.window_bg)
        .text_color(palette.text_primary)
        .child(card)
}

pub struct NewTabPageData {
    pub palette: UiPalette,
    pub app_name: String,
    pub is_anonymous: bool,
    pub language: Language,
}

pub fn render_new_tab_page(data: NewTabPageData) -> impl IntoElement {
    let NewTabPageData {
        palette,
        app_name,
        is_anonymous,
        language,
    } = data;

    let center_content = if is_anonymous {
        let s = language.strings();
        div()
            .pb(px(48.0))
            .max_w(px(520.0))
            .px(px(24.0))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(16.0))
            .child(
                div()
                    .w(px(64.0))
                    .h(px(64.0))
                    .rounded(px(16.0))
                    .bg(palette.card_bg)
                    .border_1()
                    .border_color(palette.card_border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(palette.accent_border)
                    .child(VectorIcon::new(IconGlyph::HatGlasses).size(34.0)),
            )
            .child(
                div()
                    .text_size(px(28.0))
                    .line_height(px(36.0))
                    .text_color(palette.text_strong)
                    .child(s.anonymous_window_title),
            )
            .child(
                div()
                    .text_size(px(15.0))
                    .line_height(px(22.0))
                    .text_color(palette.text_muted)
                    .text_center()
                    .child(s.anonymous_new_tab_subtitle),
            )
            .with_animation(
                "page-enter-newtab-anonymous",
                Animation::new(PAGE_ENTER_DURATION).with_easing(m3_emphasized_decelerate),
                |el, t| el.opacity(t).mt(px(10.0 * (1.0 - t))),
            )
    } else {
        div()
            .pb(px(48.0))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(14.0))
            .child(about_header_app_icon())
            .child(
                div()
                    .text_size(px(30.0))
                    .line_height(px(38.0))
                    .text_color(palette.text_strong)
                    .child(app_name),
            )
            .with_animation(
                "page-enter-newtab",
                Animation::new(PAGE_ENTER_DURATION).with_easing(m3_emphasized_decelerate),
                |el, t| el.opacity(t).mt(px(10.0 * (1.0 - t))),
            )
    };

    div()
        .relative()
        .size_full()
        .bg(palette.window_bg)
        .text_color(palette.text_primary)
        .flex()
        .items_center()
        .justify_center()
        .child(center_content)
}
