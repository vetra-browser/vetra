use gpui::{
    App, Context, IntoElement, MouseButton, MouseMoveEvent, Pixels, Point, Render, RenderImage,
    SharedString, SpringState, Window, div, img, prelude::*, px,
};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use crate::motion::{
    InteractiveMotion, PopupMotionState, apply_press_tint, effects_fast_spring, lerp_hsla,
    lerp_optional_hsla, spring_for_duration_ms,
};
use crate::platform::sync_popup_hwnd_rect;
use crate::widgets::{
    IconGlyph, OFF_WINDOW_CURSOR_COORD, UiPalette, VectorIcon, sync_window_hover_state,
};

pub const ADDRESS_SUGGESTION_ROW_HEIGHT_PX: f32 = 34.0;
pub const ADDRESS_SUGGESTION_ROW_GAP_PX: f32 = 2.0;
pub const ADDRESS_SUGGESTIONS_PADDING_PX: f32 = 5.0;
pub const ADDRESS_SUGGESTIONS_BORDER_PX: f32 = 1.0;
pub const ADDRESS_SUGGESTIONS_MIN_WIDTH_PX: f32 = 240.0;
pub const ADDRESS_SUGGESTIONS_GAP_BELOW_BAR_PX: f32 = 4.0;
pub const ADDRESS_SUGGESTIONS_SLIDE_OFFSET_PX: f32 = 8.0;

const ROW_SLOT_HEIGHT_PX: f32 = ADDRESS_SUGGESTION_ROW_HEIGHT_PX + ADDRESS_SUGGESTION_ROW_GAP_PX;
const LIST_ROW_SPRING_MS: u32 = 135;
const PIXEL_SETTLE_POS_EPSILON: f32 = 0.35;
const PIXEL_SETTLE_VEL_EPSILON: f32 = 4.0;
const POINTER_UNSUPPRESS_THRESHOLD_PX: f32 = 1.5;

pub fn address_suggestions_popup_height(item_count: usize) -> f32 {
    if item_count == 0 {
        return 0.0;
    }
    let rows_h = vetra_core::num::usize_to_f32(item_count) * ADDRESS_SUGGESTION_ROW_HEIGHT_PX;
    let gaps_h =
        vetra_core::num::usize_to_f32(item_count.saturating_sub(1)) * ADDRESS_SUGGESTION_ROW_GAP_PX;
    rows_h + gaps_h + ADDRESS_SUGGESTIONS_PADDING_PX * 2.0 + ADDRESS_SUGGESTIONS_BORDER_PX * 2.0
}

fn popup_chrome_vertical_overhead_px() -> f32 {
    // Top padding (5px) + bottom padding (5px - 2px trailing slot gap = 3px) + 2 * 1px border = 10px.
    (ADDRESS_SUGGESTIONS_PADDING_PX * 2.0 - ADDRESS_SUGGESTION_ROW_GAP_PX)
        + ADDRESS_SUGGESTIONS_BORDER_PX * 2.0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressSuggestionKind {
    Bookmark,
    History,
    Search,
}

#[derive(Clone)]
pub struct AddressSuggestionRow {
    pub url: String,
    pub title: String,
    pub display_url: String,
    pub favicon: Option<Arc<RenderImage>>,
    pub kind: AddressSuggestionKind,
}

pub type AddressSuggestionSelectHandler = Rc<dyn Fn(String, bool, &mut App)>;
pub type AddressSuggestionDeleteHandler = Rc<dyn Fn(String, &mut App)>;

struct LiveSuggestionRow {
    slot_id: u64,
    data: AddressSuggestionRow,
    height_spring: SpringState,
    settled: bool,
}

impl LiveSuggestionRow {
    fn opacity(&self) -> f32 {
        (self.height_spring.position / ROW_SLOT_HEIGHT_PX).clamp(0.0, 1.0)
    }
}

struct CollapsingSuggestionRow {
    slot_id: u64,
    insert_before_index: usize,
    data: AddressSuggestionRow,
    height_spring: SpringState,
    settled: bool,
}

impl CollapsingSuggestionRow {
    fn opacity(&self) -> f32 {
        (self.height_spring.position / ROW_SLOT_HEIGHT_PX).clamp(0.0, 1.0)
    }
}

pub struct AddressSuggestionsPopupView {
    palette: UiPalette,
    rows: Vec<LiveSuggestionRow>,
    collapsing_rows: Vec<CollapsingSuggestionRow>,
    next_slot_id: u64,
    selected_index: Option<usize>,
    delete_hint: Option<SharedString>,
    animations_enabled: bool,
    phase_motion: PopupMotionState,
    width_logical: f32,
    frozen_close_height_px: Option<f32>,
    was_animating_springs: bool,
    last_motion_step: Instant,
    popup_hwnd: usize,
    target_x_px: i32,
    target_y_px: i32,
    scale_factor: f32,
    last_synced_rect_px: Option<(i32, i32, i32, i32)>,
    hover_suppressed: bool,
    last_pointer_pos: Option<Point<Pixels>>,
    suppressed_pointer_pos: Option<Point<Pixels>>,
    on_select: AddressSuggestionSelectHandler,
    on_delete: AddressSuggestionDeleteHandler,
}

impl AddressSuggestionsPopupView {
    #[expect(
        clippy::too_many_arguments,
        reason = "popup view constructor receives flat UI state, palette, and callbacks"
    )]
    pub fn new(
        palette: &UiPalette,
        items: Vec<AddressSuggestionRow>,
        selected_index: Option<usize>,
        width_logical: f32,
        delete_hint: Option<SharedString>,
        animations_enabled: bool,
        on_select: AddressSuggestionSelectHandler,
        on_delete: AddressSuggestionDeleteHandler,
    ) -> Self {
        let now = Instant::now();
        let mut next_slot_id = 1_u64;
        let rows = items
            .into_iter()
            .map(|data| {
                let slot_id = next_slot_id;
                next_slot_id += 1;
                LiveSuggestionRow {
                    slot_id,
                    data,
                    height_spring: SpringState {
                        position: ROW_SLOT_HEIGHT_PX,
                        velocity: 0.0,
                    },
                    settled: true,
                }
            })
            .collect();

        Self {
            palette: *palette,
            rows,
            collapsing_rows: Vec::new(),
            next_slot_id,
            selected_index,
            delete_hint,
            animations_enabled,
            phase_motion: PopupMotionState::new(animations_enabled),
            width_logical: width_logical.max(ADDRESS_SUGGESTIONS_MIN_WIDTH_PX),
            frozen_close_height_px: None,
            was_animating_springs: false,
            last_motion_step: now,
            popup_hwnd: 0,
            target_x_px: 0,
            target_y_px: 0,
            scale_factor: 1.0,
            last_synced_rect_px: None,
            hover_suppressed: true,
            last_pointer_pos: None,
            suppressed_pointer_pos: None,
            on_select,
            on_delete,
        }
    }

    fn current_popup_height_logical(&self) -> f32 {
        if let Some(frozen) = self.frozen_close_height_px {
            return frozen;
        }
        let rows_h: f32 = self
            .rows
            .iter()
            .map(|r| r.height_spring.position.max(0.0))
            .sum::<f32>()
            + self
                .collapsing_rows
                .iter()
                .map(|c| c.height_spring.position.max(0.0))
                .sum::<f32>();
        (rows_h + popup_chrome_vertical_overhead_px())
            .max(popup_chrome_vertical_overhead_px() + 1.0)
    }

    pub fn begin_enter(
        &mut self,
        popup_hwnd: usize,
        target_left_px: i32,
        target_top_px: i32,
        width_logical: f32,
        scale_factor: f32,
        cx: &mut Context<Self>,
    ) {
        self.popup_hwnd = popup_hwnd;
        self.target_x_px = target_left_px;
        self.target_y_px = target_top_px;
        self.width_logical = width_logical.max(ADDRESS_SUGGESTIONS_MIN_WIDTH_PX);
        if scale_factor.is_finite() && scale_factor > 0.01 {
            self.scale_factor = scale_factor;
        }
        if !self.phase_motion.is_entered() {
            let now = Instant::now();
            self.last_motion_step = now;
            let initial_y_px = if self.animations_enabled {
                target_top_px
                    - vetra_core::num::f32_to_i32(
                        (ADDRESS_SUGGESTIONS_SLIDE_OFFSET_PX * self.scale_factor).round(),
                    )
            } else {
                target_top_px
            };
            let w_px = vetra_core::num::f32_to_i32(
                (self.width_logical * self.scale_factor).round().max(1.0),
            );
            let h_px = vetra_core::num::f32_to_i32(
                (self.current_popup_height_logical() * self.scale_factor)
                    .round()
                    .max(1.0),
            );
            self.last_synced_rect_px = Some((target_left_px, initial_y_px, w_px, h_px));
            self.phase_motion.begin_enter(now);
            cx.notify();
        }
    }

    pub fn set_palette(&mut self, palette: &UiPalette, cx: &mut Context<Self>) {
        self.palette = *palette;
        cx.notify();
    }

    pub fn set_delete_hint(&mut self, delete_hint: Option<SharedString>, cx: &mut Context<Self>) {
        if self.delete_hint != delete_hint {
            self.delete_hint = delete_hint;
            cx.notify();
        }
    }

    pub fn set_suggestions(
        &mut self,
        items: Vec<AddressSuggestionRow>,
        selected_index: Option<usize>,
        width_logical: f32,
        cx: &mut Context<Self>,
    ) {
        self.reconcile_suggestions(items, selected_index, width_logical);
        cx.notify();
    }

    fn reconcile_suggestions(
        &mut self,
        items: Vec<AddressSuggestionRow>,
        selected_index: Option<usize>,
        width_logical: f32,
    ) {
        self.selected_index = selected_index;
        self.frozen_close_height_px = None;
        self.width_logical = width_logical.max(ADDRESS_SUGGESTIONS_MIN_WIDTH_PX);

        let animate = self.animations_enabled && self.phase_motion.is_entered();
        if !animate {
            self.reconcile_suggestions_instant(items);
            return;
        }

        // Map each incoming URL to its new index (queue handles any duplicate URLs safely).
        let mut new_index_by_url: HashMap<String, VecDeque<usize>> = HashMap::new();
        for (new_idx, item) in items.iter().enumerate() {
            new_index_by_url
                .entry(item.url.clone())
                .or_default()
                .push_back(new_idx);
        }

        let new_len = items.len();
        let (mut surviving_by_new_idx, newly_collapsing) =
            self.partition_surviving_rows(&mut new_index_by_url, new_len);
        let mut revived_by_new_idx =
            self.reconcile_collapsing_rows(&mut new_index_by_url, newly_collapsing, new_len);

        let mut next_rows = Vec::with_capacity(new_len);
        for (idx, data) in items.into_iter().enumerate() {
            if let Some(mut existing) = surviving_by_new_idx.remove(&idx) {
                existing.data = data;
                if (ROW_SLOT_HEIGHT_PX - existing.height_spring.position).abs()
                    > PIXEL_SETTLE_POS_EPSILON
                    || existing.height_spring.velocity.abs() > PIXEL_SETTLE_VEL_EPSILON
                {
                    existing.settled = false;
                }
                next_rows.push(existing);
            } else if let Some(mut revived) = revived_by_new_idx.remove(&idx) {
                revived.data = data;
                revived.settled = false;
                next_rows.push(revived);
            } else {
                let slot_id = self.next_slot_id;
                self.next_slot_id += 1;
                next_rows.push(LiveSuggestionRow {
                    slot_id,
                    data,
                    height_spring: SpringState {
                        position: 0.0,
                        velocity: 0.0,
                    },
                    settled: false,
                });
            }
        }
        self.rows = next_rows;
    }

    fn reconcile_suggestions_instant(&mut self, items: Vec<AddressSuggestionRow>) {
        self.collapsing_rows.clear();
        let mut prev_ids: HashMap<String, VecDeque<u64>> = HashMap::new();
        for row in self.rows.drain(..) {
            prev_ids
                .entry(row.data.url)
                .or_default()
                .push_back(row.slot_id);
        }
        self.rows = items
            .into_iter()
            .map(|data| {
                let slot_id = prev_ids
                    .get_mut(&data.url)
                    .and_then(VecDeque::pop_front)
                    .unwrap_or_else(|| {
                        let id = self.next_slot_id;
                        self.next_slot_id += 1;
                        id
                    });
                LiveSuggestionRow {
                    slot_id,
                    data,
                    height_spring: SpringState {
                        position: ROW_SLOT_HEIGHT_PX,
                        velocity: 0.0,
                    },
                    settled: true,
                }
            })
            .collect();
    }

    fn partition_surviving_rows(
        &mut self,
        new_index_by_url: &mut HashMap<String, VecDeque<usize>>,
        new_len: usize,
    ) -> (
        HashMap<usize, LiveSuggestionRow>,
        Vec<CollapsingSuggestionRow>,
    ) {
        let old_rows = std::mem::take(&mut self.rows);
        let mut surviving_by_new_idx: HashMap<usize, LiveSuggestionRow> = HashMap::new();
        let mut newly_collapsing: Vec<CollapsingSuggestionRow> = Vec::new();
        let mut last_survivor_new_idx: Option<usize> = None;

        for row in old_rows {
            if let Some(new_idx) = new_index_by_url
                .get_mut(&row.data.url)
                .and_then(VecDeque::pop_front)
            {
                last_survivor_new_idx = Some(new_idx);
                surviving_by_new_idx.insert(new_idx, row);
            } else if row.height_spring.position > PIXEL_SETTLE_POS_EPSILON {
                let insert_before = last_survivor_new_idx.map_or(0, |idx| (idx + 1).min(new_len));
                newly_collapsing.push(CollapsingSuggestionRow {
                    slot_id: row.slot_id,
                    insert_before_index: insert_before,
                    data: row.data,
                    height_spring: row.height_spring,
                    settled: false,
                });
            }
        }

        (surviving_by_new_idx, newly_collapsing)
    }

    fn reconcile_collapsing_rows(
        &mut self,
        new_index_by_url: &mut HashMap<String, VecDeque<usize>>,
        newly_collapsing: Vec<CollapsingSuggestionRow>,
        new_len: usize,
    ) -> HashMap<usize, LiveSuggestionRow> {
        // Clamp any already-collapsing rows to the new list length, and revive any URL that
        // re-entered the results mid-collapse.
        let mut kept_collapsing: Vec<CollapsingSuggestionRow> = Vec::new();
        let mut revived_by_new_idx: HashMap<usize, LiveSuggestionRow> = HashMap::new();
        for mut collapsing in self.collapsing_rows.drain(..) {
            if let Some(new_idx) = new_index_by_url
                .get_mut(&collapsing.data.url)
                .and_then(VecDeque::pop_front)
            {
                revived_by_new_idx.insert(
                    new_idx,
                    LiveSuggestionRow {
                        slot_id: collapsing.slot_id,
                        data: collapsing.data,
                        height_spring: collapsing.height_spring,
                        settled: false,
                    },
                );
            } else if collapsing.height_spring.position > PIXEL_SETTLE_POS_EPSILON {
                collapsing.insert_before_index = collapsing.insert_before_index.min(new_len);
                kept_collapsing.push(collapsing);
            }
        }
        kept_collapsing.extend(newly_collapsing);
        self.collapsing_rows = kept_collapsing;
        revived_by_new_idx
    }

    pub fn set_selected_index(&mut self, selected_index: Option<usize>, cx: &mut Context<Self>) {
        let suppressed_changed = self.suppress_hover_state();
        if self.selected_index != selected_index || suppressed_changed {
            self.selected_index = selected_index;
            cx.notify();
        }
    }

    pub fn suppress_hover_until_pointer_move(&mut self, cx: &mut Context<Self>) {
        if self.suppress_hover_state() {
            cx.notify();
        }
    }

    fn suppress_hover_state(&mut self) -> bool {
        let was_suppressed = self.hover_suppressed;
        self.hover_suppressed = true;
        self.suppressed_pointer_pos = self.last_pointer_pos;
        !was_suppressed
    }

    fn handle_pointer_move(&mut self, position: Point<Pixels>) -> bool {
        let off_threshold = OFF_WINDOW_CURSOR_COORD * 0.5;
        if f32::from(position.x) <= off_threshold || f32::from(position.y) <= off_threshold {
            self.last_pointer_pos = None;
            return false;
        }
        self.last_pointer_pos = Some(position);
        if !self.hover_suppressed {
            return false;
        }
        let moved_enough = match self.suppressed_pointer_pos {
            Some(anchor) => {
                (f32::from(position.x - anchor.x)).abs() > POINTER_UNSUPPRESS_THRESHOLD_PX
                    || (f32::from(position.y - anchor.y)).abs() > POINTER_UNSUPPRESS_THRESHOLD_PX
            }
            None => true,
        };
        if moved_enough {
            self.hover_suppressed = false;
            self.suppressed_pointer_pos = None;
            true
        } else {
            false
        }
    }

    pub fn begin_close(&mut self, cx: &mut Context<Self>) {
        if !self.phase_motion.is_closing() {
            self.frozen_close_height_px = Some(self.current_popup_height_logical());
            let _ = self.phase_motion.begin_exit(Instant::now());
            cx.notify();
        }
    }

    fn step_motion_at(&mut self, now: Instant) -> (f32, bool) {
        if !self.animations_enabled {
            let phase = if self.phase_motion.is_closing() {
                0.0
            } else {
                1.0
            };
            self.collapsing_rows.clear();
            self.was_animating_springs = false;
            self.last_motion_step = now;
            return (phase, false);
        }
        if !self.phase_motion.is_entered() && !self.phase_motion.is_closing() {
            self.was_animating_springs = false;
            self.last_motion_step = now;
            return (0.0, false);
        }

        let phase_frame = self.phase_motion.step(now);
        let phase = phase_frame.phase;
        let phase_animating = phase_frame.animating;

        let raw_dt = now
            .saturating_duration_since(self.last_motion_step)
            .as_secs_f32()
            .min(0.05);
        let dt = if self.was_animating_springs {
            raw_dt
        } else {
            raw_dt.min(1.0 / 60.0)
        };
        self.last_motion_step = now;

        let mut springs_animating = false;
        if !self.phase_motion.is_closing() {
            let row_cfg =
                spring_for_duration_ms(LIST_ROW_SPRING_MS, 1.0).unwrap_or_else(effects_fast_spring);

            for row in &mut self.rows {
                if !row.settled {
                    if dt > 0.0 {
                        row.height_spring = row_cfg.step(row.height_spring, ROW_SLOT_HEIGHT_PX, dt);
                        if (row.height_spring.position - ROW_SLOT_HEIGHT_PX).abs()
                            <= PIXEL_SETTLE_POS_EPSILON
                            && row.height_spring.velocity.abs() <= PIXEL_SETTLE_VEL_EPSILON
                        {
                            row.height_spring = SpringState {
                                position: ROW_SLOT_HEIGHT_PX,
                                velocity: 0.0,
                            };
                            row.settled = true;
                        }
                    }
                    if !row.settled {
                        springs_animating = true;
                    }
                }
            }

            for collapsing in &mut self.collapsing_rows {
                if !collapsing.settled {
                    if dt > 0.0 {
                        collapsing.height_spring = row_cfg.step(collapsing.height_spring, 0.0, dt);
                        if collapsing.height_spring.position <= PIXEL_SETTLE_POS_EPSILON
                            && collapsing.height_spring.velocity.abs() <= PIXEL_SETTLE_VEL_EPSILON
                        {
                            collapsing.height_spring = SpringState {
                                position: 0.0,
                                velocity: 0.0,
                            };
                            collapsing.settled = true;
                        }
                    }
                    if !collapsing.settled {
                        springs_animating = true;
                    }
                }
            }
            self.collapsing_rows.retain(|c| !c.settled);
        }

        self.was_animating_springs = springs_animating && dt > 0.0;
        let animating = phase_animating || springs_animating;
        (phase, animating)
    }

    fn step_motion(&mut self, window: &mut Window, cx: &mut Context<Self>) -> f32 {
        let now = Instant::now();
        let (phase, animating) = self.step_motion_at(now);

        if self.popup_hwnd != 0
            && (self.phase_motion.is_entered() || self.phase_motion.is_closing())
        {
            let y_offset_logical = -ADDRESS_SUGGESTIONS_SLIDE_OFFSET_PX * (1.0 - phase);
            let x_px = self.target_x_px;
            let y_px = self.target_y_px
                + vetra_core::num::f32_to_i32((y_offset_logical * self.scale_factor).round());
            let w_px = vetra_core::num::f32_to_i32(
                (self.width_logical * self.scale_factor).round().max(1.0),
            );
            let h_px = vetra_core::num::f32_to_i32(
                (self.current_popup_height_logical() * self.scale_factor)
                    .round()
                    .max(1.0),
            );
            let next_rect = (x_px, y_px, w_px, h_px);
            if self.last_synced_rect_px != Some(next_rect) {
                let (move_pos, resize) = match self.last_synced_rect_px {
                    Some((px_x, px_y, px_w, px_h)) => {
                        (px_x != x_px || px_y != y_px, px_w != w_px || px_h != h_px)
                    }
                    None => (true, true),
                };
                self.last_synced_rect_px = Some(next_rect);
                let hwnd = self.popup_hwnd;
                cx.foreground_executor()
                    .spawn(async move {
                        sync_popup_hwnd_rect(hwnd, x_px, y_px, w_px, h_px, move_pos, resize);
                    })
                    .detach();
            }
        }

        if animating {
            window.request_animation_frame();
        }
        phase
    }

    fn render_row_content(
        item: &AddressSuggestionRow,
        palette: &UiPalette,
        title_color: gpui::Hsla,
        url_color: gpui::Hsla,
        icon_color: gpui::Hsla,
    ) -> (impl IntoElement, impl IntoElement) {
        let clean_title = item.title.trim();
        let has_distinct_title = !clean_title.is_empty()
            && !clean_title.eq_ignore_ascii_case(&item.url)
            && !clean_title.eq_ignore_ascii_case(&item.display_url);
        let title_text = SharedString::from(if has_distinct_title {
            clean_title.to_string()
        } else {
            item.display_url.clone()
        });
        let url_text = (has_distinct_title && !item.display_url.is_empty())
            .then(|| SharedString::from(item.display_url.clone()));

        let leading = if let Some(image) = item.favicon.clone() {
            div()
                .w(px(16.0))
                .h(px(16.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .child(img(image).w(px(15.0)).h(px(15.0)).rounded(px(2.0)))
        } else {
            let (glyph, color) = match item.kind {
                AddressSuggestionKind::Bookmark => (IconGlyph::Globe, icon_color),
                AddressSuggestionKind::Search => (IconGlyph::Search, icon_color),
                AddressSuggestionKind::History => (IconGlyph::History, icon_color),
            };
            div()
                .w(px(16.0))
                .h(px(16.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .text_color(color)
                .child(VectorIcon::new(glyph).size(14.0))
        };

        let mut text_row = div()
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .overflow_hidden()
            .child(
                div()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(13.0))
                    .line_height(px(18.0))
                    .text_color(title_color)
                    .child(title_text),
            );

        if let Some(secondary_url) = url_text {
            text_row = text_row
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(12.0))
                        .line_height(px(18.0))
                        .text_color(palette.text_muted)
                        .child("—"),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(12.5))
                        .line_height(px(18.0))
                        .text_color(url_color)
                        .child(secondary_url),
                );
        }

        (leading, text_row)
    }

    fn render_collapsing_row(
        collapsing: &CollapsingSuggestionRow,
        palette: &UiPalette,
    ) -> impl IntoElement {
        let height_px = collapsing.height_spring.position.max(0.0);
        let opacity = collapsing.opacity();
        let (leading, text_row) = Self::render_row_content(
            &collapsing.data,
            palette,
            palette.text_primary,
            palette.link,
            palette.text_muted,
        );
        let mut row = div()
            .w_full()
            .h(px(ADDRESS_SUGGESTION_ROW_HEIGHT_PX))
            .px(px(10.0))
            .rounded(px(6.0))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .child(leading)
            .child(text_row);
        if collapsing.data.kind == AddressSuggestionKind::Bookmark {
            row = row.child(
                div()
                    .w(px(20.0))
                    .h(px(20.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(palette.link)
                    .child(VectorIcon::new(IconGlyph::BookmarkFilled).size(13.0)),
            );
        }
        div()
            .id(("address-suggestion-collapsing", collapsing.slot_id))
            .w_full()
            .h(px(height_px))
            .flex_shrink_0()
            .overflow_hidden()
            .opacity(opacity)
            .child(row)
    }
}

struct SuggestionRowRenderContext {
    slot_id: u64,
    is_selected: bool,
    hover_suppressed: bool,
    closing: bool,
    palette: UiPalette,
    item: AddressSuggestionRow,
    delete_hint: Option<SharedString>,
    on_select: AddressSuggestionSelectHandler,
    on_delete: AddressSuggestionDeleteHandler,
}

impl SuggestionRowRenderContext {
    fn render_trailing_actions(&self, active_mix: f32, actions_opacity: f32) -> impl IntoElement {
        let palette = self.palette;
        let slot_id = self.slot_id;
        let mut trailing = div()
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0));

        if let Some(ref hint) = self.delete_hint
            && (self.is_selected || active_mix > 0.02)
        {
            trailing = trailing.child(
                div()
                    .flex_shrink_0()
                    .px(px(5.0))
                    .py(px(1.0))
                    .rounded(px(4.0))
                    .bg(palette.control_bg.opacity(0.75))
                    .border_1()
                    .border_color(palette.control_border.opacity(0.65))
                    .text_size(px(11.0))
                    .line_height(px(15.0))
                    .text_color(palette.text_muted)
                    .opacity(active_mix)
                    .child(hint.clone()),
            );
        }

        let cb_del = self.on_delete.clone();
        let u_del = self.item.url.clone();
        let mut delete_btn = div()
            .id(("address-suggestion-delete", slot_id))
            .w(px(24.0))
            .h(px(24.0))
            .flex_shrink_0()
            .rounded(px(5.0))
            .flex()
            .items_center()
            .justify_center()
            .text_color(palette.text_muted)
            .opacity(actions_opacity)
            .hover(move |s| {
                s.bg(palette.danger_bg.opacity(0.85))
                    .text_color(palette.text_strong)
            })
            .child(VectorIcon::new(IconGlyph::Trash2).size(13.0));
        #[cfg(test)]
        {
            delete_btn =
                delete_btn.debug_selector(move || format!("address-suggestion-delete-{slot_id}"));
        }

        if !self.closing {
            delete_btn = delete_btn
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .on_mouse_up(MouseButton::Middle, |_, _, cx| {
                    cx.stop_propagation();
                })
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    cb_del(u_del.clone(), cx);
                });
        }

        trailing.child(delete_btn)
    }

    fn render_motion_row(self) -> impl IntoElement {
        let slot_id = self.slot_id;
        let is_selected = self.is_selected;
        InteractiveMotion::new(("address-suggestion-row", slot_id), move |frame| {
            let palette = self.palette;
            let active_mix = frame.active;
            let hover_mix = if self.hover_suppressed {
                0.0
            } else {
                frame.hover
            };
            let selected_bg = palette.accent_bg.opacity(0.22);
            let base_bg = lerp_optional_hsla(None, Some(selected_bg), active_mix);
            let hover_bg = if active_mix > 0.5 {
                Some(selected_bg)
            } else {
                Some(palette.popup_item_hover_bg)
            };
            let mut bg = lerp_optional_hsla(base_bg, hover_bg, hover_mix * (1.0 - active_mix));
            if frame.press > 0.001
                && let Some(c) = bg
            {
                bg = Some(apply_press_tint(c, frame.press));
            }

            let title_color = lerp_hsla(palette.text_primary, palette.text_strong, active_mix);
            let url_color = lerp_hsla(palette.link, palette.link_hover, active_mix);
            let icon_color = lerp_hsla(palette.text_muted, palette.link, active_mix);
            let (leading, text_row) = AddressSuggestionsPopupView::render_row_content(
                &self.item,
                &palette,
                title_color,
                url_color,
                icon_color,
            );

            let mut el = div()
                .id(("address-suggestion-item", slot_id))
                .w_full()
                .h(px(ADDRESS_SUGGESTION_ROW_HEIGHT_PX))
                .px(px(10.0))
                .rounded(px(6.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .cursor_default()
                .child(leading)
                .child(text_row);
            #[cfg(test)]
            {
                el = el.debug_selector(move || format!("address-suggestion-item-{slot_id}"));
            }

            let actions_opacity = active_mix.max(hover_mix);
            match self.item.kind {
                AddressSuggestionKind::Bookmark => {
                    let badge = div()
                        .w(px(20.0))
                        .h(px(20.0))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(palette.link)
                        .child(VectorIcon::new(IconGlyph::BookmarkFilled).size(13.0));
                    #[cfg(test)]
                    let badge = badge
                        .debug_selector(move || format!("address-suggestion-bookmark-{slot_id}"));
                    el = el.child(badge);
                }
                AddressSuggestionKind::History if self.is_selected || actions_opacity > 0.02 => {
                    el = el.child(self.render_trailing_actions(active_mix, actions_opacity));
                }
                AddressSuggestionKind::History | AddressSuggestionKind::Search => {}
            }

            if let Some(fill) = bg {
                el = el.bg(fill);
            }

            if !self.closing {
                let cb = self.on_select.clone();
                let u = self.item.url.clone();
                let cb_mid = self.on_select.clone();
                let u_mid = self.item.url.clone();
                el = el
                    .on_click(move |event, _window, cx| {
                        let bg_tab = event.modifiers().control || event.modifiers().platform;
                        cb(u.clone(), bg_tab, cx);
                    })
                    .on_mouse_up(MouseButton::Middle, move |_event, _window, cx| {
                        cb_mid(u_mid.clone(), true, cx);
                    });
            }

            el
        })
        .active(is_selected)
        .hover_spring(Some(effects_fast_spring()))
        .active_spring(Some(effects_fast_spring()))
    }
}

impl Render for AddressSuggestionsPopupView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        if self.hover_suppressed
            && self.suppressed_pointer_pos.is_none()
            && window.is_window_hovered()
        {
            let pos = window.mouse_position();
            let off_threshold = OFF_WINDOW_CURSOR_COORD * 0.5;
            if f32::from(pos.x) > off_threshold && f32::from(pos.y) > off_threshold {
                self.last_pointer_pos = Some(pos);
                self.suppressed_pointer_pos = Some(pos);
            }
        }
        let hover_suppressed = self.hover_suppressed;
        let opacity = self.step_motion(window, cx);
        let palette = self.palette;
        let selected_index = self.selected_index;
        let closing = self.phase_motion.is_closing();
        let live_count = self.rows.len();

        let mut rows_col = div().size_full().overflow_hidden().flex().flex_col();

        for (idx, live_row) in self.rows.iter().enumerate() {
            for collapsing in self
                .collapsing_rows
                .iter()
                .filter(|c| c.insert_before_index == idx)
            {
                rows_col = rows_col.child(Self::render_collapsing_row(collapsing, &palette));
            }

            let row = SuggestionRowRenderContext {
                slot_id: live_row.slot_id,
                is_selected: selected_index == Some(idx),
                hover_suppressed,
                closing,
                palette,
                item: live_row.data.clone(),
                delete_hint: self.delete_hint.clone(),
                on_select: self.on_select.clone(),
                on_delete: self.on_delete.clone(),
            }
            .render_motion_row();

            rows_col = rows_col.child(
                div()
                    .w_full()
                    .h(px(live_row.height_spring.position.max(0.0)))
                    .flex_shrink_0()
                    .overflow_hidden()
                    .opacity(live_row.opacity())
                    .child(row),
            );
        }

        for collapsing in self
            .collapsing_rows
            .iter()
            .filter(|c| c.insert_before_index >= live_count)
        {
            rows_col = rows_col.child(Self::render_collapsing_row(collapsing, &palette));
        }

        let bottom_pad = (ADDRESS_SUGGESTIONS_PADDING_PX - ADDRESS_SUGGESTION_ROW_GAP_PX).max(0.0);
        div()
            .id("address-suggestions-popup")
            .size_full()
            .rounded(px(8.0))
            .bg(palette.popup_bg)
            .border_1()
            .border_color(palette.popup_border)
            .pt(px(ADDRESS_SUGGESTIONS_PADDING_PX))
            .pb(px(bottom_pad))
            .px(px(ADDRESS_SUGGESTIONS_PADDING_PX))
            .overflow_hidden()
            .opacity(opacity)
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _window, cx| {
                if this.handle_pointer_move(event.position) {
                    cx.notify();
                }
            }))
            .child(rows_col)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use vetra_core::StyleSheet;

    fn sample_row(url: &str) -> AddressSuggestionRow {
        AddressSuggestionRow {
            url: url.to_string(),
            title: url.to_string(),
            display_url: url.to_string(),
            favicon: None,
            kind: AddressSuggestionKind::History,
        }
    }

    fn test_view(urls: &[&str], animations_enabled: bool) -> AddressSuggestionsPopupView {
        let palette = UiPalette::from_stylesheet(&StyleSheet::default_theme());
        let items = urls.iter().map(|u| sample_row(u)).collect();
        let mut view = AddressSuggestionsPopupView::new(
            &palette,
            items,
            None,
            400.0,
            None,
            animations_enabled,
            Rc::new(|_, _, _| {}),
            Rc::new(|_, _| {}),
        );
        view.phase_motion.force_settled_open();
        view
    }

    #[test]
    fn removed_rows_collapse_survivors_stay_full_and_new_rows_expand_without_overlap() {
        let mut view = test_view(
            &[
                "https://ozon.test",
                "https://rick.test",
                "https://cef.test",
                "https://modern.test",
            ],
            true,
        );
        let id_rick = view.rows[1].slot_id;
        let id_modern = view.rows[3].slot_id;
        let t0 = view.last_motion_step;

        view.reconcile_suggestions(
            vec![
                sample_row("https://rick.test"),
                sample_row("https://js.test"),
                sample_row("https://modern.test"),
                sample_row("https://json.test"),
            ],
            Some(0),
            400.0,
        );

        // Survivors preserve IDs and remain full height; new rows start at 0px to expand in.
        assert_eq!(view.rows[0].slot_id, id_rick);
        assert_eq!(view.rows[0].height_spring.position, ROW_SLOT_HEIGHT_PX);
        assert_eq!(view.rows[1].height_spring.position, 0.0);
        assert_eq!(view.rows[2].slot_id, id_modern);
        assert_eq!(view.rows[2].height_spring.position, ROW_SLOT_HEIGHT_PX);
        assert_eq!(view.rows[3].height_spring.position, 0.0);

        // Removed rows collapse at their relative positions: ozon before rick (0), cef after rick (1).
        assert_eq!(view.collapsing_rows.len(), 2);
        assert_eq!(view.collapsing_rows[0].data.url, "https://ozon.test");
        assert_eq!(view.collapsing_rows[0].insert_before_index, 0);
        assert_eq!(view.collapsing_rows[1].data.url, "https://cef.test");
        assert_eq!(view.collapsing_rows[1].insert_before_index, 1);

        // Total height remains invariant throughout equal-count swap (4 -> 4).
        let expected_h = address_suggestions_popup_height(4);
        assert!((view.current_popup_height_logical() - expected_h).abs() < 0.05);

        let mut now = t0;
        for _ in 0..40 {
            now += Duration::from_millis(16);
            let (_, animating) = view.step_motion_at(now);
            assert!((view.current_popup_height_logical() - expected_h).abs() < 0.5);
            if !animating {
                break;
            }
        }
        assert!(view.collapsing_rows.is_empty());
        assert!(view.rows.iter().all(|r| r.settled));
        assert!((view.current_popup_height_logical() - expected_h).abs() < 0.01);
    }

    #[test]
    fn reviving_collapsing_row_continues_from_current_height_and_preserves_slot_id() {
        let mut view = test_view(&["https://a.test", "https://b.test"], true);
        let id_a = view.rows[0].slot_id;
        let t0 = view.last_motion_step;

        view.reconcile_suggestions(vec![sample_row("https://b.test")], None, 400.0);
        let t1 = t0 + Duration::from_millis(32);
        let _ = view.step_motion_at(t1);
        let mid_h = view.collapsing_rows[0].height_spring.position;
        assert!(mid_h > 1.0 && mid_h < ROW_SLOT_HEIGHT_PX - 1.0);

        view.reconcile_suggestions(
            vec![sample_row("https://a.test"), sample_row("https://b.test")],
            None,
            400.0,
        );
        assert!(view.collapsing_rows.is_empty());
        assert_eq!(view.rows[0].slot_id, id_a);
        assert!((view.rows[0].height_spring.position - mid_h).abs() < 0.01);
    }

    #[test]
    fn shrinking_list_animates_popup_height_smoothly_to_exact_target() {
        let mut view = test_view(
            &[
                "https://a.test",
                "https://b.test",
                "https://c.test",
                "https://d.test",
            ],
            true,
        );
        let start_h = address_suggestions_popup_height(4);
        let end_h = address_suggestions_popup_height(2);
        let t0 = view.last_motion_step;

        view.reconcile_suggestions(
            vec![sample_row("https://a.test"), sample_row("https://b.test")],
            None,
            400.0,
        );
        assert!((view.current_popup_height_logical() - start_h).abs() < 0.01);

        let mut now = t0;
        let mut saw_intermediate = false;
        for _ in 0..40 {
            now += Duration::from_millis(16);
            let (_, animating) = view.step_motion_at(now);
            let cur = view.current_popup_height_logical();
            if cur < start_h - 1.0 && cur > end_h + 1.0 {
                saw_intermediate = true;
            }
            if !animating {
                break;
            }
        }
        assert!(saw_intermediate);
        assert!(view.collapsing_rows.is_empty());
        assert!((view.current_popup_height_logical() - end_h).abs() < 0.01);
    }

    #[test]
    fn hover_suppression_clears_on_real_pointer_movement_and_reengages_on_keyboard_navigation() {
        let mut view = test_view(&["https://a.test", "https://b.test"], true);
        assert!(view.hover_suppressed);

        // Moving into the popup from outside unsuppresses hover immediately.
        assert!(view.handle_pointer_move(gpui::point(px(40.0), px(20.0))));
        assert!(!view.hover_suppressed);

        // Keyboard navigation suppresses hover while anchoring the stationary cursor position.
        assert!(view.suppress_hover_state());
        assert!(view.hover_suppressed);

        // Sub-threshold jitter or off-window reset does not restore hover.
        assert!(!view.handle_pointer_move(gpui::point(px(40.5), px(20.5))));
        assert!(view.hover_suppressed);
        assert!(!view.handle_pointer_move(gpui::point(
            px(OFF_WINDOW_CURSOR_COORD),
            px(OFF_WINDOW_CURSOR_COORD),
        )));
        assert!(view.hover_suppressed);

        // Real pointer movement restores hover.
        assert!(view.handle_pointer_move(gpui::point(px(48.0), px(20.0))));
        assert!(!view.hover_suppressed);
    }
}
