use gpui::{IntoElement, SharedString, div, prelude::*, px};
#[cfg(test)]
use vetra_core::UrlDisplayTone;
use vetra_core::{
    CloseTabActivation, IdleUnloadTimeout, Language, UrlDisplaySettings, UrlPart,
    UrlPartDisplayMode,
};

use super::types::{
    CloseTabActivationSelectHandler, IdleUnloadTimeoutSelectHandler, UrlPartModeSelectHandler,
    UrlPartToggleHandler, close_tab_activation_label, idle_unload_timeout_label, url_part_example,
    url_part_label, url_part_mode_label_for, url_part_select_id,
};
use super::{
    GroupResetSpec, render_group_header_with_reset, render_section_heading,
    settings_indented_row_collapse, settings_row_collapse,
};
use crate::motion::{InteractiveMotion, lerp_hsla};
use crate::pages::{SelectDismissHandler, SettingsSearchMatches};
use crate::widgets::{
    AnimatedCollapse, AnimatedHorizontalReveal, ClickHandler, Select, SelectOption, SettingRow,
    SettingToggleRow, UiPalette,
};

#[expect(
    clippy::struct_excessive_bools,
    reason = "flat settings section visibility and toggle flags"
)]
pub(super) struct AddressBarSectionInput {
    pub palette: UiPalette,
    pub language: Language,
    pub visible: bool,
    pub show_history_suggestions: bool,
    pub show_bookmark_suggestions: bool,
    pub show_inline_autocomplete: bool,
    pub show_search_suggestions: bool,
    pub show_search_suggestions_anonymous: bool,
    pub show_url_parts: [bool; 6],
    pub history_suggestions: bool,
    pub bookmark_suggestions: bool,
    pub inline_autocomplete: bool,
    pub search_suggestions: bool,
    pub search_suggestions_in_anonymous: bool,
    pub url_display: UrlDisplaySettings,
    pub open_url_part_select: Option<UrlPart>,
}

pub(super) struct AddressBarSectionActions {
    pub history_suggestions: ClickHandler,
    pub bookmark_suggestions: ClickHandler,
    pub inline_autocomplete: ClickHandler,
    pub search_suggestions: ClickHandler,
    pub search_suggestions_anonymous: ClickHandler,
    pub toggle_url_part_select: UrlPartToggleHandler,
    pub dismiss_url_part_select: SelectDismissHandler,
    pub select_url_part_mode: UrlPartModeSelectHandler,
    pub reset_url_parts: ClickHandler,
}

impl AddressBarSectionInput {
    pub(super) fn from_page_data(
        matches: &SettingsSearchMatches,
        is_searching: bool,
        data: &super::types::SettingsPageData,
    ) -> Self {
        Self {
            palette: data.palette,
            language: data.language,
            visible: matches.has_address_bar(),
            show_history_suggestions: matches.address_bar_history_suggestions
                || (is_searching && matches.address_bar_inline_autocomplete),
            show_bookmark_suggestions: matches.address_bar_bookmark_suggestions
                || (is_searching && matches.address_bar_inline_autocomplete),
            show_inline_autocomplete: matches.address_bar_inline_autocomplete,
            show_search_suggestions: matches.address_bar_search_suggestions
                || (is_searching && matches.address_bar_search_suggestions_anonymous),
            show_search_suggestions_anonymous: matches.address_bar_search_suggestions_anonymous,
            show_url_parts: matches.address_bar_url_parts,
            history_suggestions: data.address_bar_history_suggestions,
            bookmark_suggestions: data.address_bar_bookmark_suggestions,
            inline_autocomplete: data.address_bar_inline_autocomplete,
            search_suggestions: data.address_bar_search_suggestions,
            search_suggestions_in_anonymous: data.address_bar_search_suggestions_in_anonymous,
            url_display: data.url_display,
            open_url_part_select: data.open_url_part_select,
        }
    }
}

struct UrlPartSelectSpec<'a> {
    part: UrlPart,
    current: UrlPartDisplayMode,
    open: bool,
    language: Language,
    palette: &'a UiPalette,
    on_toggle: &'a UrlPartToggleHandler,
    on_dismiss: SelectDismissHandler,
    on_select: &'a UrlPartModeSelectHandler,
}

#[cfg(target_os = "windows")]
const CODE_FONT_FAMILY: &str = "Consolas";
#[cfg(target_os = "macos")]
const CODE_FONT_FAMILY: &str = "Menlo";
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
const CODE_FONT_FAMILY: &str = "monospace";

const URL_PART_SELECT_WIDTH_PX: f32 = 216.0;

fn render_url_part_example_chip(part: UrlPart, palette: &UiPalette) -> impl IntoElement + use<> {
    let example = url_part_example(part);
    div().flex().child(
        div()
            .px(px(6.0))
            .py(px(1.0))
            .rounded(px(4.0))
            .bg(palette.control_bg)
            .border_1()
            .border_color(palette.card_border)
            .font_family(CODE_FONT_FAMILY)
            .text_size(px(12.0))
            .line_height(px(16.0))
            .text_color(palette.text_secondary)
            .child(example),
    )
}

fn build_url_part_select(spec: UrlPartSelectSpec<'_>) -> Select {
    let part = spec.part;
    let select_id = url_part_select_id(part);
    let toggle_cb = spec.on_toggle.clone();
    let mut control = Select::new(select_id, spec.open)
        .width(URL_PART_SELECT_WIDTH_PX)
        .palette(*spec.palette)
        .on_toggle(move |_, window, cx| toggle_cb(&part, window, cx))
        .on_dismiss(spec.on_dismiss);
    for candidate in UrlPartDisplayMode::ALL {
        let opt_id = SharedString::from(format!(
            "setting-url-part-{}-{}",
            part.config_key(),
            candidate.config_key()
        ));
        let cb = spec.on_select.clone();
        control = control.option(
            SelectOption::new(
                opt_id,
                url_part_mode_label_for(part, candidate, spec.language),
                candidate == spec.current,
            )
            .on_click(move |_, window, cx| cb(&(part, candidate), window, cx)),
        );
    }
    control
}

fn url_part_row_id(part: UrlPart) -> &'static str {
    match part {
        UrlPart::Scheme => "search-row-url-part-scheme",
        UrlPart::Www => "search-row-url-part-www",
        UrlPart::Port => "search-row-url-part-port",
        UrlPart::Path => "search-row-url-part-path",
        UrlPart::Query => "search-row-url-part-query",
        UrlPart::Fragment => "search-row-url-part-fragment",
    }
}

#[cfg(test)]
pub(crate) const URL_PREVIEW_SAMPLE: &str = "https://www.example.com:8080/docs/page?a=1#section";

#[cfg(test)]
pub(crate) fn url_parts_preview_segments(
    url_display: UrlDisplaySettings,
) -> Vec<(&'static str, UrlDisplayTone)> {
    vetra_core::split_url_for_display_highlight(URL_PREVIEW_SAMPLE, url_display)
        .into_iter()
        .map(|seg| (&URL_PREVIEW_SAMPLE[seg.range], seg.tone))
        .collect()
}

fn url_preview_part_ids(part: UrlPart) -> (&'static str, &'static str, &'static str) {
    match part {
        UrlPart::Scheme => (
            "url-preview-reveal-scheme",
            "url-preview-color-scheme",
            "setting-url-preview-scheme",
        ),
        UrlPart::Www => (
            "url-preview-reveal-www",
            "url-preview-color-www",
            "setting-url-preview-www",
        ),
        UrlPart::Port => (
            "url-preview-reveal-port",
            "url-preview-color-port",
            "setting-url-preview-port",
        ),
        UrlPart::Path => (
            "url-preview-reveal-path",
            "url-preview-color-path",
            "setting-url-preview-path",
        ),
        UrlPart::Query => (
            "url-preview-reveal-query",
            "url-preview-color-query",
            "setting-url-preview-query",
        ),
        UrlPart::Fragment => (
            "url-preview-reveal-fragment",
            "url-preview-color-fragment",
            "setting-url-preview-fragment",
        ),
    }
}

fn render_url_preview_part(
    part: UrlPart,
    mode: UrlPartDisplayMode,
    palette: &UiPalette,
) -> impl IntoElement + use<> {
    let palette = *palette;
    let (reveal_id, color_id, selector) = url_preview_part_ids(part);
    let text = url_part_example(part);
    let visible = mode != UrlPartDisplayMode::Hide;
    let is_muted = mode != UrlPartDisplayMode::Show;
    AnimatedHorizontalReveal::new(reveal_id, visible, move || {
        InteractiveMotion::new(color_id, move |frame| {
            let color = lerp_hsla(palette.text_primary, palette.text_secondary, frame.active);
            div()
                .debug_selector(move || selector.to_string())
                .whitespace_nowrap()
                .text_color(color)
                .child(text)
        })
        .active(is_muted)
        .pressable(false)
        .hover_spring(None)
        .press_spring(None)
    })
}

fn build_url_parts_preview(
    url_display: UrlDisplaySettings,
    palette: &UiPalette,
) -> impl IntoElement + use<> {
    let palette = *palette;
    div()
        .id("setting-url-parts-preview")
        .debug_selector(|| "setting-url-parts-preview".to_string())
        .w_full()
        .mb(px(8.0))
        .px(px(12.0))
        .py(px(10.0))
        .rounded(px(8.0))
        .bg(palette.card_bg)
        .border_1()
        .border_color(palette.card_border)
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .text_size(px(14.0))
        .line_height(px(20.0))
        .child(render_url_preview_part(
            UrlPart::Scheme,
            url_display.scheme,
            &palette,
        ))
        .child(render_url_preview_part(
            UrlPart::Www,
            url_display.www,
            &palette,
        ))
        .child(
            div()
                .debug_selector(|| "setting-url-preview-host".to_string())
                .whitespace_nowrap()
                .text_color(palette.text_primary)
                .child("example.com"),
        )
        .child(render_url_preview_part(
            UrlPart::Port,
            url_display.port,
            &palette,
        ))
        .child(render_url_preview_part(
            UrlPart::Path,
            url_display.path,
            &palette,
        ))
        .child(render_url_preview_part(
            UrlPart::Query,
            url_display.query,
            &palette,
        ))
        .child(render_url_preview_part(
            UrlPart::Fragment,
            url_display.fragment,
            &palette,
        ))
}

fn render_url_parts_group(
    input: &AddressBarSectionInput,
    on_toggle: &UrlPartToggleHandler,
    on_dismiss: SelectDismissHandler,
    on_select: &UrlPartModeSelectHandler,
    on_reset: ClickHandler,
) -> impl IntoElement + use<> {
    let palette = input.palette;
    let language = input.language;
    let s = language.strings();
    let url_display = input.url_display;
    let is_custom = url_display != UrlDisplaySettings::default();
    let show_any = input.show_url_parts.iter().any(|&v| v);
    let mut rows = Vec::with_capacity(UrlPart::ALL.len());
    let mut dismiss_slot = Some(on_dismiss);
    for (idx, part) in UrlPart::ALL.into_iter().enumerate() {
        let visible = input.show_url_parts[idx];
        let row_id = url_part_row_id(part);
        let setting_id = SharedString::from(format!("setting-url-part-{}", part.config_key()));
        let dismiss_cb = dismiss_slot
            .take()
            .unwrap_or_else(|| Box::new(|_, _, _| {}));
        let select = build_url_part_select(UrlPartSelectSpec {
            part,
            current: url_display.mode(part),
            open: input.open_url_part_select == Some(part),
            language,
            palette: &palette,
            on_toggle,
            on_dismiss: dismiss_cb,
            on_select,
        });
        rows.push(settings_row_collapse(row_id, visible, move || {
            SettingRow::new(setting_id, url_part_label(part, language), select)
                .description_element(render_url_part_example_chip(part, &palette))
                .palette(palette)
        }));
    }
    AnimatedCollapse::new("search-address-bar-group-url-parts", show_any, move || {
        let mut col = div()
            .w_full()
            .pt(px(10.0))
            .flex()
            .flex_col()
            .child(render_group_header_with_reset(
                s.settings_address_bar_url_parts_group,
                language,
                &palette,
                GroupResetSpec {
                    reveal_id: "setting-url-parts-reset-reveal",
                    button_id: "setting-url-parts-reset",
                    is_custom,
                    on_reset,
                },
            ))
            .child(build_url_parts_preview(url_display, &palette));
        for row in rows {
            col = col.child(row);
        }
        col
    })
    .fast(true)
}

fn render_address_bar_suggestion_rows(
    input: &AddressBarSectionInput,
    history_cb: ClickHandler,
    bookmark_cb: ClickHandler,
    inline_cb: ClickHandler,
    search_cb: ClickHandler,
    search_anon_cb: ClickHandler,
) -> impl IntoElement + use<> {
    let palette = input.palette;
    let s = input.language.strings();
    let show_history_suggestions = input.show_history_suggestions;
    let show_bookmark_suggestions = input.show_bookmark_suggestions;
    let show_inline_autocomplete = input.show_inline_autocomplete;
    let show_search_suggestions = input.show_search_suggestions;
    let show_search_suggestions_anonymous = input.show_search_suggestions_anonymous;
    let history_suggestions = input.history_suggestions;
    let bookmark_suggestions = input.bookmark_suggestions;
    let inline_autocomplete = input.inline_autocomplete;
    let search_suggestions = input.search_suggestions;
    let search_suggestions_in_anonymous = input.search_suggestions_in_anonymous;
    div()
        .w_full()
        .flex()
        .flex_col()
        .child(settings_row_collapse(
            "search-row-address-bar-history-suggestions",
            show_history_suggestions,
            move || {
                SettingToggleRow::new(
                    "setting-address-bar-history-suggestions",
                    s.settings_address_bar_history_suggestions_title,
                    history_suggestions,
                )
                .description(s.settings_address_bar_history_suggestions_description)
                .palette(palette)
                .on_click(history_cb)
            },
        ))
        .child(settings_row_collapse(
            "search-row-address-bar-bookmark-suggestions",
            show_bookmark_suggestions,
            move || {
                SettingToggleRow::new(
                    "setting-address-bar-bookmark-suggestions",
                    s.settings_address_bar_bookmark_suggestions_title,
                    bookmark_suggestions,
                )
                .description(s.settings_address_bar_bookmark_suggestions_description)
                .palette(palette)
                .on_click(bookmark_cb)
            },
        ))
        .child(settings_indented_row_collapse(
            "search-row-address-bar-inline-autocomplete",
            show_inline_autocomplete,
            move || {
                SettingToggleRow::new(
                    "setting-address-bar-inline-autocomplete",
                    s.settings_address_bar_inline_autocomplete_title,
                    inline_autocomplete,
                )
                .description(s.settings_address_bar_inline_autocomplete_description)
                .disabled(!history_suggestions && !bookmark_suggestions)
                .palette(palette)
                .on_click(inline_cb)
            },
        ))
        .child(settings_row_collapse(
            "search-row-address-bar-search-suggestions",
            show_search_suggestions,
            move || {
                SettingToggleRow::new(
                    "setting-address-bar-search-suggestions",
                    s.settings_address_bar_search_suggestions_title,
                    search_suggestions,
                )
                .description(s.settings_address_bar_search_suggestions_description)
                .palette(palette)
                .on_click(search_cb)
            },
        ))
        .child(settings_indented_row_collapse(
            "search-row-address-bar-search-suggestions-anonymous",
            show_search_suggestions_anonymous,
            move || {
                SettingToggleRow::new(
                    "setting-address-bar-search-suggestions-anonymous",
                    s.settings_address_bar_search_suggestions_anonymous_title,
                    search_suggestions_in_anonymous,
                )
                .description(s.settings_address_bar_search_suggestions_anonymous_description)
                .disabled(!search_suggestions)
                .palette(palette)
                .on_click(search_anon_cb)
            },
        ))
}

pub(super) fn render_address_bar_section(
    input: &AddressBarSectionInput,
    actions: AddressBarSectionActions,
) -> impl IntoElement + use<> {
    let palette = input.palette;
    let s = input.language.strings();
    let suggestion_rows = render_address_bar_suggestion_rows(
        input,
        actions.history_suggestions,
        actions.bookmark_suggestions,
        actions.inline_autocomplete,
        actions.search_suggestions,
        actions.search_suggestions_anonymous,
    );
    let url_parts_group = render_url_parts_group(
        input,
        &actions.toggle_url_part_select,
        actions.dismiss_url_part_select,
        &actions.select_url_part_mode,
        actions.reset_url_parts,
    );
    AnimatedCollapse::new("search-section-address-bar", input.visible, move || {
        div()
            .w_full()
            .pb(px(12.0))
            .flex()
            .flex_col()
            .child(render_section_heading(
                s.settings_section_address_bar,
                &palette,
            ))
            .child(suggestion_rows)
            .child(url_parts_group)
    })
    .fast(true)
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "flat settings section visibility and toggle flags"
)]
pub(super) struct TabsSectionInput {
    pub palette: UiPalette,
    pub language: Language,
    pub visible: bool,
    pub show_restore_tabs: bool,
    pub show_unload_bg_tabs: bool,
    pub show_defer_bg_media: bool,
    pub show_idle_unload: bool,
    pub show_auto_load: bool,
    pub show_prefer_related_on_close: bool,
    pub show_close_tab_activation: bool,
    pub restore_previous_tabs: bool,
    pub unload_background_tabs_on_startup: bool,
    pub defer_background_tab_media: bool,
    pub auto_load_unloaded_tabs: bool,
    pub idle_unload_timeout: IdleUnloadTimeout,
    pub idle_unload_select_open: bool,
    pub prefer_related_tab_on_close: bool,
    pub close_tab_activation: CloseTabActivation,
    pub close_tab_activation_select_open: bool,
}

pub(super) struct TabsSectionActions {
    pub toggle_restore_tabs: ClickHandler,
    pub toggle_unload_bg_tabs_on_startup: ClickHandler,
    pub reset_tabs_startup: ClickHandler,
    pub toggle_defer_bg_tab_media: ClickHandler,
    pub toggle_auto_load_unloaded: ClickHandler,
    pub toggle_idle_unload_select: ClickHandler,
    pub dismiss_idle_unload_select: SelectDismissHandler,
    pub select_idle_unload_timeout: IdleUnloadTimeoutSelectHandler,
    pub reset_tabs_background: ClickHandler,
    pub toggle_prefer_related_tab_on_close: ClickHandler,
    pub toggle_close_tab_activation_select: ClickHandler,
    pub dismiss_close_tab_activation_select: SelectDismissHandler,
    pub select_close_tab_activation: CloseTabActivationSelectHandler,
    pub reset_tabs_closing: ClickHandler,
}

impl TabsSectionInput {
    pub(super) fn from_page_data(
        matches: &SettingsSearchMatches,
        is_searching: bool,
        data: &super::types::SettingsPageData,
    ) -> Self {
        Self {
            palette: data.palette,
            language: data.language,
            visible: matches.has_tabs(),
            show_restore_tabs: matches.tabs_restore_on_startup
                || (is_searching && matches.tabs_unload_bg_on_startup),
            show_unload_bg_tabs: matches.tabs_unload_bg_on_startup,
            show_defer_bg_media: matches.tabs_defer_bg_media,
            show_idle_unload: matches.tabs_idle_unload,
            show_auto_load: matches.tabs_auto_load,
            show_prefer_related_on_close: matches.tabs_prefer_related_on_close,
            show_close_tab_activation: matches.tabs_close_tab_activation,
            restore_previous_tabs: data.restore_previous_tabs,
            unload_background_tabs_on_startup: data.unload_background_tabs_on_startup,
            defer_background_tab_media: data.defer_background_tab_media,
            auto_load_unloaded_tabs: data.auto_load_unloaded_tabs,
            idle_unload_timeout: data.idle_unload_timeout,
            idle_unload_select_open: data.idle_unload_select_open,
            prefer_related_tab_on_close: data.prefer_related_tab_on_close,
            close_tab_activation: data.close_tab_activation,
            close_tab_activation_select_open: data.close_tab_activation_select_open,
        }
    }
}

fn build_close_tab_activation_select(
    language: Language,
    mode: CloseTabActivation,
    open: bool,
    palette: &UiPalette,
    on_toggle: ClickHandler,
    on_dismiss: SelectDismissHandler,
    on_select: &CloseTabActivationSelectHandler,
) -> Select {
    let mut control = Select::new("setting-close-tab-activation-select", open)
        .palette(*palette)
        .on_toggle(on_toggle)
        .on_dismiss(on_dismiss);
    for candidate in CloseTabActivation::ALL {
        let opt_id = SharedString::from(format!(
            "setting-close-tab-activation-{}",
            candidate.config_key()
        ));
        let cb = on_select.clone();
        control = control.option(
            SelectOption::new(
                opt_id,
                close_tab_activation_label(candidate, language),
                candidate == mode,
            )
            .on_click(move |_, window, cx| cb(&candidate, window, cx)),
        );
    }
    control
}

fn build_idle_unload_select(
    language: Language,
    timeout: IdleUnloadTimeout,
    open: bool,
    palette: &UiPalette,
    on_toggle: ClickHandler,
    on_dismiss: SelectDismissHandler,
    on_select: &IdleUnloadTimeoutSelectHandler,
) -> Select {
    let mut control = Select::new("setting-idle-unload-select", open)
        .palette(*palette)
        .on_toggle(on_toggle)
        .on_dismiss(on_dismiss);
    for candidate in IdleUnloadTimeout::ALL {
        let opt_id = SharedString::from(format!("setting-idle-unload-{}", candidate.config_key()));
        let cb = on_select.clone();
        control = control.option(
            SelectOption::new(
                opt_id,
                idle_unload_timeout_label(candidate, language),
                candidate == timeout,
            )
            .on_click(move |_, window, cx| cb(&candidate, window, cx)),
        );
    }
    control
}

struct ToggleRowState {
    visible: bool,
    checked: bool,
}

struct TabsStartupRowsSpec {
    palette: UiPalette,
    language: Language,
    restore_tabs: ToggleRowState,
    unload_bg_tabs: ToggleRowState,
    on_toggle_restore_tabs: ClickHandler,
    on_toggle_unload_bg_tabs_on_startup: ClickHandler,
    on_reset: ClickHandler,
}

struct TabsGroupSpec {
    id: &'static str,
    visible: bool,
    title: &'static str,
    top_gap: f32,
    language: Language,
    palette: UiPalette,
    reset: GroupResetSpec,
}

fn render_tabs_group<F: FnOnce() -> gpui::Div + 'static>(
    spec: TabsGroupSpec,
    build_rows: F,
) -> impl IntoElement + use<F> {
    let palette = spec.palette;
    AnimatedCollapse::new(spec.id, spec.visible, move || {
        let mut col = div().w_full().pb(px(10.0)).flex().flex_col();
        if spec.top_gap > 0.0 {
            col = col.pt(px(spec.top_gap));
        }
        col.child(render_group_header_with_reset(
            spec.title,
            spec.language,
            &palette,
            spec.reset,
        ))
        .child(build_rows())
    })
    .fast(true)
}

fn render_tabs_startup_rows(spec: TabsStartupRowsSpec) -> impl IntoElement + use<> {
    let palette = spec.palette;
    let s = spec.language.strings();
    let restore_previous_tabs = spec.restore_tabs.checked;
    let visible = spec.restore_tabs.visible || spec.unload_bg_tabs.visible;
    let is_custom = !restore_previous_tabs || spec.unload_bg_tabs.checked;
    render_tabs_group(
        TabsGroupSpec {
            id: "search-tabs-group-startup",
            visible,
            title: s.settings_tabs_group_startup,
            top_gap: 0.0,
            language: spec.language,
            palette,
            reset: GroupResetSpec {
                reveal_id: "setting-tabs-startup-reset-reveal",
                button_id: "setting-tabs-startup-reset",
                is_custom,
                on_reset: spec.on_reset,
            },
        },
        move || {
            div()
                .w_full()
                .flex()
                .flex_col()
                .child(settings_row_collapse(
                    "search-row-restore-tabs",
                    spec.restore_tabs.visible,
                    move || {
                        SettingToggleRow::new(
                            "setting-restore-previous-tabs",
                            s.settings_restore_tabs_title,
                            restore_previous_tabs,
                        )
                        .description(s.settings_restore_tabs_description)
                        .palette(palette)
                        .on_click(spec.on_toggle_restore_tabs)
                    },
                ))
                .child(settings_indented_row_collapse(
                    "search-row-unload-bg-tabs-on-startup",
                    spec.unload_bg_tabs.visible,
                    move || {
                        SettingToggleRow::new(
                            "setting-unload-bg-tabs-on-startup",
                            s.settings_unload_bg_tabs_on_startup_title,
                            spec.unload_bg_tabs.checked,
                        )
                        .description(s.settings_unload_bg_tabs_on_startup_description)
                        .disabled(!restore_previous_tabs)
                        .palette(palette)
                        .on_click(spec.on_toggle_unload_bg_tabs_on_startup)
                    },
                ))
        },
    )
}

struct TabsUnloadRowsSpec {
    palette: UiPalette,
    language: Language,
    defer_bg_media: ToggleRowState,
    show_idle_unload: bool,
    idle_unload_control: Select,
    idle_unload_timeout: IdleUnloadTimeout,
    auto_load: ToggleRowState,
    on_toggle_defer_bg_media: ClickHandler,
    on_toggle_auto_load: ClickHandler,
    on_reset: ClickHandler,
}

fn render_tabs_unload_rows(spec: TabsUnloadRowsSpec) -> impl IntoElement + use<> {
    let palette = spec.palette;
    let s = spec.language.strings();
    let defer_bg_media = spec.defer_bg_media.checked;
    let auto_load = spec.auto_load.checked;
    let idle_unload_control = spec.idle_unload_control;
    let visible = spec.defer_bg_media.visible || spec.show_idle_unload || spec.auto_load.visible;
    let is_custom =
        !defer_bg_media || spec.idle_unload_timeout != IdleUnloadTimeout::default() || !auto_load;
    render_tabs_group(
        TabsGroupSpec {
            id: "search-tabs-group-background",
            visible,
            title: s.settings_tabs_group_background,
            top_gap: 6.0,
            language: spec.language,
            palette,
            reset: GroupResetSpec {
                reveal_id: "setting-tabs-background-reset-reveal",
                button_id: "setting-tabs-background-reset",
                is_custom,
                on_reset: spec.on_reset,
            },
        },
        move || {
            div()
                .w_full()
                .flex()
                .flex_col()
                .child(settings_row_collapse(
                    "search-row-defer-bg-tab-media",
                    spec.defer_bg_media.visible,
                    move || {
                        SettingToggleRow::new(
                            "setting-defer-bg-tab-media",
                            s.settings_defer_bg_tab_media_title,
                            defer_bg_media,
                        )
                        .description(s.settings_defer_bg_tab_media_description)
                        .palette(palette)
                        .on_click(spec.on_toggle_defer_bg_media)
                    },
                ))
                .child(settings_row_collapse(
                    "search-row-idle-unload",
                    spec.show_idle_unload,
                    move || {
                        SettingRow::new(
                            "setting-idle-unload",
                            s.settings_idle_unload_title,
                            idle_unload_control,
                        )
                        .description(s.settings_idle_unload_description)
                        .palette(palette)
                    },
                ))
                .child(settings_row_collapse(
                    "search-row-auto-load",
                    spec.auto_load.visible,
                    move || {
                        SettingToggleRow::new(
                            "setting-auto-load-unloaded-tabs",
                            s.settings_auto_load_unloaded_tabs_title,
                            auto_load,
                        )
                        .description(s.settings_auto_load_unloaded_tabs_description)
                        .palette(palette)
                        .on_click(spec.on_toggle_auto_load)
                    },
                ))
        },
    )
}

struct TabsCloseRowsSpec {
    palette: UiPalette,
    language: Language,
    prefer_related: ToggleRowState,
    show_activation_select: bool,
    activation_control: Select,
    close_tab_activation: CloseTabActivation,
    on_toggle_prefer_related: ClickHandler,
    on_reset: ClickHandler,
}

fn render_tabs_close_rows(spec: TabsCloseRowsSpec) -> impl IntoElement + use<> {
    let palette = spec.palette;
    let s = spec.language.strings();
    let prefer_related = spec.prefer_related.checked;
    let activation_control = spec.activation_control;
    let visible = spec.prefer_related.visible || spec.show_activation_select;
    let is_custom = !prefer_related || spec.close_tab_activation != CloseTabActivation::default();
    render_tabs_group(
        TabsGroupSpec {
            id: "search-tabs-group-closing",
            visible,
            title: s.settings_tabs_group_closing,
            top_gap: 6.0,
            language: spec.language,
            palette,
            reset: GroupResetSpec {
                reveal_id: "setting-tabs-closing-reset-reveal",
                button_id: "setting-tabs-closing-reset",
                is_custom,
                on_reset: spec.on_reset,
            },
        },
        move || {
            div()
                .w_full()
                .flex()
                .flex_col()
                .child(settings_row_collapse(
                    "search-row-prefer-related-on-close",
                    spec.prefer_related.visible,
                    move || {
                        SettingToggleRow::new(
                            "setting-prefer-related-tab-on-close",
                            s.settings_prefer_related_tab_on_close_title,
                            prefer_related,
                        )
                        .description(s.settings_prefer_related_tab_on_close_description)
                        .palette(palette)
                        .on_click(spec.on_toggle_prefer_related)
                    },
                ))
                .child(settings_row_collapse(
                    "search-row-close-tab-activation",
                    spec.show_activation_select,
                    move || {
                        SettingRow::new(
                            "setting-close-tab-activation",
                            s.settings_close_tab_activation_title,
                            activation_control,
                        )
                        .description(s.settings_close_tab_activation_description)
                        .palette(palette)
                    },
                ))
        },
    )
}

pub(super) fn render_tabs_section(
    input: &TabsSectionInput,
    actions: TabsSectionActions,
) -> impl IntoElement + use<> {
    let palette = input.palette;
    let language = input.language;
    let s = language.strings();
    let show_restore_tabs = input.show_restore_tabs;
    let show_unload_bg_tabs = input.show_unload_bg_tabs;
    let show_defer_bg_media = input.show_defer_bg_media;
    let show_idle_unload = input.show_idle_unload;
    let show_auto_load = input.show_auto_load;
    let show_prefer_related_on_close = input.show_prefer_related_on_close;
    let show_close_tab_activation = input.show_close_tab_activation;
    let restore_previous_tabs = input.restore_previous_tabs;
    let unload_background_tabs_on_startup = input.unload_background_tabs_on_startup;
    let defer_background_tab_media = input.defer_background_tab_media;
    let auto_load_unloaded_tabs = input.auto_load_unloaded_tabs;
    let prefer_related_tab_on_close = input.prefer_related_tab_on_close;
    let idle_unload_timeout = input.idle_unload_timeout;
    let close_tab_activation = input.close_tab_activation;
    let idle_unload_control = build_idle_unload_select(
        language,
        idle_unload_timeout,
        input.idle_unload_select_open,
        &palette,
        actions.toggle_idle_unload_select,
        actions.dismiss_idle_unload_select,
        &actions.select_idle_unload_timeout,
    );
    let close_tab_activation_control = build_close_tab_activation_select(
        language,
        close_tab_activation,
        input.close_tab_activation_select_open,
        &palette,
        actions.toggle_close_tab_activation_select,
        actions.dismiss_close_tab_activation_select,
        &actions.select_close_tab_activation,
    );

    AnimatedCollapse::new("search-section-tabs", input.visible, move || {
        div()
            .w_full()
            .pb(px(12.0))
            .flex()
            .flex_col()
            .child(render_section_heading(s.settings_section_tabs, &palette))
            .child(render_tabs_startup_rows(TabsStartupRowsSpec {
                palette,
                language,
                restore_tabs: ToggleRowState {
                    visible: show_restore_tabs,
                    checked: restore_previous_tabs,
                },
                unload_bg_tabs: ToggleRowState {
                    visible: show_unload_bg_tabs,
                    checked: unload_background_tabs_on_startup,
                },
                on_toggle_restore_tabs: actions.toggle_restore_tabs,
                on_toggle_unload_bg_tabs_on_startup: actions.toggle_unload_bg_tabs_on_startup,
                on_reset: actions.reset_tabs_startup,
            }))
            .child(render_tabs_unload_rows(TabsUnloadRowsSpec {
                palette,
                language,
                defer_bg_media: ToggleRowState {
                    visible: show_defer_bg_media,
                    checked: defer_background_tab_media,
                },
                show_idle_unload,
                idle_unload_control,
                idle_unload_timeout,
                auto_load: ToggleRowState {
                    visible: show_auto_load,
                    checked: auto_load_unloaded_tabs,
                },
                on_toggle_defer_bg_media: actions.toggle_defer_bg_tab_media,
                on_toggle_auto_load: actions.toggle_auto_load_unloaded,
                on_reset: actions.reset_tabs_background,
            }))
            .child(render_tabs_close_rows(TabsCloseRowsSpec {
                palette,
                language,
                prefer_related: ToggleRowState {
                    visible: show_prefer_related_on_close,
                    checked: prefer_related_tab_on_close,
                },
                show_activation_select: show_close_tab_activation,
                activation_control: close_tab_activation_control,
                close_tab_activation,
                on_toggle_prefer_related: actions.toggle_prefer_related_tab_on_close,
                on_reset: actions.reset_tabs_closing,
            }))
    })
    .fast(true)
}
