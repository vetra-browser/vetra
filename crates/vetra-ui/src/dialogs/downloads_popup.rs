use gpui::{
    App, Context, FocusHandle, IntoElement, KeyDownEvent, MouseButton, Render, SharedString,
    Window, div, prelude::*, px,
};
use std::rc::Rc;
use vetra_core::{
    DownloadId, DownloadRecord, DownloadState, Language, format_byte_size, format_download_eta,
    format_download_speed, map_key_to_us_qwerty,
};

use super::popup_motion::{PopupAppCallback, PopupWindowMotion};
use crate::widgets::{
    AnimatedCollapse, AnimatedHorizontalReveal, IconButton, IconGlyph, UiLabel, UiPalette,
    VectorIcon, sync_window_hover_state,
};

pub const DOWNLOADS_POPUP_WIDTH_PX: f32 = 368.0;
pub const DOWNLOADS_POPUP_GAP_BELOW_BAR_PX: f32 = 6.0;
pub const DOWNLOADS_POPUP_SLIDE_OFFSET_PX: f32 = 8.0;
pub const DOWNLOADS_POPUP_MAX_VISIBLE_ITEMS: usize = 6;

const HEADER_HEIGHT_PX: f32 = 36.0;
const FOOTER_HEIGHT_PX: f32 = 36.0;
const ROW_HEIGHT_PX: f32 = 54.0;
const ROW_GAP_PX: f32 = 4.0;
const EMPTY_BODY_HEIGHT_PX: f32 = 64.0;
const OUTER_PADDING_Y_PX: f32 = 16.0;
const DIVIDERS_HEIGHT_PX: f32 = 18.0;

pub fn downloads_popup_height(visible_count: usize) -> f32 {
    let clamped = visible_count.min(DOWNLOADS_POPUP_MAX_VISIBLE_ITEMS);
    let body_h = if clamped == 0 {
        EMPTY_BODY_HEIGHT_PX
    } else {
        clamped as f32 * ROW_HEIGHT_PX + (clamped.saturating_sub(1)) as f32 * ROW_GAP_PX
    };
    (OUTER_PADDING_Y_PX + HEADER_HEIGHT_PX + DIVIDERS_HEIGHT_PX + body_h + FOOTER_HEIGHT_PX).ceil()
}

pub fn format_download_subtitle(record: &DownloadRecord, language: Language) -> String {
    let s = language.strings();
    match record.state {
        DownloadState::InProgress => {
            let mut parts = Vec::with_capacity(3);
            if record.total_bytes > 0 {
                parts.push(format!(
                    "{} / {}",
                    format_byte_size(record.received_bytes, language),
                    format_byte_size(record.total_bytes, language)
                ));
            } else if record.received_bytes > 0 {
                parts.push(format_byte_size(record.received_bytes, language));
            } else {
                parts.push(s.downloads_status_in_progress.to_string());
            }
            if record.current_speed_bps > 0 {
                parts.push(format_download_speed(record.current_speed_bps, language));
            }
            if let Some(eta) = format_download_eta(
                record.received_bytes,
                record.total_bytes,
                record.current_speed_bps,
                language,
            ) {
                parts.push(eta);
            }
            parts.join(" · ")
        }
        DownloadState::Paused => {
            if record.total_bytes > 0 {
                format!(
                    "{} · {} / {}",
                    s.downloads_status_paused,
                    format_byte_size(record.received_bytes, language),
                    format_byte_size(record.total_bytes, language)
                )
            } else {
                s.downloads_status_paused.to_string()
            }
        }
        DownloadState::Completed => {
            if !record.file_exists() {
                s.downloads_status_missing_file.to_string()
            } else {
                let bytes = if record.total_bytes > 0 {
                    record.total_bytes
                } else {
                    record.received_bytes
                };
                if bytes > 0 {
                    format!(
                        "{} · {}",
                        format_byte_size(bytes, language),
                        s.downloads_status_completed
                    )
                } else {
                    s.downloads_status_completed.to_string()
                }
            }
        }
        DownloadState::Canceled => s.downloads_status_canceled.to_string(),
        DownloadState::Interrupted => {
            if record.can_resume && record.received_bytes > 0 {
                if record.total_bytes > 0 {
                    format!(
                        "{} · {} / {}",
                        s.downloads_status_interrupted,
                        format_byte_size(record.received_bytes, language),
                        format_byte_size(record.total_bytes, language)
                    )
                } else {
                    format!(
                        "{} · {}",
                        s.downloads_status_interrupted,
                        format_byte_size(record.received_bytes, language)
                    )
                }
            } else {
                s.downloads_status_interrupted.to_string()
            }
        }
    }
}

pub type DownloadIdAppCallback = Rc<dyn Fn(DownloadId, &mut App)>;

pub struct DownloadsPopupCallbacks {
    pub on_open_file: DownloadIdAppCallback,
    pub on_show_in_folder: DownloadIdAppCallback,
    pub on_pause: DownloadIdAppCallback,
    pub on_resume: DownloadIdAppCallback,
    pub on_cancel: DownloadIdAppCallback,
    pub on_retry: DownloadIdAppCallback,
    pub on_remove: DownloadIdAppCallback,
    pub on_clear_finished: PopupAppCallback,
    pub on_open_downloads_folder: PopupAppCallback,
    pub on_open_all_downloads: PopupAppCallback,
    pub on_dismiss: PopupAppCallback,
}

pub struct DownloadsPopupView {
    focus_handle: FocusHandle,
    palette: UiPalette,
    language: Language,
    entries: Vec<DownloadRecord>,
    all_downloads_hint: Option<SharedString>,
    motion: PopupWindowMotion,
    callbacks: DownloadsPopupCallbacks,
}

impl DownloadsPopupView {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        palette: &UiPalette,
        language: Language,
        entries: Vec<DownloadRecord>,
        all_downloads_hint: Option<SharedString>,
        animations_enabled: bool,
        callbacks: DownloadsPopupCallbacks,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let height_logical = downloads_popup_height(entries.len());
        Self {
            focus_handle: cx.focus_handle(),
            palette: *palette,
            language,
            entries,
            all_downloads_hint,
            motion: PopupWindowMotion::new(
                animations_enabled,
                DOWNLOADS_POPUP_WIDTH_PX,
                height_logical,
                DOWNLOADS_POPUP_SLIDE_OFFSET_PX,
            ),
            callbacks,
        }
    }

    pub fn set_palette(&mut self, palette: &UiPalette, cx: &mut Context<Self>) {
        self.palette = *palette;
        cx.notify();
    }

    pub fn set_language(&mut self, language: Language, cx: &mut Context<Self>) {
        self.language = language;
        cx.notify();
    }

    pub fn set_entries(&mut self, entries: Vec<DownloadRecord>, cx: &mut Context<Self>) {
        let height_logical = downloads_popup_height(entries.len());
        self.entries = entries;
        self.motion
            .set_logical_size(DOWNLOADS_POPUP_WIDTH_PX, height_logical);
        cx.notify();
    }

    pub fn begin_enter(
        &mut self,
        popup_hwnd: usize,
        target_x_px: i32,
        target_y_px: i32,
        scale_factor: f32,
        cx: &mut Context<Self>,
    ) {
        self.motion
            .begin_enter(popup_hwnd, target_x_px, target_y_px, scale_factor, cx);
    }

    pub fn begin_exit(&mut self, on_complete: PopupAppCallback, cx: &mut Context<Self>) -> bool {
        self.motion.begin_exit(on_complete, cx)
    }
}

impl Render for DownloadsPopupView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        self.motion.step_motion(window, cx);

        let p = self.palette;
        let s = self.language.strings();
        let closing = self.motion.is_closing();
        let opacity = self.motion.opacity();
        let has_finished = self.entries.iter().any(|e| e.state.is_finished());

        let on_dismiss = self.callbacks.on_dismiss.clone();
        let on_clear = self.callbacks.on_clear_finished.clone();
        let on_open_folder = self.callbacks.on_open_downloads_folder.clone();
        let on_open_all = self.callbacks.on_open_all_downloads.clone();

        let header = div()
            .w_full()
            .h(px(HEADER_HEIGHT_PX))
            .px(px(6.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(7.0))
                    .child(
                        VectorIcon::new(IconGlyph::Download)
                            .size(15.0)
                            .color(p.text_strong),
                    )
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(p.text_strong)
                            .child(UiLabel::new(s.downloads_title)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .child(
                        IconButton::new("dl-popup-open-folder", IconGlyph::FolderOpen)
                            .box_size(26.0)
                            .icon_size(14.0)
                            .palette(p)
                            .tooltip(s.downloads_open_folder)
                            .on_click(move |_, _, cx| {
                                on_open_folder(cx);
                            }),
                    )
                    .child(
                        AnimatedHorizontalReveal::new(
                            "dl-popup-clear-btn-reveal",
                            has_finished,
                            move || {
                                let on_clear = on_clear.clone();
                                IconButton::new("dl-popup-clear-finished", IconGlyph::BrushCleaning)
                                    .box_size(26.0)
                                    .icon_size(14.0)
                                    .danger_on_hover()
                                    .palette(p)
                                    .tooltip(s.downloads_clear_finished)
                                    .on_click(move |_, _, cx| {
                                        on_clear(cx);
                                    })
                            },
                        )
                        .leading_gap_px(4.0),
                    ),
            );

        let visible: Vec<DownloadRecord> = self
            .entries
            .iter()
            .take(DOWNLOADS_POPUP_MAX_VISIBLE_ITEMS)
            .cloned()
            .collect();
        let is_empty = visible.is_empty();

        let mut list_col = div().w_full().flex().flex_col();
        list_col = list_col.child(
            AnimatedCollapse::new("dl-popup-empty-state", is_empty, move || {
                div()
                    .w_full()
                    .h(px(EMPTY_BODY_HEIGHT_PX))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(6.0))
                    .text_color(p.text_muted)
                    .child(VectorIcon::new(IconGlyph::Download).size(20.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .child(UiLabel::new(s.downloads_popup_empty)),
                    )
            })
            .fast(true),
        );

        for (idx, record) in visible.into_iter().enumerate() {
            let id = record.id;
            let state = record.state;
            let file_exists = record.file_exists();
            let can_open = state == DownloadState::Completed && file_exists;
            let subtitle = format_download_subtitle(&record, self.language);
            let progress = record.progress_fraction();

            let icon_color = match state {
                DownloadState::InProgress => p.accent_border,
                DownloadState::Completed if !record.opened_or_acknowledged && file_exists => {
                    p.accent_border
                }
                _ => p.text_muted,
            };

            let on_open_file = self.callbacks.on_open_file.clone();
            let on_show_in_folder = self.callbacks.on_show_in_folder.clone();
            let on_pause = self.callbacks.on_pause.clone();
            let on_resume = self.callbacks.on_resume.clone();
            let on_cancel = self.callbacks.on_cancel.clone();
            let on_retry = self.callbacks.on_retry.clone();
            let on_remove = self.callbacks.on_remove.clone();

            let mut actions = div()
                .flex_shrink_0()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                });

            match state {
                DownloadState::InProgress => {
                    actions = actions
                        .child(
                            IconButton::new(("dl-popup-pause", id.0), IconGlyph::Pause)
                                .box_size(26.0)
                                .icon_size(13.0)
                                .palette(p)
                                .tooltip(s.downloads_action_pause)
                                .on_click(move |_, _, cx| on_pause(id, cx)),
                        )
                        .child(
                            IconButton::new(("dl-popup-cancel", id.0), IconGlyph::Close)
                                .box_size(26.0)
                                .icon_size(13.0)
                                .danger_on_hover()
                                .palette(p)
                                .tooltip(s.downloads_action_cancel)
                                .on_click(move |_, _, cx| on_cancel(id, cx)),
                        );
                }
                DownloadState::Paused => {
                    actions = actions
                        .child(
                            IconButton::new(("dl-popup-resume", id.0), IconGlyph::Play)
                                .box_size(26.0)
                                .icon_size(13.0)
                                .palette(p)
                                .tooltip(s.downloads_action_resume)
                                .on_click(move |_, _, cx| on_resume(id, cx)),
                        )
                        .child(
                            IconButton::new(("dl-popup-cancel", id.0), IconGlyph::Close)
                                .box_size(26.0)
                                .icon_size(13.0)
                                .danger_on_hover()
                                .palette(p)
                                .tooltip(s.downloads_action_cancel)
                                .on_click(move |_, _, cx| on_cancel(id, cx)),
                        );
                }
                DownloadState::Completed => {
                    if file_exists {
                        actions = actions.child(
                            IconButton::new(("dl-popup-folder", id.0), IconGlyph::FolderOpen)
                                .box_size(26.0)
                                .icon_size(13.0)
                                .palette(p)
                                .tooltip(s.downloads_action_show_in_folder)
                                .on_click(move |_, _, cx| on_show_in_folder(id, cx)),
                        );
                    }
                    actions = actions.child(
                        IconButton::new(("dl-popup-remove", id.0), IconGlyph::Trash2)
                            .box_size(26.0)
                            .icon_size(13.0)
                            .danger_on_hover()
                            .palette(p)
                            .tooltip(s.downloads_action_remove)
                            .on_click(move |_, _, cx| on_remove(id, cx)),
                    );
                }
                DownloadState::Canceled | DownloadState::Interrupted => {
                    if state == DownloadState::Interrupted && record.can_resume {
                        actions = actions.child(
                            IconButton::new(("dl-popup-resume", id.0), IconGlyph::Play)
                                .box_size(26.0)
                                .icon_size(13.0)
                                .palette(p)
                                .tooltip(s.downloads_action_resume)
                                .on_click(move |_, _, cx| on_resume(id, cx)),
                        );
                    } else {
                        actions = actions.child(
                            IconButton::new(("dl-popup-retry", id.0), IconGlyph::RotateCw)
                                .box_size(26.0)
                                .icon_size(13.0)
                                .palette(p)
                                .tooltip(s.downloads_action_retry)
                                .on_click(move |_, _, cx| on_retry(id, cx)),
                        );
                    }
                    actions = actions.child(
                        IconButton::new(("dl-popup-remove", id.0), IconGlyph::Trash2)
                            .box_size(26.0)
                            .icon_size(13.0)
                            .danger_on_hover()
                            .palette(p)
                            .tooltip(s.downloads_action_remove)
                            .on_click(move |_, _, cx| on_remove(id, cx)),
                    );
                }
            }

            let mut info_col = div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .w_full()
                        .text_size(px(13.0))
                        .line_height(px(17.0))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(if state == DownloadState::Completed && !file_exists {
                            p.text_muted
                        } else {
                            p.text_primary
                        })
                        .truncate()
                        .child(UiLabel::new(SharedString::from(record.filename))),
                )
                .child(
                    div()
                        .w_full()
                        .text_size(px(11.5))
                        .line_height(px(15.0))
                        .text_color(p.text_muted)
                        .truncate()
                        .child(UiLabel::new(SharedString::from(subtitle))),
                );

            if state.is_active() {
                let frac = progress.unwrap_or(0.35).clamp(0.04, 1.0);
                let fill_color = if state == DownloadState::Paused {
                    p.text_muted
                } else {
                    p.accent_border
                };
                info_col = info_col.child(
                    div()
                        .w_full()
                        .h(px(3.0))
                        .mt(px(2.0))
                        .rounded(px(2.0))
                        .bg(p.control_bg)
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

            let mut row = div()
                .id(("dl-popup-row", id.0))
                .w_full()
                .h(px(ROW_HEIGHT_PX))
                .px(px(8.0))
                .rounded(px(6.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .when(idx > 0, |el| el.mt(px(ROW_GAP_PX)))
                .when(can_open, |el| {
                    el.cursor_pointer()
                        .hover(|st| st.bg(p.popup_item_hover_bg))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.motion.can_accept_input() {
                                return;
                            }
                            let cb = on_open_file.clone();
                            this.motion.dispatch_terminal(move |cx| cb(id, cx), cx);
                        }))
                })
                .when(!can_open, |el| el.hover(|st| st.bg(p.popup_item_hover_bg)))
                .child(
                    div()
                        .w(px(28.0))
                        .h(px(28.0))
                        .flex_shrink_0()
                        .rounded(px(6.0))
                        .bg(p.control_bg)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            VectorIcon::new(IconGlyph::FileText)
                                .size(15.0)
                                .color(icon_color),
                        ),
                )
                .child(info_col)
                .child(actions);

            if !can_open {
                row = row.cursor_default();
            }

            list_col = list_col.child(row);
        }

        #[cfg_attr(not(test), allow(unused_mut))]
        let mut footer = div()
            .id("dl-popup-all-downloads")
            .w_full()
            .h(px(FOOTER_HEIGHT_PX))
            .px(px(8.0))
            .rounded(px(6.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .hover(|st| st.bg(p.popup_item_hover_bg))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.motion.can_accept_input() {
                    return;
                }
                let cb = on_open_all.clone();
                this.motion.dispatch_terminal(move |cx| cb(cx), cx);
            }))
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(p.text_primary)
                    .child(UiLabel::new(s.downloads_popup_all)),
            )
            .when_some(self.all_downloads_hint.clone(), |el, hint| {
                el.child(
                    div()
                        .text_size(px(12.0))
                        .text_color(p.text_subtle)
                        .child(UiLabel::new(hint)),
                )
            });
        #[cfg(test)]
        {
            footer = footer.debug_selector(|| "dl-popup-all-downloads".to_string());
        }

        div()
            .id("downloads-popup")
            .track_focus(&self.focus_handle)
            .on_key_down(
                cx.listener(move |_this, event: &KeyDownEvent, _window, cx| {
                    if closing {
                        return;
                    }
                    let key = map_key_to_us_qwerty(&event.keystroke.key);
                    if key
                        .as_deref()
                        .is_some_and(|k| k.eq_ignore_ascii_case("escape"))
                    {
                        on_dismiss(cx);
                        cx.stop_propagation();
                    }
                }),
            )
            .size_full()
            .rounded(px(8.0))
            .border_1()
            .border_color(p.popup_border)
            .bg(p.popup_bg)
            .p(px(8.0))
            .flex()
            .flex_col()
            .opacity(opacity)
            .child(header)
            .child(div().w_full().h(px(1.0)).my(px(4.0)).bg(p.popup_border))
            .child(list_col)
            .child(div().w_full().h(px(1.0)).my(px(4.0)).bg(p.popup_border))
            .child(footer)
    }
}
