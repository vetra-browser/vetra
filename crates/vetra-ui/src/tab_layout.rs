use gpui::{Animation, AnimationExt, Hsla, RenderImage, div, img, prelude::*, px};
use std::cell::Cell;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::debug;
use vetra_core::{
    BrowserCommand, BrowserEvent, BrowserState, CloseTabPolicy, ScriptEngine, StyleSheet, TabId,
    TabLifecycle, TextInputState,
};
use vetra_engine::WebEngine;

use crate::motion::{InteractiveMotion, lerp_hsla};
use crate::text_input::TextSelectionDrag;
use crate::widgets::{IconGlyph, SelectState, UiPalette, VectorIcon};
use crate::{
    NAV_CONTROL_INNER_HEIGHT_PX, TAB_CONTROL_INNER_HEIGHT_PX, TAB_FAVICON_SIZE_PX,
    TAB_SPINNER_PERIOD_MS, TabLeadingVisual, address_bar_text_for_tab,
};

pub(crate) const TAB_DRAG_THRESHOLD_PX: f32 = 4.0;
pub(crate) const PINNED_ICON_ONLY_TAB_WIDTH_PX: f32 = 36.0;
pub(crate) const VERTICAL_PINNED_TILE_MIN_WIDTH_PX: f32 = 34.0;
pub(crate) const TAB_DETACH_THRESHOLD_DOWN_PX: f32 = 34.0;
pub(crate) const TAB_DETACH_THRESHOLD_UP_PX: f32 = 28.0;
pub(crate) const TAB_DRAG_HOVER_RAISE_DELAY: Duration = Duration::from_millis(350);
const TAB_DOCK_ZONE_MARGIN_TOP_PX: f32 = 10.0;
const TAB_DOCK_ZONE_MARGIN_BOTTOM_PX: f32 = 14.0;
const TAB_DOCK_ZONE_MARGIN_X_PX: f32 = 10.0;
const TAB_DRAG_SWAP_OVERLAP_FRAC: f32 = 0.35;
const TAB_DRAG_DIRECTION_REVERSE_PX: f32 = 6.0;
#[cfg(test)]
pub(crate) const TAB_DRAG_AUTOSCROLL_EDGE_PX: f32 = 28.0;
#[cfg(not(test))]
const TAB_DRAG_AUTOSCROLL_EDGE_PX: f32 = 28.0;
const TAB_DRAG_AUTOSCROLL_MAX_SPEED_PX: f32 = 12.0;

#[derive(Debug, Clone, Copy)]
pub(crate) struct TabDragState {
    pub(crate) tab_id: TabId,
    /// Window-logical X where the left mouse button was pressed down.
    pub(crate) start_x: f32,
    /// Window-logical Y where the left mouse button was pressed down.
    pub(crate) start_y: f32,
    /// Cursor distance from the tab's visual left edge when drag was armed.
    pub(crate) grab_offset_x: f32,
    /// Cursor distance from the tab's visual top edge when drag was armed.
    pub(crate) grab_offset_y: f32,
    /// Current pointer X in window-logical coordinates (or Y for 1D vertical drag).
    pub(crate) current_x: f32,
    /// Full window-logical pointer X (used for 2D pinned-grid drag in vertical tab strips).
    pub(crate) pointer_x: f32,
    /// Full window-logical pointer Y (used for 2D pinned-grid drag in vertical tab strips).
    pub(crate) pointer_y: f32,
    /// Cursor distance from the tab's visual left edge when drag was armed (X axis, even in vertical strips).
    pub(crate) grab_offset_2d_x: f32,
    /// Furthest visual left X reached in the active `move_dir` (turning-point anchor).
    pub(crate) turn_anchor_left: f32,
    /// Active drag movement direction: `+1` right, `-1` left, `0` not yet established.
    pub(crate) move_dir: i8,
    /// True once pointer moved at least `TAB_DRAG_THRESHOLD_PX`.
    pub(crate) dragging: bool,
    /// True if tab order changed at least once during this drag.
    pub(crate) dirty: bool,
    /// Original host window when this drag started (for `Escape` rollback across windows).
    pub(crate) origin_host_id: Option<u64>,
    /// Original tab index inside `origin_host_id` (or current window) when drag started.
    pub(crate) origin_tab_index: usize,
}

pub(crate) fn exceeds_tab_drag_threshold(
    start_x: f32,
    start_y: f32,
    cur_x: f32,
    cur_y: f32,
) -> bool {
    let dx = cur_x - start_x;
    let dy = cur_y - start_y;
    (dx * dx + dy * dy).sqrt() >= TAB_DRAG_THRESHOLD_PX
}

pub(crate) fn should_detach_tab_from_strip(cur_y: f32, strip_top: f32, strip_bottom: f32) -> bool {
    cur_y > strip_bottom + TAB_DETACH_THRESHOLD_DOWN_PX
        || cur_y < strip_top - TAB_DETACH_THRESHOLD_UP_PX
}

pub(crate) fn is_point_in_tab_strip_dock_zone(
    cur_x: f32,
    cur_y: f32,
    bar_left: f32,
    bar_top: f32,
    bar_right: f32,
    bar_bottom: f32,
) -> bool {
    cur_x >= bar_left - TAB_DOCK_ZONE_MARGIN_X_PX
        && cur_x <= bar_right + TAB_DOCK_ZONE_MARGIN_X_PX
        && cur_y >= bar_top - TAB_DOCK_ZONE_MARGIN_TOP_PX
        && cur_y <= bar_bottom + TAB_DOCK_ZONE_MARGIN_BOTTOM_PX
}

pub(crate) fn compute_tab_dock_insert_index(
    cursor_x: f32,
    tab_bounds: &[(TabId, f32, f32)],
) -> usize {
    for (idx, &(_, left, width)) in tab_bounds.iter().enumerate() {
        if cursor_x < left + width * 0.5 {
            return idx;
        }
    }
    tab_bounds.len()
}

pub(crate) fn compute_vertical_pinned_dock_insert_index(
    cursor_x: f32,
    cursor_y: f32,
    pinned_rects: &[(TabId, f32, f32, f32, f32)],
) -> usize {
    for (idx, &(_, rx, ry, rw, rh)) in pinned_rects.iter().enumerate() {
        if cursor_y < ry {
            return idx;
        }
        if cursor_y <= ry + rh && cursor_x < rx + rw * 0.5 {
            return idx;
        }
    }
    pinned_rects.len()
}

pub(crate) fn compute_detached_tab_grab_x(
    grab_offset_x: f32,
    source_tab_width: f32,
    target_tab_width: f32,
) -> f32 {
    let target_w = target_tab_width.max(24.0);
    let frac = (grab_offset_x / source_tab_width.max(1.0)).clamp(0.12, 0.88);
    let edge = 12.0_f32.min(target_w * 0.25);
    (frac * target_w).clamp(edge, (target_w - edge).max(edge))
}

/// Tracks hover dwell over a compatible background Vetra window during a detached-tab drag so
/// holding over any visible part of that window (even outside its tab strip) raises it directly
/// beneath the dragged window without stealing focus mid-drag.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct DetachedDragHoverRaise {
    target_hwnd: Option<usize>,
    entered_at: Option<Instant>,
    raised: bool,
}

impl DetachedDragHoverRaise {
    pub(crate) fn is_pending(&self) -> bool {
        self.target_hwnd.is_some() && !self.raised
    }

    pub(crate) fn target_hwnd(&self) -> Option<usize> {
        self.target_hwnd
    }

    pub(crate) fn update(&mut self, hovered_hwnd: Option<usize>, now: Instant) -> Option<usize> {
        if hovered_hwnd != self.target_hwnd {
            self.target_hwnd = hovered_hwnd;
            self.entered_at = hovered_hwnd.map(|_| now);
            self.raised = false;
            return None;
        }
        if let (Some(hwnd), Some(entered_at)) = (self.target_hwnd, self.entered_at)
            && !self.raised
            && now.saturating_duration_since(entered_at) >= TAB_DRAG_HOVER_RAISE_DELAY
        {
            self.raised = true;
            return Some(hwnd);
        }
        None
    }
}

pub(crate) fn compute_tab_drag_visual_left(
    drag: TabDragState,
    dragged_width: f32,
    viewport_left: f32,
    viewport_right: f32,
) -> f32 {
    let desired_left = drag.current_x - drag.grab_offset_x;
    if viewport_right > viewport_left + dragged_width {
        desired_left.clamp(viewport_left, viewport_right - dragged_width)
    } else {
        desired_left
    }
}

pub(crate) fn compute_tab_drag_visual_dx(
    drag: TabDragState,
    current_slot_left: f32,
    dragged_width: f32,
    viewport_left: f32,
    viewport_right: f32,
) -> f32 {
    compute_tab_drag_visual_left(drag, dragged_width, viewport_left, viewport_right)
        - current_slot_left
}

pub(crate) fn step_tab_drag_direction(
    move_dir: &mut i8,
    turn_anchor_left: &mut f32,
    visual_left: f32,
) {
    match *move_dir {
        1 => {
            if visual_left > *turn_anchor_left {
                *turn_anchor_left = visual_left;
            } else if *turn_anchor_left - visual_left >= TAB_DRAG_DIRECTION_REVERSE_PX {
                *move_dir = -1;
                *turn_anchor_left = visual_left;
            }
        }
        -1 => {
            if visual_left < *turn_anchor_left {
                *turn_anchor_left = visual_left;
            } else if visual_left - *turn_anchor_left >= TAB_DRAG_DIRECTION_REVERSE_PX {
                *move_dir = 1;
                *turn_anchor_left = visual_left;
            }
        }
        _ => {
            let delta = visual_left - *turn_anchor_left;
            if delta > 0.05 {
                *move_dir = 1;
                *turn_anchor_left = visual_left;
            } else if delta < -0.05 {
                *move_dir = -1;
                *turn_anchor_left = visual_left;
            }
        }
    }
}

pub(crate) fn step_tab_drag_reorder(
    drag: &mut TabDragState,
    tab_ids: &[TabId],
    bounds: &[(TabId, f32, f32)],
    viewport_left: f32,
    viewport_right: f32,
) -> Option<usize> {
    let &(_, _, dragged_w) = bounds.iter().find(|(id, _, _)| *id == drag.tab_id)?;
    let visual_left = compute_tab_drag_visual_left(*drag, dragged_w, viewport_left, viewport_right);
    step_tab_drag_direction(&mut drag.move_dir, &mut drag.turn_anchor_left, visual_left);
    compute_tab_reorder_target(
        tab_ids,
        drag.tab_id,
        visual_left,
        visual_left + dragged_w,
        drag.move_dir,
        bounds,
    )
}

pub(crate) fn compute_tab_reorder_target(
    tab_ids: &[TabId],
    dragged_id: TabId,
    visual_left: f32,
    visual_right: f32,
    move_dir: i8,
    bounds: &[(TabId, f32, f32)],
) -> Option<usize> {
    if move_dir == 0 {
        return None;
    }
    let current_idx = tab_ids.iter().position(|&id| id == dragged_id)?;
    let mut ordered_others: Vec<(usize, f32, f32)> = tab_ids
        .iter()
        .enumerate()
        .filter(|(_, id)| **id != dragged_id)
        .filter_map(|(idx, &id)| {
            bounds
                .iter()
                .find(|(b_id, _, _)| *b_id == id)
                .map(|(_, left, width)| (idx, *left, *width))
        })
        .collect();
    if ordered_others.len() + 1 != tab_ids.len() {
        return None;
    }
    ordered_others.sort_by(|a, b| a.1.total_cmp(&b.1));

    let target_idx = if move_dir > 0 {
        let right_steps = ordered_others
            .iter()
            .filter(|(idx, left, width)| {
                *idx > current_idx && visual_right > *left + *width * TAB_DRAG_SWAP_OVERLAP_FRAC
            })
            .count();
        current_idx + right_steps
    } else {
        let left_steps = ordered_others
            .iter()
            .filter(|(idx, left, width)| {
                *idx < current_idx
                    && visual_left < (*left + *width) - *width * TAB_DRAG_SWAP_OVERLAP_FRAC
            })
            .count();
        current_idx - left_steps
    };

    (target_idx != current_idx).then_some(target_idx)
}

pub(crate) fn predict_tab_slot_lefts(
    order: &[TabId],
    bounds: &[(TabId, f32, f32)],
    gap_px: f32,
) -> Vec<(TabId, f32, f32)> {
    let start_x = bounds
        .iter()
        .map(|(_, left, _)| *left)
        .fold(f32::INFINITY, f32::min);
    if !start_x.is_finite() {
        return Vec::new();
    }
    let mut cursor = start_x;
    let mut out = Vec::with_capacity(order.len());
    for (idx, &id) in order.iter().enumerate() {
        let Some(&(_, _, width)) = bounds.iter().find(|(b_id, _, _)| *b_id == id) else {
            return Vec::new();
        };
        if idx > 0 {
            cursor += gap_px.max(0.0);
        }
        out.push((id, cursor, width));
        cursor += width;
    }
    out
}

/// Computes `(per_tab_slide_deltas, strip_viewport_width_delta)` between `old_slots` and
/// `new_slots` for non-drag tab strip reorders and cross-window tab transfers.
///
/// Any tab matching `skip_tab` is excluded from `per_tab_slide_deltas` because it is cross-fading
/// in at its destination slot instead of sliding horizontally.
pub(crate) fn compute_tab_strip_sync_deltas(
    old_slots: &[(TabId, f32, f32)],
    old_strip_vp_w: f32,
    new_slots: &[(TabId, f32, f32)],
    new_strip_vp_w: f32,
    skip_tab: Option<TabId>,
) -> (Vec<(TabId, f32)>, f32) {
    let mut deltas = Vec::new();
    for &(id, new_x, _) in new_slots {
        if Some(id) == skip_tab {
            continue;
        }
        if let Some(&(_, old_x, _)) = old_slots.iter().find(|&&(old_id, _, _)| old_id == id) {
            let dx = old_x - new_x;
            if dx.abs() > 0.1 {
                deltas.push((id, dx));
            }
        }
    }
    let vp_delta = if old_slots.is_empty() || new_slots.is_empty() {
        0.0
    } else {
        let d = old_strip_vp_w - new_strip_vp_w;
        if d.abs() > 0.1 { d } else { 0.0 }
    };
    (deltas, vp_delta)
}

pub(crate) fn compute_tab_drag_autoscroll_delta(
    pointer_x: f32,
    viewport_left: f32,
    viewport_right: f32,
) -> f32 {
    if viewport_right <= viewport_left + 1.0 {
        return 0.0;
    }
    let left_edge = viewport_left + TAB_DRAG_AUTOSCROLL_EDGE_PX;
    let right_edge = viewport_right - TAB_DRAG_AUTOSCROLL_EDGE_PX;
    if pointer_x < left_edge {
        let t = ((left_edge - pointer_x) / TAB_DRAG_AUTOSCROLL_EDGE_PX).clamp(0.0, 1.0);
        -TAB_DRAG_AUTOSCROLL_MAX_SPEED_PX * t
    } else if pointer_x > right_edge {
        let t = ((pointer_x - right_edge) / TAB_DRAG_AUTOSCROLL_EDGE_PX).clamp(0.0, 1.0);
        TAB_DRAG_AUTOSCROLL_MAX_SPEED_PX * t
    } else {
        0.0
    }
}

pub(crate) fn gpui_round_half_toward_zero(value: f32) -> f32 {
    (value.abs() - 0.5).ceil().copysign(value)
}

pub(crate) fn sanitize_scale_factor(scale_factor: f32) -> f32 {
    if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    }
}

pub(crate) fn gpui_round_to_device_px(logical: f32, scale_factor: f32) -> f32 {
    gpui_round_half_toward_zero(logical * sanitize_scale_factor(scale_factor))
}

pub(crate) fn snap_to_device_px(logical: f32, scale_factor: f32) -> f32 {
    let sf = sanitize_scale_factor(scale_factor);
    gpui_round_half_toward_zero(logical * sf) / sf
}

pub(crate) fn snap_stroke_to_device_px(logical: f32, scale_factor: f32) -> f32 {
    if logical <= 0.0 {
        0.0
    } else {
        let sf = sanitize_scale_factor(scale_factor);
        gpui_round_half_toward_zero(logical * sf).max(1.0) / sf
    }
}

pub(crate) fn estimate_snapped_control_outer_width(
    decl: &vetra_core::style::StyleDeclaration,
    inner_width_px: f32,
    scale_factor: f32,
) -> f32 {
    let box_w = match decl.width {
        Some(vetra_core::style::Length::Px(w)) if w > 0.0 => snap_to_device_px(w, scale_factor),
        _ => {
            let pad_x = decl.padding.map_or(0.0, |p| {
                snap_to_device_px(p.left.max(0.0), scale_factor)
                    + snap_to_device_px(p.right.max(0.0), scale_factor)
            });
            let border_l = decl.border_left.or(decl.border).map_or(0.0, |b| {
                snap_stroke_to_device_px(b.width.max(0.0), scale_factor)
            });
            let border_r = decl.border_right.or(decl.border).map_or(0.0, |b| {
                snap_stroke_to_device_px(b.width.max(0.0), scale_factor)
            });
            snap_to_device_px(inner_width_px, scale_factor) + pad_x + border_l + border_r
        }
    };
    let margin_x = decl.margin.map_or(0.0, |m| {
        snap_to_device_px(m.left, scale_factor) + snap_to_device_px(m.right, scale_factor)
    });
    box_w + margin_x
}

pub(crate) fn resolve_tab_bar_fade_color(
    bar_style: &vetra_core::style::StyleDeclaration,
    chrome_style: &vetra_core::style::StyleDeclaration,
    stylesheet: &StyleSheet,
) -> Hsla {
    let pick_bg = |bg: &vetra_core::style::Background| -> Option<Hsla> {
        match bg {
            vetra_core::style::Background::Solid(c) => Some(crate::style_bridge::to_hsla(*c)),
            vetra_core::style::Background::LinearGradient(g) => {
                let first = g
                    .stops
                    .first()
                    .map(|s| crate::style_bridge::to_hsla(s.color))?;
                let last = g
                    .stops
                    .last()
                    .map_or(first, |s| crate::style_bridge::to_hsla(s.color));
                Some(lerp_hsla(first, last, 0.3))
            }
        }
    };
    bar_style
        .background
        .as_ref()
        .and_then(pick_bg)
        .or_else(|| chrome_style.background.as_ref().and_then(pick_bg))
        .unwrap_or_else(|| UiPalette::from_stylesheet(stylesheet).window_bg)
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "independent tab-bar overflow and scroll-button layout flags"
)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TabBarLayout {
    pub(crate) base_tab_width_px: f32,
    pub(crate) extra_device_px_tabs: usize,
    pub(crate) extra_device_px_mask: u128,
    pub(crate) max_tab_width_dp: f32,
    pub(crate) scale_factor: f32,
    pub(crate) snapped_gap_px: f32,
    pub(crate) is_overflowing: bool,
    pub(crate) is_scrollable: bool,
    pub(crate) wants_scroll_buttons: bool,
    pub(crate) show_scroll_buttons: bool,
    pub(crate) arrow_button_clip_width_px: f32,
    pub(crate) arrow_button_neg_margin_px: f32,
    pub(crate) arrow_slot_width_px: f32,
    pub(crate) strip_viewport_width_px: f32,
    pub(crate) settled_strip_viewport_width_px: f32,
    pub(crate) strip_content_width_px: f32,
    pub(crate) max_scroll_px: f32,
    pub(crate) settled_max_scroll_px: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum TabWidthSpec {
    Flex { floor_px: f32 },
    Fixed(f32),
}

pub(crate) fn vertical_pinned_grid_columns(avail_width_px: f32, gap_px: f32) -> usize {
    let gap = gap_px.max(0.0);
    let denom = (VERTICAL_PINNED_TILE_MIN_WIDTH_PX + gap).max(1.0);
    vetra_core::num::f32_to_usize(((avail_width_px.max(0.0) + gap) / denom).floor()).max(1)
}

/// Computes the target index within the vertical pinned section when dragging a pinned tab
/// across a mixed 2D grid (icon-only tile rows + full-width titled pinned rows).
pub(crate) fn step_vertical_pinned_2d_drag_reorder(
    dragged_id: TabId,
    pointer_x: f32,
    pointer_y: f32,
    tab_ids: &[TabId],
    rects: &[(TabId, f32, f32, f32, f32)],
) -> Option<usize> {
    let cur_idx = tab_ids.iter().position(|&id| id == dragged_id)?;
    let mut best_target: Option<usize> = None;
    for (idx, &id) in tab_ids.iter().enumerate() {
        let Some(&(_, rx, ry, rw, rh)) = rects.iter().find(|(r_id, _, _, _, _)| *r_id == id) else {
            continue;
        };
        if pointer_x >= rx && pointer_x <= rx + rw && pointer_y >= ry && pointer_y <= ry + rh {
            best_target = Some(idx);
            break;
        }
    }
    let target_idx = best_target?;
    (target_idx != cur_idx).then_some(target_idx)
}

#[derive(Clone, Copy)]
struct VerticalPinnedVisualRow {
    start: usize,
    end: usize,
    y: f32,
    h: f32,
    is_icon_row: bool,
}

impl VerticalPinnedVisualRow {
    const fn count(self) -> usize {
        self.end.saturating_sub(self.start)
    }
}

#[derive(Clone, Copy)]
struct TitledPinnedDragGeometry {
    pointer_x: f32,
    visual_top: f32,
    origin_x: f32,
    avail_w: f32,
    cols: usize,
}

fn collect_vertical_pinned_visual_rows(
    tabs: &[vetra_core::Tab],
    rects: &[(TabId, f32, f32, f32, f32)],
    cols: usize,
) -> Vec<VerticalPinnedVisualRow> {
    let mut rows = Vec::new();
    let mut idx = 0;
    while idx < tabs.len() {
        let start = idx;
        let is_icon_row = tabs[idx].is_pinned_icon_only();
        if is_icon_row {
            let mut count = 0;
            while idx < tabs.len() && tabs[idx].is_pinned_icon_only() && count < cols {
                idx += 1;
                count += 1;
            }
        } else {
            idx += 1;
        }
        let mut min_y = f32::INFINITY;
        let mut max_bottom = f32::NEG_INFINITY;
        for tab in &tabs[start..idx] {
            if let Some(&(_, _, ry, _, rh)) = rects.iter().find(|(id, _, _, _, _)| *id == tab.id) {
                min_y = min_y.min(ry);
                max_bottom = max_bottom.max(ry + rh);
            }
        }
        if min_y.is_finite() && max_bottom > min_y {
            rows.push(VerticalPinnedVisualRow {
                start,
                end: idx,
                y: min_y,
                h: max_bottom - min_y,
                is_icon_row,
            });
        }
    }
    rows
}

fn vertical_pinned_split_count_for_x(
    pointer_x: f32,
    origin_x: f32,
    avail_w: f32,
    zones: usize,
    current_count: Option<usize>,
) -> usize {
    if zones <= 1 || avail_w <= 1.0 {
        return 1;
    }
    let rel_x = (pointer_x - origin_x).clamp(0.0, avail_w);
    let zone_w = avail_w / vetra_core::num::usize_to_f32(zones);
    if let Some(cur) = current_count
        && cur >= 1
        && cur <= zones
    {
        let hyst = (zone_w * 0.12).clamp(4.0, 10.0);
        let left_bound = vetra_core::num::usize_to_f32(cur - 1) * zone_w - hyst;
        let right_bound = vetra_core::num::usize_to_f32(cur) * zone_w + hyst;
        if rel_x >= left_bound && rel_x <= right_bound {
            return cur;
        }
    }
    let raw = vetra_core::num::f32_to_usize((rel_x / zone_w).floor()) + 1;
    raw.clamp(1, zones)
}

fn resolve_titled_drag_down_target(
    geom: TitledPinnedDragGeometry,
    rows: &[VerticalPinnedVisualRow],
    cur_row_idx: usize,
    target_row_idx: usize,
    next_row: VerticalPinnedVisualRow,
) -> usize {
    if !next_row.is_icon_row || next_row.count() < 2 {
        return next_row.end.saturating_sub(1);
    }
    let is_last_row = target_row_idx + 1 == rows.len();
    if is_last_row && geom.visual_top > next_row.y + next_row.h * (1.0 - TAB_DRAG_SWAP_OVERLAP_FRAC)
    {
        return next_row.end.saturating_sub(1);
    }
    if target_row_idx == cur_row_idx + 1
        && cur_row_idx > 0
        && rows[cur_row_idx - 1].is_icon_row
        && rows[cur_row_idx - 1].count() < geom.cols
    {
        let needed_to_fill = geom.cols - rows[cur_row_idx - 1].count();
        if next_row.count() <= needed_to_fill + 1 {
            return next_row.end.saturating_sub(1);
        }
        let rem_count = next_row.count() - needed_to_fill;
        let split_k = vertical_pinned_split_count_for_x(
            geom.pointer_x,
            geom.origin_x,
            geom.avail_w,
            rem_count - 1,
            None,
        );
        return next_row.start + needed_to_fill + split_k - 1;
    }
    let split_k = vertical_pinned_split_count_for_x(
        geom.pointer_x,
        geom.origin_x,
        geom.avail_w,
        next_row.count() - 1,
        None,
    );
    next_row.start + split_k - 1
}

/// Computes the target index within the vertical pinned section when dragging a full-width
/// titled pinned tab. Supports both moving past whole rows and splitting multi-icon rows so
/// a titled pinned tab can be placed smoothly between any two icon-only pinned tabs using
/// one unified `N - 1` horizontal split-zone rule.
pub(crate) fn step_vertical_pinned_titled_drag_reorder(
    drag: &TabDragState,
    tabs: &[vetra_core::Tab],
    rects: &[(TabId, f32, f32, f32, f32)],
    pinned_cols: usize,
    origin_x: f32,
    avail_w: f32,
) -> Option<usize> {
    let cols = pinned_cols.max(1);
    let rows = collect_vertical_pinned_visual_rows(tabs, rects, cols);
    let cur_idx = tabs.iter().position(|t| t.id == drag.tab_id)?;
    let cur_row_idx = rows
        .iter()
        .position(|r| cur_idx >= r.start && cur_idx < r.end)?;
    let cur_h = rows[cur_row_idx].h;
    let visual_top = drag.current_x - drag.grab_offset_x;
    let visual_bottom = visual_top + cur_h;
    let geom = TitledPinnedDragGeometry {
        pointer_x: drag.pointer_x,
        visual_top,
        origin_x,
        avail_w,
        cols,
    };

    let prev_is_icon = cur_row_idx > 0 && rows[cur_row_idx - 1].is_icon_row;
    let next_is_icon = cur_row_idx + 1 < rows.len() && rows[cur_row_idx + 1].is_icon_row;

    if let Some((target_row_idx, &next_row)) = rows.iter().enumerate().rfind(|&(r_idx, r)| {
        r_idx > cur_row_idx && visual_bottom > r.y + r.h * TAB_DRAG_SWAP_OVERLAP_FRAC
    }) {
        let target_idx =
            resolve_titled_drag_down_target(geom, &rows, cur_row_idx, target_row_idx, next_row);
        return (target_idx != cur_idx).then_some(target_idx);
    }

    if let Some((target_row_idx, &prev_row)) = rows.iter().enumerate().find(|&(r_idx, r)| {
        r_idx < cur_row_idx && visual_top < (r.y + r.h) - r.h * TAB_DRAG_SWAP_OVERLAP_FRAC
    }) {
        let splitting_adjacent_prev = target_row_idx + 1 == cur_row_idx
            && prev_is_icon
            && next_is_icon
            && prev_row.count() < cols;
        let past_upper_band = visual_top < prev_row.y + prev_row.h * TAB_DRAG_SWAP_OVERLAP_FRAC;
        if splitting_adjacent_prev {
            if past_upper_band {
                return (prev_row.start != cur_idx).then_some(prev_row.start);
            }
        } else if prev_row.is_icon_row && prev_row.count() >= 2 && !past_upper_band {
            let split_k = vertical_pinned_split_count_for_x(
                drag.pointer_x,
                origin_x,
                avail_w,
                prev_row.count() - 1,
                None,
            );
            let target_idx = prev_row.start + split_k;
            return (target_idx != cur_idx).then_some(target_idx);
        } else {
            return (prev_row.start != cur_idx).then_some(prev_row.start);
        }
    }

    if prev_is_icon && next_is_icon {
        let prev_row = rows[cur_row_idx - 1];
        let below_icon_count = tabs[cur_idx + 1..]
            .iter()
            .take_while(|t| t.is_pinned_icon_only())
            .count();
        let total_available = prev_row.count() + below_icon_count;
        let max_above = total_available.saturating_sub(1).min(cols);
        if max_above >= 2 {
            let desired_above = vertical_pinned_split_count_for_x(
                drag.pointer_x,
                origin_x,
                avail_w,
                max_above,
                Some(prev_row.count()),
            );
            let target_idx = prev_row.start + desired_above;
            return (target_idx != cur_idx).then_some(target_idx);
        }
    }

    None
}

impl TabBarLayout {
    #[cfg(test)]
    pub(crate) fn tab_width_plus_one_dp(&self) -> f32 {
        let sf = sanitize_scale_factor(self.scale_factor);
        (gpui_round_to_device_px(self.base_tab_width_px, sf) + 1.0) / sf
    }

    #[cfg(test)]
    pub(crate) fn tab_width_for_index(&self, idx: usize) -> f32 {
        if idx < self.extra_device_px_tabs {
            self.tab_width_plus_one_dp()
        } else {
            self.base_tab_width_px
        }
    }

    pub(crate) fn resolve_tab_width_with_spec_px(&self, idx: usize, spec: TabWidthSpec) -> f32 {
        match spec {
            TabWidthSpec::Fixed(w) => {
                let sf = sanitize_scale_factor(self.scale_factor);
                gpui_round_to_device_px(w.max(24.0), sf) / sf
            }
            TabWidthSpec::Flex { floor_px } => self.resolve_tab_width_with_floor_px(idx, floor_px),
        }
    }

    pub(crate) fn resolve_tab_width_with_floor_px(&self, idx: usize, floor_px: f32) -> f32 {
        let sf = sanitize_scale_factor(self.scale_factor);
        let base_dp = gpui_round_to_device_px(self.base_tab_width_px, sf);
        let floor_dp = (floor_px.max(24.0) * sf - 1e-4)
            .ceil()
            .max(1.0)
            .min(self.max_tab_width_dp.max(base_dp));
        if floor_dp > base_dp + 0.5 {
            floor_dp / sf
        } else {
            let has_extra = if idx < 128 {
                (self.extra_device_px_mask & (1u128 << idx)) != 0
            } else {
                idx < self.extra_device_px_tabs
            };
            if has_extra {
                (base_dp + 1.0) / sf
            } else {
                base_dp / sf
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TabBarLayoutInput<'a> {
    pub(crate) bar_inner_width_px: f32,
    pub(crate) scale_factor: f32,
    pub(crate) live_tab_factors: &'a [f32],
    pub(crate) closing_ghosts_width_px: f32,
    pub(crate) min_tab_width_px: f32,
    pub(crate) max_tab_width_px: f32,
    pub(crate) gap_px: f32,
    pub(crate) new_tab_btn_width_px: f32,
    pub(crate) scroll_btn_width_px: f32,
    pub(crate) arrows_phase: Option<f32>,
}

#[cfg(test)]
pub(crate) fn compute_tab_bar_layout(input: TabBarLayoutInput<'_>) -> TabBarLayout {
    compute_tab_bar_layout_with_floors(input, &[])
}

struct TabBarLayoutSolver<'a> {
    factors: &'a [f32],
    sf: f32,
    gap_dp: f32,
    snapped_gap_px: f32,
    min_w_dp: f32,
    min_w: f32,
    max_w_dp: f32,
    fixed_dps: Vec<Option<f32>>,
    floor_dps: Vec<f32>,
    settled_live_gaps_dp: f32,
    live_gaps_dp: f32,
    closing_dp: f32,
    pinned_sep_dp: f32,
    min_live_content_dp: f32,
    min_settled_content_dp: f32,
    is_overflowing: bool,
    wants_scroll_buttons: bool,
    show_scroll_buttons: bool,
    arrow_slot_dp: f32,
    arrow_clip_dp: f32,
    arrow_neg_margin_dp: f32,
    avail_for_strip_dp: f32,
    settled_avail_for_strip_dp: f32,
}

#[derive(Clone, Copy)]
struct TabBarLayoutMetrics {
    base_tab_width_px: f32,
    extra_device_px_tabs: usize,
    extra_device_px_mask: u128,
    is_scrollable: bool,
    viewport_dp: f32,
    content_dp: f32,
    max_scroll_dp: f32,
    settled_max_scroll_dp: f32,
}

fn compute_arrow_slot_metrics(
    is_overflowing: bool,
    avail_without_arrows_dp: f32,
    scroll_btn_dp: f32,
    gap_dp: f32,
    min_w_dp: f32,
    arrows_phase: Option<f32>,
) -> (bool, bool, f32, f32, f32, f32, f32) {
    let full_arrow_slot_dp = scroll_btn_dp + gap_dp;
    let wants_scroll_buttons =
        is_overflowing && avail_without_arrows_dp >= 2.0 * full_arrow_slot_dp + min_w_dp;
    let phase = arrows_phase
        .unwrap_or(if wants_scroll_buttons { 1.0 } else { 0.0 })
        .clamp(0.0, 1.0);
    let show_scroll_buttons = wants_scroll_buttons || phase > crate::motion::SPRING_SETTLE_EPSILON;
    let (arrow_slot_dp, arrow_clip_dp, arrow_neg_margin_dp) = if show_scroll_buttons {
        let slot_dp =
            gpui_round_half_toward_zero(full_arrow_slot_dp * phase).clamp(0.0, full_arrow_slot_dp);
        let clip_dp = slot_dp.min(scroll_btn_dp);
        let neg_margin_dp = slot_dp - gap_dp - clip_dp;
        (slot_dp, clip_dp, neg_margin_dp)
    } else {
        (0.0, 0.0, 0.0)
    };
    let avail_for_strip_dp = (avail_without_arrows_dp - 2.0 * arrow_slot_dp).max(0.0);
    let settled_arrow_slot_dp = if wants_scroll_buttons {
        full_arrow_slot_dp
    } else {
        0.0
    };
    let settled_avail_for_strip_dp =
        (avail_without_arrows_dp - 2.0 * settled_arrow_slot_dp).max(0.0);
    (
        wants_scroll_buttons,
        show_scroll_buttons,
        arrow_slot_dp,
        arrow_clip_dp,
        arrow_neg_margin_dp,
        avail_for_strip_dp,
        settled_avail_for_strip_dp,
    )
}

fn compute_tab_spec_dps(
    count: usize,
    specs: &[TabWidthSpec],
    min_tab_width_px: f32,
    sf: f32,
    min_w_dp: f32,
    max_w_dp: f32,
) -> (Vec<Option<f32>>, Vec<f32>) {
    let mut fixed_dps = Vec::with_capacity(count);
    let mut floor_dps = Vec::with_capacity(count);
    for i in 0..count {
        match specs.get(i).copied().unwrap_or(TabWidthSpec::Flex {
            floor_px: min_tab_width_px,
        }) {
            TabWidthSpec::Fixed(w) => {
                let fixed_dp = gpui_round_to_device_px(w.max(24.0), sf).max(1.0);
                fixed_dps.push(Some(fixed_dp));
                floor_dps.push(fixed_dp);
            }
            TabWidthSpec::Flex { floor_px } => {
                let raw = floor_px.max(min_tab_width_px).max(24.0);
                let fl = (raw * sf - 1e-4).ceil().max(min_w_dp).min(max_w_dp);
                fixed_dps.push(None);
                floor_dps.push(fl);
            }
        }
    }
    (fixed_dps, floor_dps)
}

impl<'a> TabBarLayoutSolver<'a> {
    fn new(
        input: TabBarLayoutInput<'a>,
        specs: &[TabWidthSpec],
        pinned_separator_width_px: f32,
        settled_pinned_separator_width_px: f32,
    ) -> Self {
        let sf = sanitize_scale_factor(input.scale_factor);
        let gap_dp = gpui_round_to_device_px(input.gap_px.max(0.0), sf).max(0.0);
        let snapped_gap_px = gap_dp / sf;
        let min_w_dp = (input.min_tab_width_px.max(24.0) * sf - 1e-4)
            .ceil()
            .max(1.0);
        let min_w = min_w_dp / sf;
        let max_w_dp = gpui_round_to_device_px(input.max_tab_width_px, sf).max(min_w_dp);
        let bar_dp = (input.bar_inner_width_px.max(0.0) * sf + 1e-4)
            .floor()
            .max(0.0);
        let new_tab_dp = gpui_round_to_device_px(input.new_tab_btn_width_px.max(0.0), sf).max(0.0);
        let scroll_btn_dp =
            gpui_round_to_device_px(input.scroll_btn_width_px.max(0.0), sf).max(0.0);
        let avail_without_arrows_dp = (bar_dp - new_tab_dp - gap_dp).max(0.0);
        let n = input.live_tab_factors.len();
        let (fixed_dps, floor_dps) =
            compute_tab_spec_dps(n, specs, input.min_tab_width_px, sf, min_w_dp, max_w_dp);

        let opening_gap_discount_dp: f32 = if n > 1 {
            input
                .live_tab_factors
                .iter()
                .map(|f| (1.0 - f.clamp(0.0, 1.0)) * gap_dp)
                .sum()
        } else {
            0.0
        };
        let settled_live_gaps_dp = vetra_core::num::usize_to_f32(n.saturating_sub(1)) * gap_dp;
        let live_gaps_dp = (settled_live_gaps_dp - opening_gap_discount_dp).max(0.0);
        let closing_dp =
            gpui_round_to_device_px(input.closing_ghosts_width_px.max(0.0), sf).max(0.0);
        let pinned_sep_dp =
            gpui_round_to_device_px(pinned_separator_width_px.max(0.0), sf).max(0.0);
        let settled_pinned_sep_dp =
            gpui_round_to_device_px(settled_pinned_separator_width_px.max(0.0), sf).max(0.0);

        let min_live_tabs_dp: f32 = floor_dps
            .iter()
            .zip(input.live_tab_factors.iter())
            .map(|(&fl, &raw_f)| {
                let f = raw_f.clamp(0.0, 1.0);
                if f >= 0.999 {
                    fl
                } else {
                    gpui_round_half_toward_zero(fl * f)
                }
            })
            .sum();
        let min_settled_tabs_dp: f32 = floor_dps.iter().sum();
        let min_live_content_dp = min_live_tabs_dp + live_gaps_dp + closing_dp + pinned_sep_dp;
        let min_settled_content_dp =
            min_settled_tabs_dp + settled_live_gaps_dp + settled_pinned_sep_dp;
        let is_overflowing = min_live_content_dp > avail_without_arrows_dp + 0.5
            || min_settled_content_dp > avail_without_arrows_dp + 0.5;

        let (
            wants_scroll_buttons,
            show_scroll_buttons,
            arrow_slot_dp,
            arrow_clip_dp,
            arrow_neg_margin_dp,
            avail_for_strip_dp,
            settled_avail_for_strip_dp,
        ) = compute_arrow_slot_metrics(
            is_overflowing,
            avail_without_arrows_dp,
            scroll_btn_dp,
            gap_dp,
            min_w_dp,
            input.arrows_phase,
        );

        Self {
            factors: input.live_tab_factors,
            sf,
            gap_dp,
            snapped_gap_px,
            min_w_dp,
            min_w,
            max_w_dp,
            fixed_dps,
            floor_dps,
            settled_live_gaps_dp,
            live_gaps_dp,
            closing_dp,
            pinned_sep_dp,
            min_live_content_dp,
            min_settled_content_dp,
            is_overflowing,
            wants_scroll_buttons,
            show_scroll_buttons,
            arrow_slot_dp,
            arrow_clip_dp,
            arrow_neg_margin_dp,
            avail_for_strip_dp,
            settled_avail_for_strip_dp,
        }
    }

    fn build_layout(&self, m: TabBarLayoutMetrics) -> TabBarLayout {
        TabBarLayout {
            base_tab_width_px: m.base_tab_width_px,
            extra_device_px_tabs: m.extra_device_px_tabs,
            extra_device_px_mask: m.extra_device_px_mask,
            max_tab_width_dp: self.max_w_dp,
            scale_factor: self.sf,
            snapped_gap_px: self.snapped_gap_px,
            is_overflowing: self.is_overflowing && m.is_scrollable,
            is_scrollable: m.is_scrollable,
            wants_scroll_buttons: self.wants_scroll_buttons,
            show_scroll_buttons: self.show_scroll_buttons,
            arrow_button_clip_width_px: self.arrow_clip_dp / self.sf,
            arrow_button_neg_margin_px: self.arrow_neg_margin_dp / self.sf,
            arrow_slot_width_px: self.arrow_slot_dp / self.sf,
            strip_viewport_width_px: m.viewport_dp / self.sf,
            settled_strip_viewport_width_px: self.settled_avail_for_strip_dp / self.sf,
            strip_content_width_px: m.content_dp / self.sf,
            max_scroll_px: m.max_scroll_dp / self.sf,
            settled_max_scroll_px: m.settled_max_scroll_dp / self.sf,
        }
    }

    fn solve(self) -> TabBarLayout {
        if !self.is_overflowing && self.min_live_content_dp <= self.avail_for_strip_dp + 0.5 {
            if self.factors.iter().all(|&f| f >= 0.999) {
                self.solve_settled_fitting()
            } else {
                self.solve_animated_fitting()
            }
        } else {
            self.solve_overflow()
        }
    }

    fn solve_settled_fitting(&self) -> TabBarLayout {
        let n = self.factors.len();
        let avail_tabs_i32 = vetra_core::num::f32_to_i32(
            (self.avail_for_strip_dp
                - self.settled_live_gaps_dp
                - self.closing_dp
                - self.pinned_sep_dp)
                .max(0.0),
        );
        let n_i32 = vetra_core::num::usize_to_i32(n);
        let min_i32 = vetra_core::num::f32_to_i32(self.min_w_dp);
        let max_i32 = vetra_core::num::f32_to_i32(self.max_w_dp);
        let floor_i32: Vec<i32> = self
            .floor_dps
            .iter()
            .map(|&fl| vetra_core::num::f32_to_i32(fl))
            .collect();

        let mut clamped = vec![false; n];
        let mut rem_avail = avail_tabs_i32;
        let mut rem_count = n_i32;
        let mut clamped_sum = 0i32;
        for (i, fixed_opt) in self.fixed_dps.iter().enumerate() {
            if let Some(fixed_dp) = fixed_opt {
                let fixed_i32 = vetra_core::num::f32_to_i32(*fixed_dp);
                clamped[i] = true;
                rem_avail -= fixed_i32;
                clamped_sum += fixed_i32;
                rem_count -= 1;
            }
        }

        let (base_i32, extra_tabs, extra_mask, total_tabs_i32) = if rem_count <= 0 {
            (min_i32, 0usize, 0u128, clamped_sum)
        } else if rem_count * max_i32 <= rem_avail {
            (max_i32, 0usize, 0u128, clamped_sum + rem_count * max_i32)
        } else {
            while rem_count > 0 {
                let avg = (rem_avail / rem_count).clamp(min_i32, max_i32);
                let mut changed = false;
                for i in 0..n {
                    if !clamped[i] && floor_i32[i] > avg {
                        clamped[i] = true;
                        rem_avail -= floor_i32[i];
                        clamped_sum += floor_i32[i];
                        rem_count -= 1;
                        changed = true;
                    }
                }
                if !changed {
                    break;
                }
            }
            let (base, extra) = if rem_count > 0 {
                let b = (rem_avail / rem_count).clamp(min_i32, max_i32);
                let r = if b < max_i32 {
                    vetra_core::num::i32_to_usize(
                        (rem_avail - rem_count * b).clamp(0, rem_count - 1),
                    )
                } else {
                    0
                };
                (b, r)
            } else {
                (min_i32, 0)
            };
            let mut mask = 0u128;
            let mut left_extra = extra;
            for (i, &is_clamped) in clamped.iter().enumerate() {
                if !is_clamped && left_extra > 0 {
                    left_extra -= 1;
                    if i < 128 {
                        mask |= 1u128 << i;
                    }
                }
            }
            let total =
                clamped_sum + rem_count.max(0) * base + vetra_core::num::usize_to_i32(extra);
            (base, extra, mask, total)
        };
        let content_dp = vetra_core::num::i32_to_f32(total_tabs_i32)
            + self.settled_live_gaps_dp
            + self.closing_dp
            + self.pinned_sep_dp;
        let viewport_dp = content_dp.min(self.avail_for_strip_dp);
        self.build_layout(TabBarLayoutMetrics {
            base_tab_width_px: vetra_core::num::i32_to_f32(base_i32) / self.sf,
            extra_device_px_tabs: extra_tabs,
            extra_device_px_mask: extra_mask,
            is_scrollable: false,
            viewport_dp,
            content_dp,
            max_scroll_dp: 0.0,
            settled_max_scroll_dp: 0.0,
        })
    }

    fn eval_animated_tabs_dp(&self, candidate_base_dp: f32) -> f32 {
        let n = self.factors.len();
        let mut total = 0.0_f32;
        for (i, &raw_f) in self.factors.iter().enumerate() {
            let f = raw_f.clamp(0.0, 1.0);
            let target_dp =
                self.fixed_dps[i].unwrap_or_else(|| candidate_base_dp.max(self.floor_dps[i]));
            if f >= 0.999 {
                total += target_dp;
            } else {
                let w_dp = gpui_round_half_toward_zero(target_dp * f);
                let mr_dp = if n > 1 {
                    gpui_round_half_toward_zero(-self.gap_dp * (1.0 - f))
                } else {
                    0.0
                };
                total += w_dp + mr_dp;
            }
        }
        total
    }

    fn solve_animated_fitting(&self) -> TabBarLayout {
        let mut fixed_eff_dp = 0.0_f32;
        let mut flex_eff = 0.0_f32;
        for (i, &raw_f) in self.factors.iter().enumerate() {
            let f = raw_f.clamp(0.0, 1.0);
            if let Some(fixed_dp) = self.fixed_dps[i] {
                fixed_eff_dp += fixed_dp * f;
            } else {
                flex_eff += f;
            }
        }
        let avail_tabs_dp = (self.avail_for_strip_dp
            - self.live_gaps_dp
            - self.closing_dp
            - self.pinned_sep_dp
            - fixed_eff_dp)
            .max(0.0);
        let mut base_dp = if flex_eff > 1e-3 {
            (avail_tabs_dp / flex_eff)
                .floor()
                .clamp(self.min_w_dp, self.max_w_dp)
        } else {
            self.max_w_dp
        };
        let mut animated_tabs_dp = self.eval_animated_tabs_dp(base_dp);
        let mut raw_content_dp =
            animated_tabs_dp + self.settled_live_gaps_dp + self.closing_dp + self.pinned_sep_dp;
        if raw_content_dp > self.avail_for_strip_dp + 1e-3 {
            while base_dp - 1.0 >= self.min_w_dp {
                base_dp -= 1.0;
                animated_tabs_dp = self.eval_animated_tabs_dp(base_dp);
                raw_content_dp = animated_tabs_dp
                    + self.settled_live_gaps_dp
                    + self.closing_dp
                    + self.pinned_sep_dp;
                if raw_content_dp <= self.avail_for_strip_dp + 1e-3 {
                    break;
                }
            }
        } else {
            while base_dp + 1.0 <= self.max_w_dp {
                let next_tabs_dp = self.eval_animated_tabs_dp(base_dp + 1.0);
                let next_content_dp =
                    next_tabs_dp + self.settled_live_gaps_dp + self.closing_dp + self.pinned_sep_dp;
                if next_content_dp <= self.avail_for_strip_dp + 1e-3 {
                    base_dp += 1.0;
                    animated_tabs_dp = next_tabs_dp;
                    raw_content_dp = next_content_dp;
                } else {
                    break;
                }
            }
        }
        let eligible_indices: Vec<usize> = self
            .factors
            .iter()
            .enumerate()
            .filter_map(|(i, &f)| {
                (f >= 0.999 && self.fixed_dps[i].is_none() && self.floor_dps[i] <= base_dp + 0.5)
                    .then_some(i)
            })
            .collect();
        let extra_tabs = if base_dp < self.max_w_dp && !eligible_indices.is_empty() {
            vetra_core::num::f32_to_usize(
                (self.avail_for_strip_dp - raw_content_dp).floor().max(0.0),
            )
            .min(eligible_indices.len())
        } else {
            0
        };
        let mut extra_mask = 0u128;
        for &idx in eligible_indices.iter().take(extra_tabs) {
            if idx < 128 {
                extra_mask |= 1u128 << idx;
            }
        }
        let content_dp = (animated_tabs_dp
            + vetra_core::num::usize_to_f32(extra_tabs)
            + self.settled_live_gaps_dp
            + self.closing_dp
            + self.pinned_sep_dp)
            .clamp(0.0, self.avail_for_strip_dp);
        self.build_layout(TabBarLayoutMetrics {
            base_tab_width_px: base_dp / self.sf,
            extra_device_px_tabs: extra_tabs,
            extra_device_px_mask: extra_mask,
            is_scrollable: false,
            viewport_dp: content_dp,
            content_dp,
            max_scroll_dp: 0.0,
            settled_max_scroll_dp: 0.0,
        })
    }

    fn solve_overflow(&self) -> TabBarLayout {
        let strip_content_dp = self.min_live_content_dp;
        let max_scroll_dp = (strip_content_dp - self.avail_for_strip_dp).max(0.0);
        let settled_max_scroll_dp = if self.is_overflowing {
            (self.min_settled_content_dp - self.settled_avail_for_strip_dp).max(0.0)
        } else {
            0.0
        };
        self.build_layout(TabBarLayoutMetrics {
            base_tab_width_px: self.min_w,
            extra_device_px_tabs: 0,
            extra_device_px_mask: 0,
            is_scrollable: true,
            viewport_dp: self.avail_for_strip_dp,
            content_dp: strip_content_dp,
            max_scroll_dp,
            settled_max_scroll_dp,
        })
    }
}

#[cfg(test)]
pub(crate) fn compute_tab_bar_layout_with_floors(
    input: TabBarLayoutInput<'_>,
    per_tab_min_widths_px: &[f32],
) -> TabBarLayout {
    compute_tab_bar_layout_with_floors_and_separator(input, per_tab_min_widths_px, 0.0, 0.0)
}

#[cfg(test)]
pub(crate) fn compute_tab_bar_layout_with_floors_and_separator(
    input: TabBarLayoutInput<'_>,
    per_tab_min_widths_px: &[f32],
    pinned_separator_width_px: f32,
    settled_pinned_separator_width_px: f32,
) -> TabBarLayout {
    let specs: Vec<TabWidthSpec> = (0..input.live_tab_factors.len())
        .map(|i| TabWidthSpec::Flex {
            floor_px: per_tab_min_widths_px
                .get(i)
                .copied()
                .unwrap_or(input.min_tab_width_px),
        })
        .collect();
    compute_tab_bar_layout_with_specs(
        input,
        &specs,
        pinned_separator_width_px,
        settled_pinned_separator_width_px,
    )
}

pub(crate) fn compute_tab_bar_layout_with_specs(
    input: TabBarLayoutInput<'_>,
    specs: &[TabWidthSpec],
    pinned_separator_width_px: f32,
    settled_pinned_separator_width_px: f32,
) -> TabBarLayout {
    if input.live_tab_factors.is_empty() {
        let sf = sanitize_scale_factor(input.scale_factor);
        let gap_dp = gpui_round_to_device_px(input.gap_px.max(0.0), sf).max(0.0);
        let min_w_dp = (input.min_tab_width_px.max(24.0) * sf - 1e-4)
            .ceil()
            .max(1.0);
        let max_w_dp = gpui_round_to_device_px(input.max_tab_width_px, sf).max(min_w_dp);
        return TabBarLayout {
            base_tab_width_px: max_w_dp / sf,
            extra_device_px_tabs: 0,
            extra_device_px_mask: 0,
            max_tab_width_dp: max_w_dp,
            scale_factor: sf,
            snapped_gap_px: gap_dp / sf,
            is_overflowing: false,
            is_scrollable: false,
            wants_scroll_buttons: false,
            show_scroll_buttons: false,
            arrow_button_clip_width_px: 0.0,
            arrow_button_neg_margin_px: 0.0,
            arrow_slot_width_px: 0.0,
            strip_viewport_width_px: 0.0,
            settled_strip_viewport_width_px: 0.0,
            strip_content_width_px: 0.0,
            max_scroll_px: 0.0,
            settled_max_scroll_px: 0.0,
        };
    }
    TabBarLayoutSolver::new(
        input,
        specs,
        pinned_separator_width_px,
        settled_pinned_separator_width_px,
    )
    .solve()
}

pub(crate) fn compute_reveal_tab_scroll_target_for_widths(
    tab_index: usize,
    tab_widths_px: &[f32],
    gap_px: f32,
    strip_viewport_width_px: f32,
    current_scroll_px: f32,
) -> f32 {
    if tab_widths_px.is_empty() || strip_viewport_width_px <= 0.5 {
        return 0.0;
    }
    let gap = gap_px.max(0.0);
    let idx = tab_index.min(tab_widths_px.len() - 1);
    let content_w: f32 = tab_widths_px.iter().sum::<f32>()
        + vetra_core::num::usize_to_f32(tab_widths_px.len().saturating_sub(1)) * gap;
    let max_scroll = (content_w - strip_viewport_width_px).max(0.0);
    if max_scroll <= 0.5 {
        return 0.0;
    }
    let cur = current_scroll_px.clamp(0.0, max_scroll);
    let tab_left: f32 =
        tab_widths_px[..idx].iter().sum::<f32>() + vetra_core::num::usize_to_f32(idx) * gap;
    let tab_right = tab_left + tab_widths_px[idx];
    if tab_left < cur {
        tab_left.clamp(0.0, max_scroll)
    } else if tab_right > cur + strip_viewport_width_px {
        (tab_right - strip_viewport_width_px).clamp(0.0, max_scroll)
    } else {
        cur
    }
}

#[cfg(test)]
pub(crate) fn compute_reveal_tab_scroll_target(
    tab_index: usize,
    tab_count: usize,
    base_tab_width_px: f32,
    gap_px: f32,
    strip_viewport_width_px: f32,
    current_scroll_px: f32,
) -> f32 {
    let widths = vec![base_tab_width_px; tab_count];
    compute_reveal_tab_scroll_target_for_widths(
        tab_index,
        &widths,
        gap_px,
        strip_viewport_width_px,
        current_scroll_px,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TabCompactChrome {
    pub(crate) show_title: bool,
}

#[cfg(test)]
pub(crate) fn resolve_tab_compact_chrome(
    tab_width_px: f32,
    pad_border_x: f32,
    tab_gap_px: f32,
    font_size_px: f32,
) -> TabCompactChrome {
    resolve_tab_compact_chrome_with_extra(tab_width_px, pad_border_x, tab_gap_px, font_size_px, 0.0)
}

#[cfg(test)]
pub(crate) fn resolve_tab_compact_chrome_with_extra(
    tab_width_px: f32,
    pad_border_x: f32,
    tab_gap_px: f32,
    font_size_px: f32,
    extra_controls_px: f32,
) -> TabCompactChrome {
    resolve_tab_compact_chrome_for_controls(
        tab_width_px,
        pad_border_x,
        tab_gap_px,
        font_size_px,
        true,
        extra_controls_px,
    )
}

pub(crate) fn resolve_tab_compact_chrome_for_controls(
    tab_width_px: f32,
    pad_border_x: f32,
    tab_gap_px: f32,
    font_size_px: f32,
    has_close_button: bool,
    extra_controls_px: f32,
) -> TabCompactChrome {
    let gap = tab_gap_px.max(0.0);
    let fs = font_size_px.max(10.0);
    let close_px = if has_close_button {
        gap + TAB_CONTROL_INNER_HEIGHT_PX
    } else {
        0.0
    };
    let mandatory_px =
        pad_border_x.max(0.0) + TAB_FAVICON_SIZE_PX + close_px + extra_controls_px.max(0.0);
    let extra_inner_px = tab_width_px - mandatory_px;
    let min_title_px = (fs * 0.85).max(10.0);
    let show_title = extra_inner_px >= gap + min_title_px;
    TabCompactChrome { show_title }
}

pub(crate) fn render_static_tab_leading_visual(
    tab_id: TabId,
    leading: TabLeadingVisual,
    favicon: Option<Arc<RenderImage>>,
    favicon_opacity: f32,
    animate_spinner: bool,
) -> gpui::Div {
    let slot = div()
        .w(px(TAB_FAVICON_SIZE_PX))
        .h(px(TAB_CONTROL_INNER_HEIGHT_PX))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center();

    match leading {
        TabLeadingVisual::Internal(glyph) => slot.child(VectorIcon::new(glyph).size(14.0)),
        TabLeadingVisual::LoadingSpinner => {
            if animate_spinner {
                slot.child(
                    VectorIcon::new(IconGlyph::LoaderCircle)
                        .size(14.0)
                        .with_animation(
                            ("tab-loading-spinner", tab_id.0),
                            Animation::new(Duration::from_millis(TAB_SPINNER_PERIOD_MS))
                                .repeat_synced(),
                            |icon, delta| icon.rotate(delta * std::f32::consts::TAU),
                        ),
                )
            } else {
                slot.child(VectorIcon::new(IconGlyph::LoaderCircle).size(14.0))
            }
        }
        TabLeadingVisual::SiteFavicon => {
            if let Some(render_img) = favicon {
                slot.child(
                    img(render_img)
                        .w(px(TAB_FAVICON_SIZE_PX))
                        .h(px(TAB_FAVICON_SIZE_PX))
                        .flex_shrink_0()
                        .opacity(favicon_opacity.clamp(0.0, 1.0)),
                )
            } else {
                slot.child(VectorIcon::new(IconGlyph::Globe).size(14.0))
            }
        }
        TabLeadingVisual::FallbackGlobe => slot.child(VectorIcon::new(IconGlyph::Globe).size(14.0)),
    }
}

pub(crate) fn is_tab_already_active(state: &BrowserState, id: TabId) -> bool {
    state.active_tab == Some(id) && state.tabs.iter().any(|t| t.id == id)
}

pub(crate) fn sync_active_tab_to_engine(
    state: &BrowserState,
    engine: &dyn WebEngine,
    host_attached: bool,
) {
    if !host_attached {
        return;
    }
    if let Some(tab) = state.active_tab() {
        if tab.is_internal() || tab.lifecycle == TabLifecycle::Unloaded {
            let _ = engine.set_active_tab(None);
            let _ = engine.focus_host();
        } else {
            let _ = engine.ensure_tab_loaded(tab.id, &tab.url);
            let _ = engine.set_active_tab(Some(tab.id));
        }
    } else {
        let _ = engine.set_active_tab(None);
    }
}

pub(crate) struct TabActivationOutcome {
    pub(crate) switched: bool,
    pub(crate) needs_notify: bool,
    pub(crate) script_commands: Vec<BrowserCommand>,
}

pub(crate) struct TabSwitchCtx<'a> {
    pub(crate) state: &'a mut BrowserState,
    pub(crate) select_state: &'a mut SelectState,
    pub(crate) address_input: &'a mut TextInputState,
    pub(crate) address_focused: &'a mut bool,
    pub(crate) address_drag: &'a mut TextSelectionDrag,
    pub(crate) pending_reveal_tab: &'a Cell<Option<TabId>>,
    pub(crate) engine: &'a dyn WebEngine,
    pub(crate) host_attached: bool,
    pub(crate) script_engine: &'a mut Option<ScriptEngine>,
}

impl TabSwitchCtx<'_> {
    #[cfg(test)]
    pub(crate) fn activate(&mut self, id: TabId) -> TabActivationOutcome {
        self.activate_with_policy(id, true)
    }

    pub(crate) fn activate_with_policy(
        &mut self,
        id: TabId,
        auto_load_unloaded: bool,
    ) -> TabActivationOutcome {
        if is_tab_already_active(self.state, id) {
            let select_dismissed = self.select_state.dismiss();
            let focus_cleared = *self.address_focused || self.address_drag.is_active();
            *self.address_focused = false;
            *self.address_drag = TextSelectionDrag::None;
            return TabActivationOutcome {
                switched: false,
                needs_notify: select_dismissed || focus_cleared,
                script_commands: Vec::new(),
            };
        }

        let _ = self.select_state.dismiss();
        let unloaded = self.state.activate_tab_with_policy(id, auto_load_unloaded);
        self.finish_activated_tab(id, unloaded)
    }

    #[cfg(test)]
    pub(crate) fn close_and_sync(&mut self, id: TabId) -> Option<TabActivationOutcome> {
        self.close_and_sync_with_policy(id, CloseTabPolicy::default())
    }

    pub(crate) fn close_and_sync_with_policy(
        &mut self,
        id: TabId,
        policy: CloseTabPolicy,
    ) -> Option<TabActivationOutcome> {
        let prev_active = self.state.active_tab;
        let Some(next_id) = self.state.close_tab_with_settings(id, policy) else {
            let _ = self.engine.unload_tab(id);
            return None;
        };
        if prev_active == Some(next_id) {
            let _ = self.engine.unload_tab(id);
            Some(TabActivationOutcome {
                switched: false,
                needs_notify: true,
                script_commands: Vec::new(),
            })
        } else {
            let _ = self.select_state.dismiss();
            let outcome = self.finish_activated_tab(next_id, Vec::new());
            // Unload the closing tab *after* `finish_activated_tab` publishes the incoming
            // `active_tab` to the engine, so multi-threaded CEF sees the incoming live tab
            // before `unload_tab_now` runs and preserves the 120ms overlapped close handoff.
            let _ = self.engine.unload_tab(id);
            Some(outcome)
        }
    }

    fn finish_activated_tab(&mut self, id: TabId, unloaded: Vec<TabId>) -> TabActivationOutcome {
        debug!(tab_id = ?id, "Activated tab");
        self.pending_reveal_tab.set(self.state.active_tab);
        if let Some(tab) = self.state.active_tab() {
            self.address_input.set_text(address_bar_text_for_tab(tab));
            *self.address_focused = false;
            *self.address_drag = TextSelectionDrag::None;
        }
        for dead_id in unloaded {
            let _ = self.engine.unload_tab(dead_id);
        }
        sync_active_tab_to_engine(self.state, self.engine, self.host_attached);
        let script_commands = if let Some(se) = self.script_engine {
            se.emit_event(BrowserEvent::TabActivated(id.0))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        TabActivationOutcome {
            switched: true,
            needs_notify: true,
            script_commands,
        }
    }
}

pub(crate) fn configure_tab_motion(
    motion: InteractiveMotion,
    is_active: bool,
    hover_spring: Option<gpui::SpringConfig>,
    active_spring: Option<gpui::SpringConfig>,
) -> InteractiveMotion {
    motion
        .active(is_active)
        .pressable(false)
        .hover_spring(hover_spring)
        .active_spring(active_spring)
}

pub(crate) fn tab_icon_slot(glyph: IconGlyph) -> gpui::Div {
    div()
        .w(px(TAB_CONTROL_INNER_HEIGHT_PX))
        .h(px(TAB_CONTROL_INNER_HEIGHT_PX))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .child(VectorIcon::new(glyph).size(14.0))
}

pub(crate) fn nav_icon_slot(glyph: IconGlyph) -> gpui::Div {
    div()
        .w(px(14.0))
        .h(px(NAV_CONTROL_INNER_HEIGHT_PX))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .child(VectorIcon::new(glyph).size(14.0))
}
