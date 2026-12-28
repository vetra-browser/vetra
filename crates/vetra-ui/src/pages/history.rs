use gpui::{
    App, ClickEvent, IntoElement, MouseButton, RenderImage, ScrollHandle, ShapedLine, SharedString,
    Window, div, img, prelude::*, px,
};
use std::cell::RefCell;
use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;
use vetra_core::{CivilDate, HistoryClearRange, HistoryEntryId, HistoryRetention, Language};

use super::{PageShellConfig, SelectDismissHandler, page_shell};
use crate::motion::{InteractiveMotion, apply_press_tint, lerp_hsla, spatial_fast_spring};
use crate::widgets::{
    AnimatedCollapse, Button, ButtonSize, ButtonVariant, Checkbox, ClickHandler, IconGlyph,
    LinkClickDisposition, LinkClickHandler, SearchInput, Select, SelectOption, SmoothScrollHandle,
    TextInputMouseDownHandler, TextLink, UiPalette, VectorIcon,
};

pub type HistoryRetentionSelectHandler = Rc<dyn Fn(&HistoryRetention, &mut Window, &mut App)>;
pub type HistoryClearRangeSelectHandler = Rc<dyn Fn(&HistoryClearRange, &mut Window, &mut App)>;
pub type OpenHistoryEntryHandler =
    Rc<dyn Fn(&(String, LinkClickDisposition), &mut Window, &mut App)>;
pub type ToggleHistoryEntryHandler = Rc<dyn Fn(&(HistoryEntryId, bool), &mut Window, &mut App)>;
pub type ToggleHistoryDayGroupHandler = Rc<dyn Fn(&Vec<HistoryEntryId>, &mut Window, &mut App)>;

pub const fn history_retention_label(
    retention: HistoryRetention,
    language: Language,
) -> &'static str {
    let s = language.strings();
    match retention {
        HistoryRetention::Never => s.history_retention_never,
        HistoryRetention::Days1 => s.history_retention_1d,
        HistoryRetention::Days3 => s.history_retention_3d,
        HistoryRetention::Week1 => s.history_retention_1w,
        HistoryRetention::Weeks2 => s.history_retention_2w,
        HistoryRetention::Month1 => s.history_retention_1m,
        HistoryRetention::Months3 => s.history_retention_3m,
        HistoryRetention::Months6 => s.history_retention_6m,
        HistoryRetention::Year1 => s.history_retention_1y,
        HistoryRetention::Forever => s.history_retention_forever,
    }
}

pub const fn history_clear_range_label(
    range: HistoryClearRange,
    language: Language,
) -> &'static str {
    let s = language.strings();
    match range {
        HistoryClearRange::LastHour => s.history_clear_range_hour,
        HistoryClearRange::Today => s.history_clear_range_today,
        HistoryClearRange::Last7Days => s.history_clear_range_7d,
        HistoryClearRange::AllTime => s.history_clear_range_all,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupCheckState {
    Unchecked,
    Indeterminate,
    Checked,
}

pub fn resolve_group_check_state(
    group_ids: &[HistoryEntryId],
    selected: &HashSet<HistoryEntryId>,
) -> GroupCheckState {
    if group_ids.is_empty() {
        return GroupCheckState::Unchecked;
    }
    let count = group_ids.iter().filter(|id| selected.contains(id)).count();
    if count == 0 {
        GroupCheckState::Unchecked
    } else if count == group_ids.len() {
        GroupCheckState::Checked
    } else {
        GroupCheckState::Indeterminate
    }
}

pub fn apply_history_item_toggle(
    selected: &mut HashSet<HistoryEntryId>,
    anchor: &mut Option<HistoryEntryId>,
    visible_ordered_ids: &[HistoryEntryId],
    clicked_id: HistoryEntryId,
    shift_range: bool,
) {
    if shift_range
        && let Some(anchor_id) = *anchor
        && let (Some(pos_a), Some(pos_b)) = (
            visible_ordered_ids.iter().position(|&id| id == anchor_id),
            visible_ordered_ids.iter().position(|&id| id == clicked_id),
        )
    {
        let should_select = !selected.contains(&clicked_id);
        let (lo, hi) = if pos_a <= pos_b {
            (pos_a, pos_b)
        } else {
            (pos_b, pos_a)
        };
        for &id in &visible_ordered_ids[lo..=hi] {
            if should_select {
                selected.insert(id);
            } else {
                selected.remove(&id);
            }
        }
        *anchor = Some(clicked_id);
        return;
    }

    if !selected.remove(&clicked_id) {
        selected.insert(clicked_id);
    }
    *anchor = Some(clicked_id);
}

pub fn apply_history_day_group_toggle(
    selected: &mut HashSet<HistoryEntryId>,
    group_ids: &[HistoryEntryId],
) {
    if group_ids.is_empty() {
        return;
    }
    let all_selected = group_ids.iter().all(|id| selected.contains(id));
    if all_selected {
        for &id in group_ids {
            selected.remove(&id);
        }
    } else {
        for &id in group_ids {
            selected.insert(id);
        }
    }
}

#[derive(Clone)]
pub struct HistoryEntryRowView {
    pub id: HistoryEntryId,
    pub time_text: String,
    pub title: String,
    pub url: String,
    pub favicon: Option<Arc<RenderImage>>,
    pub selected: bool,
}

#[derive(Clone)]
pub struct HistoryDayGroupView {
    pub date: CivilDate,
    pub heading: String,
    pub all_matching_ids: Vec<HistoryEntryId>,
    pub check_state: GroupCheckState,
    pub rows: Vec<HistoryEntryRowView>,
}

pub struct HistoryPageData {
    pub palette: UiPalette,
    pub language: Language,
    pub scroll_handle: ScrollHandle,
    pub smooth_scroll: SmoothScrollHandle,
    pub overlay_scrollbars: bool,
    pub retention: HistoryRetention,
    pub clear_range: HistoryClearRange,
    pub clear_range_select_open: bool,
    pub total_entries_count: usize,
    pub selected_count: usize,
    pub remaining_hidden_count: usize,
    pub groups: Vec<HistoryDayGroupView>,
    pub search_query: String,
    pub search_focused: bool,
    pub search_cursor: usize,
    pub search_selection: Range<usize>,
    pub search_caret_active_at: Instant,
    pub search_text_line: Rc<RefCell<Option<ShapedLine>>>,
    pub search_text_origin_x: Rc<RefCell<f32>>,
}

pub struct HistoryPageActions {
    pub search_mouse_down: TextInputMouseDownHandler,
    pub clear_search: ClickHandler,
    pub toggle_clear_range_select: ClickHandler,
    pub dismiss_clear_range_select: SelectDismissHandler,
    pub select_clear_range: HistoryClearRangeSelectHandler,
    pub request_clear_range: ClickHandler,
    pub open_settings: LinkClickHandler,
    pub open_entry: OpenHistoryEntryHandler,
    pub toggle_entry: ToggleHistoryEntryHandler,
    pub toggle_day_group: ToggleHistoryDayGroupHandler,
    pub delete_selected: ClickHandler,
    pub clear_selection: ClickHandler,
    pub show_more: ClickHandler,
}

struct HistoryPageRenderer {
    palette: UiPalette,
    language: Language,
    on_open_entry: OpenHistoryEntryHandler,
    on_toggle_entry: ToggleHistoryEntryHandler,
    on_toggle_day_group: ToggleHistoryDayGroupHandler,
}

impl HistoryPageRenderer {
    #[expect(
        clippy::too_many_arguments,
        reason = "history header renderer receives flat search, selection, and callback bindings"
    )]
    fn render_header(
        &self,
        clear_range: HistoryClearRange,
        clear_range_select_open: bool,
        total_entries_count: usize,
        on_toggle_clear_range_select: ClickHandler,
        on_dismiss_clear_range_select: SelectDismissHandler,
        on_select_clear_range: &HistoryClearRangeSelectHandler,
        on_request_clear_range: ClickHandler,
    ) -> impl IntoElement {
        let palette = self.palette;
        let s = self.language.strings();
        let mut range_select = Select::new("history-clear-range-select", clear_range_select_open)
            .palette(palette)
            .on_toggle(on_toggle_clear_range_select)
            .on_dismiss(on_dismiss_clear_range_select);
        for candidate in HistoryClearRange::ALL {
            let opt_id = match candidate {
                HistoryClearRange::LastHour => "history-range-1h",
                HistoryClearRange::Today => "history-range-today",
                HistoryClearRange::Last7Days => "history-range-7d",
                HistoryClearRange::AllTime => "history-range-all",
            };
            let cb = on_select_clear_range.clone();
            range_select = range_select.option(
                SelectOption::new(
                    opt_id,
                    history_clear_range_label(candidate, self.language),
                    candidate == clear_range,
                )
                .on_click(move |_, window, cx| cb(&candidate, window, cx)),
            );
        }

        let clear_controls = div()
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(range_select)
            .child(
                Button::new("history-clear-range-btn", s.history_clear_button)
                    .size(ButtonSize::Lg)
                    .icon(IconGlyph::Trash2)
                    .danger_on_hover()
                    .disabled(total_entries_count == 0)
                    .palette(palette)
                    .on_click(on_request_clear_range),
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
                    .child(s.history_title),
            )
            .child(clear_controls)
    }

    fn render_disabled_banner(
        &self,
        retention: HistoryRetention,
        on_open_settings: LinkClickHandler,
    ) -> impl IntoElement {
        let palette = self.palette;
        let s = self.language.strings();
        AnimatedCollapse::new(
            "history-disabled-banner-collapse",
            retention == HistoryRetention::Never,
            move || {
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
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.0))
                    .text_size(px(14.0))
                    .line_height(px(20.0))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(palette.text_muted)
                            .child(VectorIcon::new(IconGlyph::Info).size(15.0)),
                    )
                    .child(
                        div()
                            .text_color(palette.text_muted)
                            .child(s.history_disabled_notice),
                    )
                    .child(
                        TextLink::new("history-open-settings-link", s.history_open_settings_link)
                            .palette(palette)
                            .on_link_click(on_open_settings),
                    )
            },
        )
        .fast(true)
    }

    fn render_selection_bar(
        &self,
        selected_count: usize,
        on_clear_selection: ClickHandler,
        on_delete_selected: ClickHandler,
    ) -> impl IntoElement {
        let palette = self.palette;
        let s = self.language.strings();
        let selected_label = self.language.format_history_selected_count(selected_count);
        AnimatedCollapse::new(
            "history-selection-bar-collapse",
            selected_count > 0,
            move || {
                div()
                    .w_full()
                    .pl(px(14.0))
                    .pr(px(8.0))
                    .py(px(8.0))
                    .rounded(px(10.0))
                    .border_1()
                    .border_color(palette.accent_border)
                    .bg(lerp_hsla(palette.card_bg, palette.accent_bg, 0.22))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(palette.text_strong)
                            .child(selected_label),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(
                                Button::new(
                                    "history-clear-selection-btn",
                                    s.history_clear_selection,
                                )
                                .variant(ButtonVariant::Ghost)
                                .size(ButtonSize::Md)
                                .palette(palette)
                                .on_click(on_clear_selection),
                            )
                            .child(
                                Button::new(
                                    "history-delete-selected-btn",
                                    s.history_delete_selected,
                                )
                                .variant(ButtonVariant::Danger)
                                .size(ButtonSize::Md)
                                .icon(IconGlyph::Trash2)
                                .palette(palette)
                                .on_click(on_delete_selected),
                            ),
                    )
            },
        )
        .fast(true)
    }

    fn render_empty_state(&self, search_empty: bool) -> impl IntoElement {
        let palette = self.palette;
        let s = self.language.strings();
        let empty_msg = if search_empty {
            s.history_search_empty
        } else {
            s.history_empty
        };
        div()
            .w_full()
            .py(px(36.0))
            .px(px(20.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(palette.card_border)
            .bg(palette.card_bg)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(10.0))
            .child(
                div()
                    .text_color(palette.text_muted)
                    .child(VectorIcon::new(IconGlyph::History).size(24.0)),
            )
            .child(
                div()
                    .text_size(px(15.0))
                    .text_color(palette.text_muted)
                    .child(empty_msg),
            )
    }

    fn render_day_group(&self, group: HistoryDayGroupView) -> impl IntoElement {
        let palette = self.palette;
        let day_key = format!(
            "{:04}-{:02}-{:02}",
            group.date.year, group.date.month, group.date.day
        );
        let group_ids = group.all_matching_ids;
        let day_count_label = self.language.format_history_entries_count(group_ids.len());
        let group_cb_id = SharedString::from(format!("history-day-cb-{day_key}"));
        let on_day_toggle = self.on_toggle_day_group.clone();
        let group_checkbox =
            Checkbox::new(group_cb_id, group.check_state == GroupCheckState::Checked)
                .indeterminate(group.check_state == GroupCheckState::Indeterminate)
                .palette(palette)
                .on_click(move |_, window, cx| on_day_toggle(&group_ids, window, cx));

        let day_header = div()
            .w_full()
            .px(px(14.0))
            .py(px(10.0))
            .border_b_1()
            .border_color(palette.divider)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex_shrink_0()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(group_checkbox),
                    )
                    .child(
                        div()
                            .text_size(px(15.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(palette.text_strong)
                            .truncate()
                            .child(group.heading),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(13.5))
                    .text_color(palette.text_muted)
                    .child(day_count_label),
            );

        let mut rows_col = div().w_full().p(px(4.0)).flex().flex_col().gap(px(2.0));
        for row in group.rows {
            rows_col = rows_col.child(self.render_entry_row(row));
        }

        div()
            .w_full()
            .rounded(px(10.0))
            .border_1()
            .border_color(palette.card_border)
            .bg(palette.card_bg)
            .flex()
            .flex_col()
            .child(day_header)
            .child(rows_col)
    }

    fn render_entry_row(&self, row: HistoryEntryRowView) -> impl IntoElement {
        let palette = self.palette;
        let entry_id = row.id;
        let row_id = SharedString::from(format!("history-row-{}", entry_id.0));
        let cb_id = SharedString::from(format!("history-cb-{}", entry_id.0));
        let is_selected = row.selected;
        let on_toggle_item = self.on_toggle_entry.clone();
        let on_open_entry = self.on_open_entry.clone();

        InteractiveMotion::new(row_id.clone(), move |frame| {
            let selected_bg = lerp_hsla(palette.card_bg, palette.accent_bg, 0.24);
            let base_bg = lerp_hsla(palette.card_bg, selected_bg, frame.active);
            let hover_target = if is_selected {
                lerp_hsla(selected_bg, palette.accent_hover_bg, 0.28)
            } else {
                palette.control_hover_bg
            };
            let blended =
                apply_press_tint(lerp_hsla(base_bg, hover_target, frame.hover), frame.press);
            let paint_bg = frame.active > 0.002 || frame.hover > 0.002 || frame.press > 0.002;
            let open_click = on_open_entry.clone();
            let open_mid = on_open_entry.clone();
            let click_url = row.url.clone();
            let mid_url = row.url.clone();

            let mut row_div = div()
                .id(row_id.clone())
                .w_full()
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(6.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .on_aux_click(move |event: &ClickEvent, window, cx| {
                    if let Some(disp) = LinkClickDisposition::from_aux_click(event) {
                        open_mid(&(mid_url.clone(), disp), window, cx);
                    }
                })
                .on_click(move |event: &ClickEvent, window, cx| {
                    let disp = LinkClickDisposition::from_primary_click(event);
                    open_click(&(click_url.clone(), disp), window, cx);
                });

            if paint_bg {
                row_div = row_div.bg(blended);
            }

            row_div.children(render_history_entry_row_children(
                &row,
                &cb_id,
                &palette,
                &on_toggle_item,
            ))
        })
        .active(is_selected)
        .middle_pressable(true)
        .active_spring(Some(spatial_fast_spring()))
    }
}

fn render_history_entry_row_children(
    row: &HistoryEntryRowView,
    cb_id: &SharedString,
    palette: &UiPalette,
    on_toggle_item: &ToggleHistoryEntryHandler,
) -> [gpui::AnyElement; 4] {
    let entry_id = row.id;
    let toggle_cb = on_toggle_item.clone();
    let checkbox_wrap = div()
        .flex_shrink_0()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation())
        .child(
            Checkbox::new(cb_id.clone(), row.selected)
                .palette(*palette)
                .on_click(move |ev: &ClickEvent, window, cx| {
                    toggle_cb(&(entry_id, ev.modifiers().shift), window, cx);
                }),
        )
        .into_any_element();

    let time_el = div()
        .w(px(44.0))
        .flex_shrink_0()
        .text_size(px(13.5))
        .line_height(px(20.0))
        .text_color(palette.text_muted)
        .child(row.time_text.clone())
        .into_any_element();

    let leading_visual = if let Some(ref fav) = row.favicon {
        img(fav.clone())
            .w(px(16.0))
            .h(px(16.0))
            .flex_shrink_0()
            .into_any_element()
    } else {
        div()
            .w(px(16.0))
            .h(px(16.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .text_color(palette.text_muted)
            .child(VectorIcon::new(IconGlyph::Globe).size(15.0))
            .into_any_element()
    };

    let labels = div()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .gap(px(1.0))
        .child(
            div()
                .w_full()
                .text_size(px(15.0))
                .line_height(px(20.0))
                .text_color(palette.text_primary)
                .truncate()
                .child(row.title.clone()),
        )
        .child(
            div()
                .w_full()
                .text_size(px(13.5))
                .line_height(px(18.0))
                .text_color(palette.text_muted)
                .truncate()
                .child(row.url.clone()),
        )
        .into_any_element();

    [checkbox_wrap, time_el, leading_visual, labels]
}

pub fn render_history_page(data: HistoryPageData, actions: HistoryPageActions) -> impl IntoElement {
    let palette = data.palette;
    let language = data.language;
    let renderer = HistoryPageRenderer {
        palette,
        language,
        on_open_entry: actions.open_entry,
        on_toggle_entry: actions.toggle_entry,
        on_toggle_day_group: actions.toggle_day_group,
    };

    let search_input = SearchInput::new("history-search-input", data.search_query.clone())
        .placeholder(language.strings().history_search_placeholder)
        .focused(data.search_focused)
        .cursor(data.search_cursor)
        .selection(data.search_selection)
        .caret_active_at(data.search_caret_active_at)
        .text_metrics(data.search_text_line, data.search_text_origin_x)
        .palette(palette)
        .on_mouse_down(actions.search_mouse_down)
        .on_clear(actions.clear_search);

    let mut content_col = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(renderer.render_header(
            data.clear_range,
            data.clear_range_select_open,
            data.total_entries_count,
            actions.toggle_clear_range_select,
            actions.dismiss_clear_range_select,
            &actions.select_clear_range,
            actions.request_clear_range,
        ))
        .child(renderer.render_disabled_banner(data.retention, actions.open_settings))
        .child(search_input)
        .child(renderer.render_selection_bar(
            data.selected_count,
            actions.clear_selection,
            actions.delete_selected,
        ));

    if data.groups.is_empty() {
        content_col =
            content_col.child(renderer.render_empty_state(!data.search_query.trim().is_empty()));
    } else {
        let mut groups_col = div().w_full().flex().flex_col().gap(px(14.0));
        for group in data.groups {
            groups_col = groups_col.child(renderer.render_day_group(group));
        }
        content_col = content_col.child(groups_col);

        if data.remaining_hidden_count > 0 {
            content_col = content_col.child(
                div().w_full().pt(px(4.0)).flex().justify_center().child(
                    Button::new(
                        "history-show-more-btn",
                        language.format_history_show_more(data.remaining_hidden_count),
                    )
                    .size(ButtonSize::Lg)
                    .palette(palette)
                    .on_click(actions.show_more),
                ),
            );
        }
    }

    page_shell(
        PageShellConfig {
            scroll_id: "page-scroll-history",
            scrollbar_id: "page-scrollbar-history",
            scroll_handle: data.scroll_handle,
            smooth_scroll: data.smooth_scroll,
            overlay_scrollbars: data.overlay_scrollbars,
            anim_id: "page-enter-history",
            palette,
        },
        content_col,
    )
}
