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

#[expect(
    clippy::struct_excessive_bools,
    reason = "flat downloads page render state flags"
)]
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
    pub search_mouse_down: TextInputMouseDownHandler,
    pub clear_search: ClickHandler,
    pub select_filter: DownloadFilterSelectHandler,
    pub open_downloads_folder: ClickHandler,
    pub clear_finished: ClickHandler,
    pub open_file: DownloadIdWindowHandler,
    pub show_in_folder: DownloadIdWindowHandler,
    pub pause: DownloadIdWindowHandler,
    pub resume: DownloadIdWindowHandler,
    pub cancel: DownloadIdWindowHandler,
    pub retry: DownloadIdWindowHandler,
    pub copy_link: DownloadIdWindowHandler,
    pub remove: DownloadIdWindowHandler,
}

struct DownloadsPageRenderer {
    palette: UiPalette,
    language: Language,
    on_open_file: DownloadIdWindowHandler,
    on_show_in_folder: DownloadIdWindowHandler,
    on_pause: DownloadIdWindowHandler,
    on_resume: DownloadIdWindowHandler,
    on_cancel: DownloadIdWindowHandler,
    on_retry: DownloadIdWindowHandler,
    on_copy_link: DownloadIdWindowHandler,
    on_remove: DownloadIdWindowHandler,
}

impl DownloadsPageRenderer {
    fn render_header(
        &self,
        has_finished: bool,
        on_open_downloads_folder: ClickHandler,
        on_clear_finished: ClickHandler,
    ) -> impl IntoElement {
        let palette = self.palette;
        let s = self.language.strings();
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

        div()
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
            .child(header_actions)
    }

    fn render_anonymous_banner(&self, is_anonymous: bool) -> impl IntoElement {
        let palette = self.palette;
        let s = self.language.strings();
        AnimatedCollapse::new("downloads-anon-banner", is_anonymous, move || {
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
        .fast(true)
    }

    fn render_filter_row(
        &self,
        filter: DownloadFilter,
        on_select_filter: &DownloadFilterSelectHandler,
    ) -> impl IntoElement {
        let palette = self.palette;
        let s = self.language.strings();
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
                #[cfg_attr(
                    not(test),
                    expect(
                        unused_mut,
                        reason = "mutated only in #[cfg(test)] to attach debug selectors"
                    )
                )]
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
                    .on_click(move |_, window, cx| on_sel(&candidate, window, cx))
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
        filter_row
    }

    fn render_empty_placeholder(&self, visible: bool, has_any_entries: bool) -> impl IntoElement {
        let palette = self.palette;
        let s = self.language.strings();
        let empty_text = if has_any_entries {
            s.downloads_empty_filtered
        } else {
            s.downloads_empty_title
        };
        AnimatedCollapse::new("downloads-empty-placeholder", visible, move || {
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
        .fast(true)
    }

    fn render_entry_card(
        &self,
        record: DownloadRecord,
        visible: bool,
        top_gap: f32,
    ) -> impl IntoElement {
        let palette = self.palette;
        let language = self.language;
        let id = record.id;
        let on_open_file = self.on_open_file.clone();
        let on_show_in_folder = self.on_show_in_folder.clone();
        let on_pause = self.on_pause.clone();
        let on_resume = self.on_resume.clone();
        let on_cancel = self.on_cancel.clone();
        let on_retry = self.on_retry.clone();
        let on_copy_link = self.on_copy_link.clone();
        let on_remove = self.on_remove.clone();

        AnimatedCollapse::new(("dl-page-card", id.0), visible, move || {
            let file_exists = record.file_exists();
            let icon_color = match record.state {
                DownloadState::InProgress => palette.accent_border,
                DownloadState::Completed if !record.opened_or_acknowledged && file_exists => {
                    palette.accent_border
                }
                _ => palette.text_muted,
            };
            let info =
                render_download_entry_info(&record, file_exists, language, &palette, &on_open_file);
            let row_actions = render_download_entry_actions(
                &record,
                file_exists,
                language,
                &palette,
                &DownloadCardHandlers {
                    show_in_folder: &on_show_in_folder,
                    pause: &on_pause,
                    resume: &on_resume,
                    cancel: &on_cancel,
                    retry: &on_retry,
                    copy_link: &on_copy_link,
                    remove: &on_remove,
                },
            );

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
        .top_gap_px(top_gap)
    }
}

struct DownloadCardHandlers<'a> {
    show_in_folder: &'a DownloadIdWindowHandler,
    pause: &'a DownloadIdWindowHandler,
    resume: &'a DownloadIdWindowHandler,
    cancel: &'a DownloadIdWindowHandler,
    retry: &'a DownloadIdWindowHandler,
    copy_link: &'a DownloadIdWindowHandler,
    remove: &'a DownloadIdWindowHandler,
}

fn download_action_icon_button(
    id: (&'static str, u64),
    glyph: IconGlyph,
    tooltip: &'static str,
    danger_on_hover: bool,
    palette: &UiPalette,
    handler: &DownloadIdWindowHandler,
    download_id: DownloadId,
) -> IconButton {
    let cb = handler.clone();
    let btn = IconButton::new(id, glyph)
        .box_size(32.0)
        .icon_size(15.0)
        .palette(*palette)
        .tooltip(tooltip)
        .on_click(move |_, w, cx| cb(&download_id, w, cx));
    if danger_on_hover {
        btn.danger_on_hover()
    } else {
        btn
    }
}

fn render_download_progress_bar(
    record: &DownloadRecord,
    palette: &UiPalette,
) -> impl IntoElement + use<> {
    let frac = record.progress_fraction().unwrap_or(0.35).clamp(0.04, 1.0);
    let fill_color = if record.state == DownloadState::Paused {
        palette.text_muted
    } else {
        palette.accent_border
    };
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
        )
}

fn render_download_entry_info(
    record: &DownloadRecord,
    file_exists: bool,
    language: Language,
    palette: &UiPalette,
    on_open_file: &DownloadIdWindowHandler,
) -> impl IntoElement + use<> {
    let state = record.state;
    let id = record.id;
    let can_open = state == DownloadState::Completed && file_exists;
    let subtitle = format_download_subtitle(record, language);
    let display_url = if record.url.is_empty() {
        format_url_for_display(&record.original_url)
    } else {
        format_url_for_display(&record.url)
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
                .palette(*palette)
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
        info = info.child(render_download_progress_bar(record, palette));
    }
    info
}

fn append_finished_entry_actions(
    mut row_actions: gpui::Div,
    record: &DownloadRecord,
    file_exists: bool,
    language: Language,
    palette: &UiPalette,
    handlers: &DownloadCardHandlers<'_>,
) -> gpui::Div {
    let s = language.strings();
    let id = record.id;
    let has_url = !record.url.is_empty() || !record.original_url.is_empty();

    if record.state == DownloadState::Completed {
        if file_exists {
            row_actions = row_actions.child(download_action_icon_button(
                ("dl-page-folder", id.0),
                IconGlyph::FolderOpen,
                s.downloads_action_show_in_folder,
                false,
                palette,
                handlers.show_in_folder,
                id,
            ));
        }
    } else if record.state == DownloadState::Interrupted && record.can_resume {
        row_actions = row_actions.child(download_action_icon_button(
            ("dl-page-resume", id.0),
            IconGlyph::Play,
            s.downloads_action_resume,
            false,
            palette,
            handlers.resume,
            id,
        ));
    } else {
        row_actions = row_actions.child(download_action_icon_button(
            ("dl-page-retry", id.0),
            IconGlyph::RotateCw,
            s.downloads_action_retry,
            false,
            palette,
            handlers.retry,
            id,
        ));
    }

    if has_url {
        row_actions = row_actions.child(download_action_icon_button(
            ("dl-page-copy", id.0),
            IconGlyph::Copy,
            s.downloads_action_copy_link,
            false,
            palette,
            handlers.copy_link,
            id,
        ));
    }
    row_actions.child(download_action_icon_button(
        ("dl-page-remove", id.0),
        IconGlyph::Trash2,
        s.downloads_action_remove,
        true,
        palette,
        handlers.remove,
        id,
    ))
}

fn render_download_entry_actions(
    record: &DownloadRecord,
    file_exists: bool,
    language: Language,
    palette: &UiPalette,
    handlers: &DownloadCardHandlers<'_>,
) -> impl IntoElement + use<> {
    let s = language.strings();
    let id = record.id;
    let row_actions = div()
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());

    match record.state {
        DownloadState::InProgress => row_actions
            .child(download_action_icon_button(
                ("dl-page-pause", id.0),
                IconGlyph::Pause,
                s.downloads_action_pause,
                false,
                palette,
                handlers.pause,
                id,
            ))
            .child(download_action_icon_button(
                ("dl-page-cancel", id.0),
                IconGlyph::Close,
                s.downloads_action_cancel,
                true,
                palette,
                handlers.cancel,
                id,
            )),
        DownloadState::Paused => row_actions
            .child(download_action_icon_button(
                ("dl-page-resume", id.0),
                IconGlyph::Play,
                s.downloads_action_resume,
                false,
                palette,
                handlers.resume,
                id,
            ))
            .child(download_action_icon_button(
                ("dl-page-cancel", id.0),
                IconGlyph::Close,
                s.downloads_action_cancel,
                true,
                palette,
                handlers.cancel,
                id,
            )),
        DownloadState::Completed | DownloadState::Canceled | DownloadState::Interrupted => {
            append_finished_entry_actions(
                row_actions,
                record,
                file_exists,
                language,
                palette,
                handlers,
            )
        }
    }
}

pub fn render_downloads_page(
    data: DownloadsPageData,
    actions: DownloadsPageActions,
) -> impl IntoElement {
    let palette = data.palette;
    let language = data.language;
    let filter = data.filter;
    let renderer = DownloadsPageRenderer {
        palette,
        language,
        on_open_file: actions.open_file,
        on_show_in_folder: actions.show_in_folder,
        on_pause: actions.pause,
        on_resume: actions.resume,
        on_cancel: actions.cancel,
        on_retry: actions.retry,
        on_copy_link: actions.copy_link,
        on_remove: actions.remove,
    };

    let search_bar = SearchInput::new("downloads-search-input", data.search_query.clone())
        .placeholder(language.strings().downloads_search_placeholder)
        .focused(data.search_focused)
        .cursor(data.search_cursor)
        .selection(data.search_selection)
        .caret_active_at(data.search_caret_active_at)
        .text_metrics(data.search_text_line, data.search_text_origin_x)
        .palette(palette)
        .on_mouse_down(actions.search_mouse_down)
        .on_clear(actions.clear_search);

    let query_lower = data.search_query.trim().to_lowercase();
    let any_matching = data
        .entries
        .iter()
        .any(|e| e.matches_filter(filter) && e.matches_query(&query_lower));
    let has_any_entries = !data.entries.is_empty();

    let mut list_container = div().w_full().flex().flex_col();
    let mut first_visible_seen = false;
    for record in data.entries {
        let visible = record.matches_filter(filter) && record.matches_query(&query_lower);
        let top_gap = if visible && first_visible_seen {
            10.0
        } else {
            0.0
        };
        if visible {
            first_visible_seen = true;
        }
        list_container = list_container.child(renderer.render_entry_card(record, visible, top_gap));
    }

    let content = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(renderer.render_header(
            data.has_finished,
            actions.open_downloads_folder,
            actions.clear_finished,
        ))
        .child(renderer.render_anonymous_banner(data.is_anonymous))
        .child(search_bar)
        .child(renderer.render_filter_row(filter, &actions.select_filter))
        .child(renderer.render_empty_placeholder(!any_matching, has_any_entries))
        .child(list_container);

    page_shell(
        PageShellConfig {
            scroll_id: "downloads-page-scroll",
            scrollbar_id: "downloads-page-scrollbar",
            scroll_handle: data.scroll_handle,
            smooth_scroll: data.smooth_scroll,
            overlay_scrollbars: data.overlay_scrollbars,
            anim_id: "page-enter-downloads",
            palette,
        },
        content,
    )
}
