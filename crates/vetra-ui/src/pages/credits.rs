use gpui::{IntoElement, ScrollHandle, SharedString, div, prelude::*, px};
use std::collections::HashSet;
use vetra_core::Language;

use super::{OpenUrlHandler, PageShellConfig, ToggleSectionHandler, page_shell};
use crate::credits_data::{
    FeaturedComponentSpec, STANDARD_LICENSE_TEXTS, THIRD_PARTY_CRATES, build_featured_components,
};
use crate::motion::{InteractiveMotion, apply_press_tint, lerp_hsla, spatial_fast_spring};
use crate::widgets::{
    AnimatedCollapse, DisclosureCard, Divider, IconGlyph, LicenseNoticeBox, SectionHeader,
    SmoothScrollHandle, TextLink, UiPalette, VectorIcon,
};

pub struct CreditsPageData {
    pub palette: UiPalette,
    pub language: Language,
    pub scroll_handle: ScrollHandle,
    pub smooth_scroll: SmoothScrollHandle,
    pub overlay_scrollbars: bool,
    pub engine_display: String,
    pub engine_source_label: Option<String>,
    pub engine_source_url: Option<String>,
    pub has_live_cef_pages: bool,
    pub expanded_ids: HashSet<String>,
}

pub struct CreditsPageActions {
    pub on_open_url: OpenUrlHandler,
    pub on_toggle_section: ToggleSectionHandler,
}

fn render_featured_component_card(
    spec: FeaturedComponentSpec,
    expanded: bool,
    show_license_label: &'static str,
    palette: &UiPalette,
    on_open_url: &OpenUrlHandler,
    on_toggle_section: &ToggleSectionHandler,
) -> impl IntoElement {
    let palette = *palette;
    let toggle_key = format!("featured-{}", spec.id);
    let toggle_btn_id = SharedString::from(format!("credits-toggle-{}", spec.id));
    let reveal_anim_id = SharedString::from(format!("credits-reveal-{}", spec.id));

    let mut links_row = div()
        .w_full()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_x(px(16.0))
        .gap_y(px(6.0))
        .text_size(px(14.0))
        .line_height(px(20.0));

    for link in spec.links {
        let target_url = link.target_url;
        let open_cb = on_open_url.clone();
        let link_el = TextLink::new(link.id, link.label)
            .palette(palette)
            .on_link_click(move |&disp, window, cx| {
                open_cb(&(target_url.clone(), disp), window, cx);
            });

        if let Some(prefix) = link.prefix {
            links_row = links_row.child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(5.0))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(palette.text_muted)
                            .child(prefix),
                    )
                    .child(link_el),
            );
        } else {
            links_row = links_row.child(link_el);
        }
    }

    let toggle_cb = on_toggle_section.clone();
    let toggle_key_for_click = toggle_key;
    let toggle_btn_id_inner = toggle_btn_id.clone();
    let license_toggle = InteractiveMotion::new(toggle_btn_id, move |frame| {
        let cur_bg = apply_press_tint(
            lerp_hsla(palette.control_bg, palette.control_hover_bg, frame.hover),
            frame.press,
        );
        let cur_border = lerp_hsla(
            palette.control_border,
            palette.card_hover_border,
            frame.hover.max(frame.active * 0.5),
        );
        let cur_fg = lerp_hsla(palette.text_secondary, palette.text_strong, frame.hover);
        let chevron_angle = frame.active * std::f32::consts::PI;

        div()
            .id(toggle_btn_id_inner)
            .px(px(10.0))
            .py(px(4.0))
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .rounded(px(6.0))
            .bg(cur_bg)
            .border_1()
            .border_color(cur_border)
            .text_size(px(14.0))
            .line_height(px(20.0))
            .text_color(cur_fg)
            .child(show_license_label)
            .child(
                VectorIcon::new(IconGlyph::ChevronDown)
                    .size(14.0)
                    .color(cur_fg)
                    .rotate(chevron_angle),
            )
            .on_click(move |_, window, cx| toggle_cb(&toggle_key_for_click, window, cx))
    })
    .active(expanded)
    .active_spring(Some(spatial_fast_spring()));

    let mut upper = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(16.0))
                        .line_height(px(22.0))
                        .text_color(palette.text_strong)
                        .child(spec.title),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .px(px(9.0))
                        .py(px(2.0))
                        .rounded(px(6.0))
                        .bg(palette.control_bg)
                        .border_1()
                        .border_color(palette.control_border)
                        .text_size(px(14.0))
                        .line_height(px(20.0))
                        .text_color(palette.text_secondary)
                        .child(spec.license_badge),
                ),
        )
        .child(
            div()
                .w_full()
                .min_w(px(0.0))
                .text_size(px(14.0))
                .line_height(px(20.0))
                .text_color(palette.text_secondary)
                .child(spec.description),
        )
        .child(links_row);

    if let Some(note) = spec.note {
        upper = upper.child(
            div()
                .w_full()
                .min_w(px(0.0))
                .text_size(px(14.0))
                .line_height(px(20.0))
                .text_color(palette.text_muted)
                .child(note),
        );
    }

    upper = upper.child(div().w_full().flex().flex_row().child(license_toggle));

    let lic_text = spec.license_text;
    div()
        .w_full()
        .px(px(16.0))
        .py(px(14.0))
        .flex()
        .flex_col()
        .rounded(px(10.0))
        .bg(palette.card_bg)
        .border_1()
        .border_color(if expanded {
            palette.card_hover_border
        } else {
            palette.card_border
        })
        .child(upper)
        .child(
            AnimatedCollapse::new(reveal_anim_id, expanded, move || {
                LicenseNoticeBox::new(lic_text).palette(palette)
            })
            .top_gap_px(10.0),
        )
}

pub fn render_credits_page(data: CreditsPageData, actions: CreditsPageActions) -> impl IntoElement {
    let CreditsPageData {
        palette,
        language,
        scroll_handle,
        smooth_scroll,
        overlay_scrollbars,
        engine_display,
        engine_source_label,
        engine_source_url,
        has_live_cef_pages,
        expanded_ids,
    } = data;
    let CreditsPageActions {
        on_open_url,
        on_toggle_section,
    } = actions;
    let s = language.strings();

    let featured = build_featured_components(
        language,
        &engine_display,
        engine_source_label.as_deref(),
        engine_source_url.as_deref(),
        has_live_cef_pages,
    );

    let mut featured_col = div().w_full().flex().flex_col().gap(px(12.0));
    for spec in featured {
        let is_open = expanded_ids.contains(&format!("featured-{}", spec.id));
        featured_col = featured_col.child(render_featured_component_card(
            spec,
            is_open,
            s.credits_show_license,
            &palette,
            &on_open_url,
            &on_toggle_section,
        ));
    }

    let all_crates_open = expanded_ids.contains("spoiler-all-crates");
    let toggle_crates_cb = on_toggle_section.clone();
    let open_url_crates = on_open_url.clone();
    let all_crates_badge = THIRD_PARTY_CRATES.len().to_string();
    let all_crates_card = DisclosureCard::new(
        "credits-spoiler-all-crates",
        s.credits_all_rust_crates_prefix,
        all_crates_open,
    )
    .badge(all_crates_badge)
    .palette(palette)
    .on_toggle(move |_, window, cx| toggle_crates_cb("spoiler-all-crates", window, cx))
    .body_fn(move || {
        let mut crates_list = div().w_full().flex().flex_col().gap(px(10.0));
        for (idx, pkg) in THIRD_PARTY_CRATES.iter().enumerate() {
            if idx > 0 {
                crates_list = crates_list.child(Divider::dialog().palette(palette));
            }
            let open_cb = open_url_crates.clone();
            let pkg_url = pkg.url;
            let link_id = SharedString::from(format!("crate-link-{idx}"));
            let label = format!("{} {}", pkg.name, pkg.version);

            let mut item = div().w_full().flex().flex_col().gap(px(4.0)).child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .text_size(px(14.0))
                    .line_height(px(20.0))
                    .child(
                        TextLink::new(link_id, label)
                            .palette(palette)
                            .on_link_click(move |&disp, window, cx| {
                                open_cb(&(pkg_url.to_string(), disp), window, cx);
                            }),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(palette.text_secondary)
                            .child(pkg.license),
                    ),
            );

            if !pkg.notice.is_empty() {
                item = item.child(
                    div()
                        .w_full()
                        .min_w(px(0.0))
                        .text_size(px(14.0))
                        .line_height(px(20.0))
                        .text_color(palette.text_muted)
                        .child(pkg.notice),
                );
            }
            crates_list = crates_list.child(item);
        }
        crates_list
    });

    let std_licenses_open = expanded_ids.contains("spoiler-standard-licenses");
    let toggle_std_cb = on_toggle_section.clone();
    let toggle_sub_root = on_toggle_section.clone();
    let expanded_sub = expanded_ids.clone();
    let std_licenses_card = DisclosureCard::new(
        "credits-spoiler-standard-licenses",
        s.credits_standard_licenses_title,
        std_licenses_open,
    )
    .badge(STANDARD_LICENSE_TEXTS.len().to_string())
    .palette(palette)
    .on_toggle(move |_, window, cx| toggle_std_cb("spoiler-standard-licenses", window, cx))
    .body_fn(move || {
        let mut std_col = div().w_full().flex().flex_col().gap(px(10.0));
        for lic in STANDARD_LICENSE_TEXTS {
            let section_key = format!("std-lic-{}", lic.id);
            let sub_open = expanded_sub.contains(&section_key);
            let sub_toggle = toggle_sub_root.clone();
            let card_id = SharedString::from(format!("credits-std-lic-{}", lic.id));
            let lic_text = lic.text;
            let sub_card = DisclosureCard::new(card_id, lic.title, sub_open)
                .palette(palette)
                .on_toggle(move |_, window, cx| sub_toggle(&section_key, window, cx))
                .body_fn(move || LicenseNoticeBox::new(lic_text).palette(palette));
            std_col = std_col.child(sub_card);
        }
        std_col
    });

    let body = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(28.0))
                        .line_height(px(36.0))
                        .text_color(palette.text_strong)
                        .child(s.credits_title),
                )
                .child(
                    div()
                        .text_size(px(15.0))
                        .line_height(px(22.0))
                        .text_color(palette.text_secondary)
                        .child(s.credits_subtitle),
                ),
        )
        .child(Divider::dialog().palette(palette))
        .child(SectionHeader::new(s.credits_section_core).palette(palette))
        .child(featured_col)
        .child(SectionHeader::new(s.credits_section_all_libraries).palette(palette))
        .child(all_crates_card)
        .child(std_licenses_card);

    page_shell(
        PageShellConfig {
            scroll_id: "page-scroll-credits",
            scrollbar_id: "page-scrollbar-credits",
            scroll_handle,
            smooth_scroll,
            overlay_scrollbars,
            anim_id: "page-enter-credits",
            palette,
        },
        body,
    )
}
