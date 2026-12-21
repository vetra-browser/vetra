use gpui::{
    Animation, AnimationExt, App, IntoElement, MouseDownEvent, RenderImage, ScrollHandle,
    SharedString, Window, div, img, prelude::*, px,
};
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use vetra_core::{
    Language, TAB_MAX_WIDTH_LOWER_PX, TAB_MAX_WIDTH_UPPER_PX, TAB_MIN_WIDTH_LOWER_PX,
    TAB_MIN_WIDTH_UPPER_PX, TabId, TabMinWidth,
};

use crate::credits_data::{
    FeaturedComponentSpec, STANDARD_LICENSE_TEXTS, THIRD_PARTY_CRATES, build_featured_components,
};
use crate::motion::{
    InteractiveMotion, PAGE_ENTER_DURATION, POPUP_ENTER_DURATION, apply_press_tint, lerp_hsla,
    m3_emphasized_decelerate, spatial_fast_spring,
};
use crate::widgets::{
    ABOUT_APP_ICON_SIZE_PX, AppIcon, Button, ClickHandler, DisclosureCard, Divider,
    FLUENT_SCROLLBAR_THICKNESS_PX, IconGlyph, KeyValueRow, LicenseNoticeBox, SectionHeader, Select,
    SelectOption, SettingRow, SettingToggleRow, Slider, SliderChangeHandler, SmoothScrollHandle,
    TextLink, UiLabel, UiPalette, VectorIcon, VerticalScrollbar,
};

pub type SelectDismissHandler = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;
pub type LanguageSelectHandler = Rc<dyn Fn(&Language, &mut Window, &mut App)>;
pub type OpenUrlHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;
pub type ToggleSectionHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;

struct PageShellConfig {
    scroll_id: &'static str,
    scrollbar_id: &'static str,
    scroll_handle: ScrollHandle,
    smooth_scroll: SmoothScrollHandle,
    overlay_scrollbars: bool,
    anim_id: &'static str,
    palette: UiPalette,
}

fn page_shell(cfg: PageShellConfig, content: impl IntoElement) -> impl IntoElement {
    let mut scroll_col = div()
        .id(cfg.scroll_id)
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .overflow_y_scroll()
        .track_scroll(&cfg.scroll_handle)
        .on_scroll(|_, window, _| window.refresh());
    if !cfg.overlay_scrollbars {
        scroll_col = scroll_col.pr(px(FLUENT_SCROLLBAR_THICKNESS_PX));
    }

    div()
        .relative()
        .size_full()
        .bg(cfg.palette.window_bg)
        .text_color(cfg.palette.text_primary)
        .child(
            scroll_col.child(
                div()
                    .w_full()
                    .max_w(px(760.0))
                    .flex_shrink_0()
                    .px(px(36.0))
                    .py(px(32.0))
                    .flex()
                    .flex_col()
                    .gap(px(18.0))
                    .child(content)
                    .with_animation(
                        cfg.anim_id,
                        Animation::new(PAGE_ENTER_DURATION).with_easing(m3_emphasized_decelerate),
                        |el, t| el.opacity(t).mt(px(8.0 * (1.0 - t))),
                    ),
            ),
        )
        .child(
            VerticalScrollbar::new(cfg.scrollbar_id, cfg.scroll_handle)
                .smooth_scroll(cfg.smooth_scroll)
                .overlay(cfg.overlay_scrollbars)
                .palette(cfg.palette),
        )
}

pub struct SettingsPageData {
    pub palette: UiPalette,
    pub language: Language,
    pub scroll_handle: ScrollHandle,
    pub smooth_scroll: SmoothScrollHandle,
    pub overlay_scrollbars: bool,
    pub language_select_open: bool,
    pub animations: bool,
    pub restore_previous_tabs: bool,
    pub auto_hide_tabs: bool,
    pub auto_load_unloaded_tabs: bool,
    pub tab_min_width_lower_px: u16,
    pub tab_min_width: TabMinWidth,
    pub tab_max_width_px: u16,
    pub settings_path: String,
}

pub struct SettingsPageActions {
    pub on_toggle_language_select: ClickHandler,
    pub on_dismiss_language_select: SelectDismissHandler,
    pub on_select_language: LanguageSelectHandler,
    pub on_toggle_animations: ClickHandler,
    pub on_toggle_restore_tabs: ClickHandler,
    pub on_toggle_auto_hide: ClickHandler,
    pub on_toggle_auto_load_unloaded: ClickHandler,
    pub on_change_tab_min_width: SliderChangeHandler,
    pub on_change_tab_max_width: SliderChangeHandler,
    pub on_open_settings_file: ClickHandler,
}

pub fn render_settings_page(
    data: SettingsPageData,
    actions: SettingsPageActions,
) -> impl IntoElement {
    let SettingsPageData {
        palette,
        language,
        scroll_handle,
        smooth_scroll,
        overlay_scrollbars,
        language_select_open,
        animations,
        restore_previous_tabs,
        auto_hide_tabs,
        auto_load_unloaded_tabs,
        tab_min_width_lower_px,
        tab_min_width,
        tab_max_width_px,
        settings_path,
    } = data;
    let SettingsPageActions {
        on_toggle_language_select,
        on_dismiss_language_select,
        on_select_language,
        on_toggle_animations,
        on_toggle_restore_tabs,
        on_toggle_auto_hide,
        on_toggle_auto_load_unloaded,
        on_change_tab_min_width,
        on_change_tab_max_width,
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

    let min_lower = tab_min_width_lower_px.clamp(TAB_MIN_WIDTH_LOWER_PX, TAB_MAX_WIDTH_UPPER_PX);
    let min_upper = TAB_MIN_WIDTH_UPPER_PX.max(min_lower);
    let max_lower = min_lower.max(TAB_MAX_WIDTH_LOWER_PX);
    let shown_min_width_px = tab_min_width
        .resolve_px(min_lower)
        .clamp(min_lower, min_upper);
    let shown_max_width_px = tab_max_width_px
        .max(shown_min_width_px)
        .clamp(max_lower, TAB_MAX_WIDTH_UPPER_PX);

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
            SettingToggleRow::new(
                "setting-auto-load-unloaded-tabs",
                s.settings_auto_load_unloaded_tabs_title,
                auto_load_unloaded_tabs,
            )
            .description(s.settings_auto_load_unloaded_tabs_description)
            .palette(palette)
            .on_click(on_toggle_auto_load_unloaded),
        )
        .child(
            SettingRow::new(
                "setting-tab-min-width",
                s.settings_tab_min_width_title,
                Slider::new(
                    "setting-tab-min-width-slider",
                    shown_min_width_px,
                    min_lower,
                    min_upper,
                )
                .unit(s.settings_px_unit)
                .min_label(s.settings_tab_min_width_auto)
                .palette(palette)
                .on_change(on_change_tab_min_width),
            )
            .description(s.settings_tab_min_width_description)
            .palette(palette),
        )
        .child(
            SettingRow::new(
                "setting-tab-max-width",
                s.settings_tab_max_width_title,
                Slider::new(
                    "setting-tab-max-width-slider",
                    shown_max_width_px,
                    max_lower,
                    TAB_MAX_WIDTH_UPPER_PX,
                )
                .unit(s.settings_px_unit)
                .palette(palette)
                .on_change(on_change_tab_max_width),
            )
            .description(s.settings_tab_max_width_description)
            .palette(palette),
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

    page_shell(
        PageShellConfig {
            scroll_id: "page-scroll-settings",
            scrollbar_id: "page-scrollbar-settings",
            scroll_handle,
            smooth_scroll,
            overlay_scrollbars,
            anim_id: "page-enter-settings",
            palette,
        },
        body,
    )
}

pub struct UnloadedTabPageData {
    pub tab_id: TabId,
    pub palette: UiPalette,
    pub language: Language,
    pub title: String,
    pub url: String,
    pub favicon: Option<Arc<RenderImage>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct UnloadedTabCardSpec {
    display_title: String,
    url_subtitle: Option<String>,
    description: &'static str,
    load_button_label: &'static str,
}

fn unloaded_tab_card_spec(data: &UnloadedTabPageData) -> UnloadedTabCardSpec {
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
                        .child(UiLabel::new(SharedString::from(spec.display_title))),
                ),
        );
    if let Some(url_text) = spec.url_subtitle {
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
        .child(title_block)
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
    pub on_open_author_url: ClickHandler,
    pub on_open_profile_dir: ClickHandler,
    pub on_open_credits: ClickHandler,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AboutRowAction {
    None,
    AuthorUrl,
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
                    base_row.link("about-author-link", cb)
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
                        .on_click(on_open_credits),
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

fn about_header_app_icon() -> Option<AppIcon> {
    Some(AppIcon::new(ABOUT_APP_ICON_SIZE_PX))
}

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
    palette: UiPalette,
    on_open_url: &OpenUrlHandler,
    on_toggle_section: &ToggleSectionHandler,
) -> impl IntoElement {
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
            .on_click(move |_, window, cx| open_cb(&target_url, window, cx));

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

    let mut card = div()
        .w_full()
        .px(px(16.0))
        .py(px(14.0))
        .flex()
        .flex_col()
        .gap(px(10.0))
        .rounded(px(10.0))
        .bg(palette.card_bg)
        .border_1()
        .border_color(if expanded {
            palette.card_hover_border
        } else {
            palette.card_border
        })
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
        card = card.child(
            div()
                .w_full()
                .min_w(px(0.0))
                .text_size(px(14.0))
                .line_height(px(20.0))
                .text_color(palette.text_muted)
                .child(note),
        );
    }

    card = card.child(div().w_full().flex().flex_row().child(license_toggle));

    if expanded {
        card = card.child(
            div()
                .w_full()
                .child(LicenseNoticeBox::new(spec.license_text).palette(palette))
                .with_animation(
                    reveal_anim_id,
                    Animation::new(POPUP_ENTER_DURATION).with_easing(m3_emphasized_decelerate),
                    |el, t| el.opacity(t).mt(px(-4.0 * (1.0 - t))),
                ),
        );
    }

    card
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
            palette,
            &on_open_url,
            &on_toggle_section,
        ));
    }

    let all_crates_open = expanded_ids.contains("spoiler-all-crates");
    let toggle_crates_cb = on_toggle_section.clone();
    let all_crates_badge = THIRD_PARTY_CRATES.len().to_string();
    let mut all_crates_card = DisclosureCard::new(
        "credits-spoiler-all-crates",
        s.credits_all_rust_crates_prefix,
        all_crates_open,
    )
    .badge(all_crates_badge)
    .palette(palette)
    .on_toggle(move |_, window, cx| toggle_crates_cb("spoiler-all-crates", window, cx));

    if all_crates_open {
        let mut crates_list = div().w_full().flex().flex_col().gap(px(10.0));
        for (idx, pkg) in THIRD_PARTY_CRATES.iter().enumerate() {
            if idx > 0 {
                crates_list = crates_list.child(Divider::dialog().palette(palette));
            }
            let open_cb = on_open_url.clone();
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
                            .on_click(move |_, window, cx| open_cb(pkg_url, window, cx)),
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
        all_crates_card = all_crates_card.body(crates_list);
    }

    let std_licenses_open = expanded_ids.contains("spoiler-standard-licenses");
    let toggle_std_cb = on_toggle_section.clone();
    let mut std_licenses_card = DisclosureCard::new(
        "credits-spoiler-standard-licenses",
        s.credits_standard_licenses_title,
        std_licenses_open,
    )
    .badge(STANDARD_LICENSE_TEXTS.len().to_string())
    .palette(palette)
    .on_toggle(move |_, window, cx| toggle_std_cb("spoiler-standard-licenses", window, cx));

    if std_licenses_open {
        let mut std_col = div().w_full().flex().flex_col().gap(px(10.0));
        for lic in STANDARD_LICENSE_TEXTS {
            let section_key = format!("std-lic-{}", lic.id);
            let sub_open = expanded_ids.contains(&section_key);
            let sub_toggle = on_toggle_section.clone();
            let card_id = SharedString::from(format!("credits-std-lic-{}", lic.id));
            let mut sub_card = DisclosureCard::new(card_id, lic.title, sub_open)
                .palette(palette)
                .on_toggle(move |_, window, cx| sub_toggle(&section_key, window, cx));
            if sub_open {
                sub_card = sub_card.body(LicenseNoticeBox::new(lic.text).palette(palette));
            }
            std_col = std_col.child(sub_card);
        }
        std_licenses_card = std_licenses_card.body(std_col);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::new_smooth_scroll_handle;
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
                    scroll_handle: ScrollHandle::new(),
                    smooth_scroll: new_smooth_scroll_handle(),
                    overlay_scrollbars: false,
                    app_name: "Vetra".to_string(),
                    version: "0.1.0".to_string(),
                    author_label: APP_AUTHOR_LABEL.to_string(),
                    engine_display: "CEF 158.0.7+g8900448 (Chromium 158.0.8127.108)".to_string(),
                    profile_dir: "D:\\Projects\\Vetra\\profile".to_string(),
                },
                AboutPageActions {
                    on_open_author_url: Box::new(|_, _, _| {}),
                    on_open_profile_dir: Box::new(|_, _, _| {}),
                    on_open_credits: Box::new(|_, _, _| {}),
                },
            )
            .into_any_element();
        }
    }

    #[test]
    fn about_page_rows_include_version_author_engine_license_profile_and_move_cef_source_to_credits()
     {
        let ru_data = AboutPageData {
            palette: UiPalette::dark(),
            language: Language::Russian,
            scroll_handle: ScrollHandle::new(),
            smooth_scroll: new_smooth_scroll_handle(),
            overlay_scrollbars: false,
            app_name: "Vetra".to_string(),
            version: "0.1.0".to_string(),
            author_label: APP_AUTHOR_LABEL.to_string(),
            engine_display: "CEF 158.0.7+g8900448 (Chromium 158.0.8127.108)".to_string(),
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
    }

    #[test]
    fn credits_page_renders_collapsed_and_expanded_sections_across_all_languages() {
        let mut expanded = HashSet::new();
        expanded.insert("featured-cef".to_string());
        expanded.insert("featured-lucide".to_string());
        expanded.insert("spoiler-all-crates".to_string());
        expanded.insert("spoiler-standard-licenses".to_string());
        expanded.insert("std-lic-mit".to_string());

        for lang in Language::ALL {
            for current_expanded in [HashSet::new(), expanded.clone()] {
                let _element = render_credits_page(
                    CreditsPageData {
                        palette: UiPalette::dark(),
                        language: *lang,
                        scroll_handle: ScrollHandle::new(),
                        smooth_scroll: new_smooth_scroll_handle(),
                        overlay_scrollbars: false,
                        engine_display: "CEF 158.0.7+g8900448 (Chromium 158.0.8127.108)"
                            .to_string(),
                        engine_source_label: Some(
                            "github.com/vetra-browser/cef-builds".to_string(),
                        ),
                        engine_source_url: Some(
                            "https://github.com/vetra-browser/cef-builds".to_string(),
                        ),
                        has_live_cef_pages: true,
                        expanded_ids: current_expanded,
                    },
                    CreditsPageActions {
                        on_open_url: Rc::new(|_, _, _| {}),
                        on_toggle_section: Rc::new(|_, _, _| {}),
                    },
                )
                .into_any_element();
            }
        }
    }

    #[test]
    fn unloaded_tab_placeholder_pairs_favicon_with_site_title_without_redundant_heading() {
        use super::{
            UnloadedTabCardSpec, UnloadedTabPageData, render_unloaded_tab_page,
            unloaded_tab_card_spec,
        };

        let ru_with_url = UnloadedTabPageData {
            tab_id: TabId(7),
            palette: UiPalette::dark(),
            language: Language::Russian,
            title: "Rust Programming Language".to_string(),
            url: "https://www.rust-lang.org".to_string(),
            favicon: None,
        };
        assert_eq!(
            unloaded_tab_card_spec(&ru_with_url),
            UnloadedTabCardSpec {
                display_title: "Rust Programming Language".to_string(),
                url_subtitle: Some("https://www.rust-lang.org".to_string()),
                description: "Страница выгружена из памяти. Загрузите её снова, когда она понадобится.",
                load_button_label: "Загрузить",
            }
        );

        let en_same_title_and_url = UnloadedTabPageData {
            tab_id: TabId(8),
            palette: UiPalette::dark(),
            language: Language::English,
            title: "https://example.com".to_string(),
            url: "https://example.com".to_string(),
            favicon: None,
        };
        assert_eq!(
            unloaded_tab_card_spec(&en_same_title_and_url),
            UnloadedTabCardSpec {
                display_title: "https://example.com".to_string(),
                url_subtitle: None,
                description: "This page was unloaded from memory. Load it again whenever you need it.",
                load_button_label: "Load",
            }
        );

        for lang in Language::ALL {
            for (title, url) in [
                ("Rust Programming Language", "https://www.rust-lang.org"),
                ("https://example.com", "https://example.com"),
                ("", ""),
            ] {
                let _el = render_unloaded_tab_page(
                    UnloadedTabPageData {
                        tab_id: TabId(7),
                        palette: UiPalette::dark(),
                        language: *lang,
                        title: title.to_string(),
                        url: url.to_string(),
                        favicon: None,
                    },
                    Box::new(|_, _, _| {}),
                )
                .into_any_element();
            }
        }
    }
}
