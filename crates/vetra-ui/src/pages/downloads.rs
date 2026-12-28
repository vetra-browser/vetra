use gpui::{
    App, IntoElement, MouseButton, ScrollHandle, ShapedLine, SharedString, Window, div, prelude::*,
    px,
};
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::time::Instant;
use vetra_core::{
    DownloadFilter, DownloadId, DownloadRecord, DownloadState, Language, format_url_for_display,
};

use super::{PageShellConfig, page_shell};
use crate::dialogs::format_download_subtitle;
use crate::motion::{InteractiveMotion, lerp_hsla};
use crate::widgets::{
    AnimatedCollapse, AnimatedHorizontalReveal, Button, ButtonSize, ClickHandler, IconButton,
    IconGlyph, SearchInput, SmoothScrollHandle, TextInputMouseDownHandler, TextLink, UiLabel,
    UiPalette, VectorIcon,
};

pub type DownloadIdWindowHandler = Rc<dyn Fn(&DownloadId, &mut Window, &mut App)>;
pub type DownloadFilterSelectHandler = Rc<dyn Fn(&DownloadFilter, &mut Window, &mut App)>;

pub struct DownloadsPageData {
    pub palette: UiPalette,
    pub language: Language,
    pub scroll_handle: ScrollHandle,
    pub smooth_scroll: SmoothScrollHandle,
    pub overlay_scrollbars: bool,
    pub is_anonymous: bool,
    pub filter: DownloadFilter,
    pub entries: Vec<DownloadRecord>,
    pub has_finished: bool,
    pub search_query: String,
    pub search_focused: bool,
    pub search_cursor: usize,
    pub search_selection: Range<usize>,
    pub search_caret_active_at: Instant,
    pub search_text_line: Rc<RefCell<Option<ShapedLine>>>,
    pub search_text_origin_x: Rc<RefCell<f32>>,
}

pub struct DownloadsPageActions {
    pub on_search_mouse_down: TextInputMouseDownHandler,
    pub on_clear_search: ClickHandler,
    pub on_select_filter: DownloadFilterSelectHandler,
    pub on_open_downloads_folder: ClickHandler,
    pub on_clear_finished: ClickHandler,
    pub on_open_file: DownloadIdWindowHandler,
    pub on_show_in_folder: DownloadIdWindowHandler,
    pub on_pause: DownloadIdWindowHandler,
    pub on_resume: DownloadIdWindowHandler,
    pub on_cancel: DownloadIdWindowHandler,
    pub on_retry: DownloadIdWindowHandler,
    pub on_copy_link: DownloadIdWindowHandler,
    pub on_remove: DownloadIdWindowHandler,
}

pub fn render_downloads_page(
    data: DownloadsPageData,
    actions: DownloadsPageActions,
) -> impl IntoElement {
    let DownloadsPageData {
        palette,
        language,
        scroll_handle,
        smooth_scroll,
        overlay_scrollbars,
        is_anonymous,
        filter,
        entries,
        has_finished,
        search_query,
        search_focused,
        search_cursor,
        search_selection,
        search_caret_active_at,
        search_text_line,
        search_text_origin_x,
    } = data;
    let DownloadsPageActions {
        on_search_mouse_down,
        on_clear_search,
        on_select_filter,
        on_open_downloads_folder,
        on_clear_finished,
        on_open_file,
        on_show_in_folder,
        on_pause,
        on_resume,
        on_cancel,
        on_retry,
        on_copy_link,
        on_remove,
    } = actions;
    let s = language.strings();

    let header_actions = div()
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_center()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            Button::new("downloads-open-folder-btn", s.downloads_open_folder)
                .size(ButtonSize::Lg)
                .icon(IconGlyph::FolderOpen)
                .palette(palette)
                .on_click(on_open_downloads_folder),
        )
        .child(
            AnimatedHorizontalReveal::new(
                "downloads-clear-finished-reveal",
                has_finished,
                move || {
                    Button::new("downloads-clear-finished-btn", s.downloads_clear_finished)
                        .size(ButtonSize::Lg)
                        .icon(IconGlyph::BrushCleaning)
                        .danger_on_hover()
                        .palette(palette)
                        .on_click(on_clear_finished)
                },
            )
            .leading_gap_px(8.0),
        );

    let header = div()
        .w_full()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .text_size(px(28.0))
                .line_height(px(36.0))
                .text_color(palette.text_strong)
                .child(s.downloads_title),
        )
        .child(header_actions);

    let anon_banner = AnimatedCollapse::new("downloads-anon-banner", is_anonymous, move || {
        div()
            .w_full()
            .px(px(14.0))
            .py(px(10.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(palette.card_border)
            .bg(palette.card_bg)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .text_size(px(14.0))
            .line_height(px(20.0))
            .child(
                div()
                    .flex_shrink_0()
                    .text_color(palette.accent_border)
                    .child(VectorIcon::new(IconGlyph::HatGlasses).size(16.0)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .text_color(palette.text_muted)
                    .child(s.downloads_anonymous_banner),
            )
    })
    .fast(true);

    let search_bar = SearchInput::new("downloads-search-input", search_query.clone())
        .placeholder(s.downloads_search_placeholder)
        .focused(search_focused)
        .cursor(search_cursor)
        .selection(search_selection)
        .caret_active_at(search_caret_active_at)
        .text_metrics(search_text_line, search_text_origin_x)
        .palette(palette)
        .on_mouse_down(on_search_mouse_down)
        .on_clear(on_clear_search);

    let filter_pills = [
        (
            DownloadFilter::All,
            "downloads-filter-all",
            s.downloads_filter_all,
        ),
        (
            DownloadFilter::Active,
            "downloads-filter-active",
            s.downloads_filter_active,
        ),
        (
            DownloadFilter::Completed,
            "downloads-filter-completed",
            s.downloads_filter_completed,
        ),
    ];
    let mut filter_row = div()
        .w_full()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(6.0));
    for (candidate, pill_id, label) in filter_pills {
        let is_active = filter == candidate;
        let on_sel = on_select_filter.clone();
        let pill = InteractiveMotion::new(pill_id, move |frame| {
            let on_sel = on_sel.clone();
            let bg = lerp_hsla(
                lerp_hsla(palette.control_bg, palette.control_hover_bg, frame.hover),
                palette.accent_bg,
                frame.active,
            );
            let border = lerp_hsla(palette.card_border, palette.accent_border, frame.active);
            let text_col = lerp_hsla(
                palette.text_muted,
                palette.text_strong,
                frame.active.max(frame.hover * 0.5),
            );
            #[cfg_attr(not(test), allow(unused_mut))]
            let mut pill_el = div()
                .id(pill_id)
                .px(px(12.0))
                .h(px(30.0))
                .rounded(px(7.0))
                .border_1()
                .border_color(border)
                .bg(bg)
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(14.0))
                .text_color(text_col)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, window, cx| {
                    on_sel(&candidate, window, cx);
                })
                .child(UiLabel::new(label));
            #[cfg(test)]
            {
                pill_el = pill_el.debug_selector(move || pill_id.to_string());
            }
            pill_el
        })
        .active(is_active)
        .pressable(false);
        filter_row = filter_row.child(pill);
    }

    let query_lower = search_query.trim().to_lowercase();
    let any_matching = entries
        .iter()
        .any(|e| e.matches_filter(filter) && e.matches_query(&query_lower));
    let has_any_entries = !entries.is_empty();
    let empty_text = if has_any_entries {
        s.downloads_empty_filtered
    } else {
        s.downloads_empty_title
    };

    let empty_placeholder =
        AnimatedCollapse::new("downloads-empty-placeholder", !any_matching, move || {
            div()
                .w_full()
                .py(px(44.0))
                .px(px(24.0))
                .rounded(px(12.0))
                .border_1()
                .border_color(palette.card_border)
                .bg(palette.card_bg)
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.0))
                .text_color(palette.text_muted)
                .child(VectorIcon::new(IconGlyph::Download).size(28.0))
                .child(div().text_size(px(15.0)).child(UiLabel::new(empty_text)))
        })
        .fast(true);

    let mut list_container = div().w_full().flex().flex_col();
    let mut first_visible_seen = false;

    for record in entries {
        let visible = record.matches_filter(filter) && record.matches_query(&query_lower);
        let top_gap = if visible && first_visible_seen {
            10.0
        } else {
            0.0
        };
        if visible {
            first_visible_seen = true;
        }
        let id = record.id;
        let on_open_file = on_open_file.clone();
        let on_show_in_folder = on_show_in_folder.clone();
        let on_pause = on_pause.clone();
        let on_resume = on_resume.clone();
        let on_cancel = on_cancel.clone();
        let on_retry = on_retry.clone();
        let on_copy_link = on_copy_link.clone();
        let on_remove = on_remove.clone();

        let card = AnimatedCollapse::new(("dl-page-card", id.0), visible, move || {
            let state = record.state;
            let file_exists = record.file_exists();
            let can_open = state == DownloadState::Completed && file_exists;
            let subtitle = format_download_subtitle(&record, language);
            let display_url = if !record.url.is_empty() {
                format_url_for_display(&record.url)
            } else {
                format_url_for_display(&record.original_url)
            };
            let progress = record.progress_fraction();
            let icon_color = match state {
                DownloadState::InProgress => palette.accent_border,
                DownloadState::Completed if !record.opened_or_acknowledged && file_exists => {
                    palette.accent_border
                }
                _ => palette.text_muted,
            };

            let title_el = if can_open {
                let on_open = on_open_file.clone();
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .flex()
                    .flex_row()
                    .child(
                        TextLink::new(
                            ("dl-page-open-link", id.0),
                            SharedString::from(record.filename.clone()),
                        )
                        .palette(palette)
                        .on_click(move |_, window, cx| on_open(&id, window, cx)),
                    )
                    .into_any_element()
            } else {
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .text_size(px(15.0))
                    .line_height(px(21.0))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(if state == DownloadState::Completed && !file_exists {
                        palette.text_muted
                    } else {
                        palette.text_strong
                    })
                    .truncate()
                    .child(UiLabel::new(SharedString::from(record.filename.clone())))
                    .into_any_element()
            };

            let mut info = div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(title_el)
                .when(!display_url.is_empty(), |col| {
                    col.child(
                        div()
                            .w_full()
                            .text_size(px(14.0))
                            .line_height(px(19.0))
                            .text_color(palette.text_subtle)
                            .truncate()
                            .child(UiLabel::new(SharedString::from(display_url))),
                    )
                })
                .child(
                    div()
                        .w_full()
                        .text_size(px(14.0))
                        .line_height(px(19.0))
                        .text_color(palette.text_muted)
                        .truncate()
                        .child(UiLabel::new(SharedString::from(subtitle))),
                );

            if state.is_active() {
                let frac = progress.unwrap_or(0.35).clamp(0.04, 1.0);
                let fill_color = if state == DownloadState::Paused {
                    palette.text_muted
                } else {
                    palette.accent_border
                };
                info = info.child(
                    div()
                        .w_full()
                        .h(px(4.0))
                        .mt(px(4.0))
                        .rounded(px(2.0))
                        .bg(palette.control_bg)
                        .overflow_hidden()
                        .child(
                            div()
                                .h_full()
                                .w(gpui::relative(frac))
                                .rounded(px(2.0))
                                .bg(fill_color),
                        ),
                );
            }

            let mut row_actions = div()
                .flex_shrink_0()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());

            match state {
                DownloadState::InProgress => {
                    row_actions = row_actions
                        .child(
                            IconButton::new(("dl-page-pause", id.0), IconGlyph::Pause)
                                .box_size(32.0)
                                .icon_size(15.0)
                                .palette(palette)
                                .tooltip(s.downloads_action_pause)
                                .on_click(move |_, w, cx| on_pause(&id, w, cx)),
                        )
                        .child(
                            IconButton::new(("dl-page-cancel", id.0), IconGlyph::Close)
                                .box_size(32.0)
                                .icon_size(15.0)
                                .danger_on_hover()
                                .palette(palette)
                                .tooltip(s.downloads_action_cancel)
                                .on_click(move |_, w, cx| on_cancel(&id, w, cx)),
                        );
                }
                DownloadState::Paused => {
                    row_actions = row_actions
                        .child(
                            IconButton::new(("dl-page-resume", id.0), IconGlyph::Play)
                                .box_size(32.0)
                                .icon_size(15.0)
                                .palette(palette)
                                .tooltip(s.downloads_action_resume)
                                .on_click(move |_, w, cx| on_resume(&id, w, cx)),
                        )
                        .child(
                            IconButton::new(("dl-page-cancel", id.0), IconGlyph::Close)
                                .box_size(32.0)
                                .icon_size(15.0)
                                .danger_on_hover()
                                .palette(palette)
                                .tooltip(s.downloads_action_cancel)
                                .on_click(move |_, w, cx| on_cancel(&id, w, cx)),
                        );
                }
                DownloadState::Completed => {
                    if file_exists {
                        row_actions = row_actions.child(
                            IconButton::new(("dl-page-folder", id.0), IconGlyph::FolderOpen)
                                .box_size(32.0)
                                .icon_size(15.0)
                                .palette(palette)
                                .tooltip(s.downloads_action_show_in_folder)
                                .on_click(move |_, w, cx| on_show_in_folder(&id, w, cx)),
                        );
                    }
                    if !record.url.is_empty() || !record.original_url.is_empty() {
                        row_actions = row_actions.child(
                            IconButton::new(("dl-page-copy", id.0), IconGlyph::Copy)
                                .box_size(32.0)
                                .icon_size(15.0)
                                .palette(palette)
                                .tooltip(s.downloads_action_copy_link)
                                .on_click(move |_, w, cx| on_copy_link(&id, w, cx)),
                        );
                    }
                    row_actions = row_actions.child(
                        IconButton::new(("dl-page-remove", id.0), IconGlyph::Trash2)
                            .box_size(32.0)
                            .icon_size(15.0)
                            .danger_on_hover()
                            .palette(palette)
                            .tooltip(s.downloads_action_remove)
                            .on_click(move |_, w, cx| on_remove(&id, w, cx)),
                    );
                }
                DownloadState::Canceled | DownloadState::Interrupted => {
                    if state == DownloadState::Interrupted && record.can_resume {
                        row_actions = row_actions.child(
                            IconButton::new(("dl-page-resume", id.0), IconGlyph::Play)
                                .box_size(32.0)
                                .icon_size(15.0)
                                .palette(palette)
                                .tooltip(s.downloads_action_resume)
                                .on_click(move |_, w, cx| on_resume(&id, w, cx)),
                        );
                    } else {
                        row_actions = row_actions.child(
                            IconButton::new(("dl-page-retry", id.0), IconGlyph::RotateCw)
                                .box_size(32.0)
                                .icon_size(15.0)
                                .palette(palette)
                                .tooltip(s.downloads_action_retry)
                                .on_click(move |_, w, cx| on_retry(&id, w, cx)),
                        );
                    }
                    row_actions = row_actions
                        .when(
                            !record.url.is_empty() || !record.original_url.is_empty(),
                            |r| {
                                r.child(
                                    IconButton::new(("dl-page-copy", id.0), IconGlyph::Copy)
                                        .box_size(32.0)
                                        .icon_size(15.0)
                                        .palette(palette)
                                        .tooltip(s.downloads_action_copy_link)
                                        .on_click(move |_, w, cx| on_copy_link(&id, w, cx)),
                                )
                            },
                        )
                        .child(
                            IconButton::new(("dl-page-remove", id.0), IconGlyph::Trash2)
                                .box_size(32.0)
                                .icon_size(15.0)
                                .danger_on_hover()
                                .palette(palette)
                                .tooltip(s.downloads_action_remove)
                                .on_click(move |_, w, cx| on_remove(&id, w, cx)),
                        );
                }
            }

            div()
                .w_full()
                .px(px(16.0))
                .py(px(14.0))
                .rounded(px(10.0))
                .border_1()
                .border_color(palette.card_border)
                .bg(palette.card_bg)
                .flex()
                .flex_row()
                .items_center()
                .gap(px(14.0))
                .child(
                    div()
                        .w(px(36.0))
                        .h(px(36.0))
                        .flex_shrink_0()
                        .rounded(px(8.0))
                        .bg(palette.control_bg)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            VectorIcon::new(IconGlyph::FileText)
                                .size(18.0)
                                .color(icon_color),
                        ),
                )
                .child(info)
                .child(row_actions)
        })
        .fast(true)
        .top_gap_px(top_gap);

        list_container = list_container.child(card);
    }

    let content = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(header)
        .child(anon_banner)
        .child(search_bar)
        .child(filter_row)
        .child(empty_placeholder)
        .child(list_container);

    page_shell(
        PageShellConfig {
            scroll_id: "downloads-page-scroll",
            scrollbar_id: "downloads-page-scrollbar",
            scroll_handle,
            smooth_scroll,
            overlay_scrollbars,
            anim_id: "page-enter-downloads",
            palette,
        },
        content,
    )
}
