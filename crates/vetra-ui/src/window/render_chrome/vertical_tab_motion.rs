use std::collections::{HashMap, HashSet};
use std::time::Instant;

use gpui::{AnyElement, IntoElement as _, ParentElement as _, Styled as _, div, px};
use vetra_core::TabId;
use vetra_core::num::usize_to_f32;

use super::{sanitize_scale_factor, snap_to_device_px};
use crate::toolbar_drag::ToolbarSlideOffset;

#[derive(Clone, Copy)]
pub(super) struct VerticalGridGlideInput<'a> {
    pub(super) row_counts: &'a [usize],
    pub(super) avail_w: f32,
    pub(super) row_h: f32,
    pub(super) gap_px: f32,
    pub(super) expand_phase: f32,
    pub(super) scale_factor: f32,
}

#[derive(Clone, Copy)]
pub(super) struct VerticalPinnedGlideInput {
    pub(super) count: usize,
    pub(super) cols: usize,
    pub(super) avail_w: f32,
    pub(super) row_h: f32,
    pub(super) gap_px: f32,
    pub(super) expand_phase: f32,
    pub(super) scale_factor: f32,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct VerticalGlideTile {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) w: f32,
}

#[derive(Debug, Clone)]
pub(super) struct VerticalGlideLayout {
    pub(super) container_height_px: f32,
    pub(super) tiles: Vec<VerticalGlideTile>,
}

/// Computes smoothly interpolated 2D positions, widths, and container height for any contiguous
/// run of vertical side-panel tiles (icon-only pinned tabs or packed toolbar button rows) as the
/// side panel expands (`0.0` -> `1.0`) or collapses.
pub(super) fn compute_vertical_grid_glide_layout(
    input: VerticalGridGlideInput<'_>,
) -> VerticalGlideLayout {
    let n: usize = input.row_counts.iter().copied().sum();
    if n == 0 {
        return VerticalGlideLayout {
            container_height_px: 0.0,
            tiles: Vec::new(),
        };
    }
    let t = input.expand_phase.clamp(0.0, 1.0);
    let avail_w = input.avail_w.max(1.0);
    let row_step = input.row_h + input.gap_px;

    let collapsed_h =
        usize_to_f32(n) * input.row_h + usize_to_f32(n.saturating_sub(1)) * input.gap_px;
    let expanded_rows = input.row_counts.len();
    let expanded_h = usize_to_f32(expanded_rows) * input.row_h
        + usize_to_f32(expanded_rows.saturating_sub(1)) * input.gap_px;
    let container_height_px = snap_to_device_px(
        collapsed_h + (expanded_h - collapsed_h) * t,
        sanitize_scale_factor(input.scale_factor),
    );

    let mut tiles = Vec::with_capacity(n);
    let mut flat_idx = 0usize;
    for (grid_row, &raw_row_count) in input.row_counts.iter().enumerate() {
        let row_count = raw_row_count.max(1);
        let tile_w1 = ((avail_w - usize_to_f32(row_count.saturating_sub(1)) * input.gap_px)
            / usize_to_f32(row_count))
        .max(1.0);
        let y1 = usize_to_f32(grid_row) * row_step;
        for grid_col in 0..raw_row_count {
            let x1 = usize_to_f32(grid_col) * (tile_w1 + input.gap_px);
            let y0 = usize_to_f32(flat_idx) * row_step;
            tiles.push(VerticalGlideTile {
                x: x1 * t,
                y: y0 + (y1 - y0) * t,
                w: avail_w + (tile_w1 - avail_w) * t,
            });
            flat_idx += 1;
        }
    }

    VerticalGlideLayout {
        container_height_px,
        tiles,
    }
}

/// Convenience wrapper for uniform-column grids (icon-only pinned tab runs).
pub(super) fn compute_vertical_pinned_glide_layout(
    input: VerticalPinnedGlideInput,
) -> VerticalGlideLayout {
    if input.count == 0 {
        return VerticalGlideLayout {
            container_height_px: 0.0,
            tiles: Vec::new(),
        };
    }
    let cols = input.cols.max(1);
    let full_rows = input.count / cols;
    let rem = input.count % cols;
    let mut row_counts = vec![cols; full_rows];
    if rem > 0 {
        row_counts.push(rem);
    }
    compute_vertical_grid_glide_layout(VerticalGridGlideInput {
        row_counts: &row_counts,
        avail_w: input.avail_w,
        row_h: input.row_h,
        gap_px: input.gap_px,
        expand_phase: input.expand_phase,
        scale_factor: input.scale_factor,
    })
}

/// Renders a shared absolutely-positioned 2D glide container for vertical side-panel tile runs
/// (both icon-only pinned tabs and side-panel button rows).
pub(super) fn render_vertical_glide_container(
    container_height_px: f32,
    row_h: f32,
    items: impl IntoIterator<Item = (VerticalGlideTile, AnyElement)>,
) -> AnyElement {
    let positioned: Vec<_> = items
        .into_iter()
        .map(|(slot, child)| {
            div()
                .absolute()
                .left(px(slot.x))
                .top(px(slot.y))
                .w(px(slot.w))
                .h(px(row_h))
                .flex()
                .flex_row()
                .items_center()
                .child(child)
        })
        .collect();
    div()
        .relative()
        .w_full()
        .h(px(container_height_px))
        .flex_shrink_0()
        .children(positioned)
        .into_any_element()
}

/// Tracks 2D + width FLIP spring offsets for vertical tab strip reflows (toggling pinned titles,
/// pinning/unpinning, resizing across grid column thresholds, and 2D pinned drag swaps).
#[derive(Default)]
pub(in crate::window) struct VerticalTabReflowState {
    last_rects: HashMap<TabId, (f32, f32, f32)>,
    offsets: HashMap<TabId, (ToolbarSlideOffset, ToolbarSlideOffset, ToolbarSlideOffset)>,
    last_sep_y: Option<f32>,
    sep_offset_y: ToolbarSlideOffset,
    last_step: Option<Instant>,
    animating: bool,
}

impl VerticalTabReflowState {
    pub(in crate::window) fn update_and_step(
        &mut self,
        rects: &[VerticalTabRestingRect],
        sep_y: Option<f32>,
        enable_flip: bool,
        now: Instant,
        reduce_motion: bool,
    ) -> bool {
        let dt = self.last_step.map_or(0.0, |prev| {
            now.saturating_duration_since(prev).as_secs_f32()
        });
        self.last_step = Some(now);

        if !enable_flip || reduce_motion {
            self.last_rects.clear();
            for &(id, x, y, w, _) in rects {
                self.last_rects.insert(id, (x, y, w));
            }
            self.last_sep_y = sep_y;
            self.offsets.clear();
            self.sep_offset_y = ToolbarSlideOffset::default();
            self.animating = false;
            return false;
        }

        let mut live_ids = HashSet::with_capacity(rects.len());
        for &(id, new_x, new_y, new_w, _) in rects {
            live_ids.insert(id);
            if let Some(&(prev_x, prev_y, prev_w)) = self.last_rects.get(&id) {
                let dx = prev_x - new_x;
                let dy = prev_y - new_y;
                let dw = prev_w - new_w;
                if dx.abs() > 0.5 || dy.abs() > 0.5 || dw.abs() > 0.5 {
                    let entry = self.offsets.entry(id).or_default();
                    if dx.abs() > 0.5 {
                        entry.0.add_delta(dx);
                    }
                    if dy.abs() > 0.5 {
                        entry.1.add_delta(dy);
                    }
                    if dw.abs() > 0.5 {
                        entry.2.add_delta(dw);
                    }
                }
            }
        }
        if let (Some(prev_sep), Some(cur_sep)) = (self.last_sep_y, sep_y) {
            let dy = prev_sep - cur_sep;
            if dy.abs() > 0.5 {
                self.sep_offset_y.add_delta(dy);
            }
        } else if sep_y.is_none() {
            self.sep_offset_y = ToolbarSlideOffset::default();
        }

        self.last_rects.clear();
        for &(id, x, y, w, _) in rects {
            self.last_rects.insert(id, (x, y, w));
        }
        self.last_sep_y = sep_y;

        self.offsets.retain(|id, (ox, oy, ow)| {
            if !live_ids.contains(id) {
                return false;
            }
            let x_settled = ox.step(dt, false);
            let y_settled = oy.step(dt, false);
            let w_settled = ow.step(dt, false);
            !(x_settled && y_settled && w_settled)
        });
        let sep_settled = self.sep_offset_y.step(dt, false);

        self.animating = !self.offsets.is_empty() || !sep_settled;
        self.animating
    }

    pub(in crate::window) const fn is_animating(&self) -> bool {
        self.animating
    }

    pub(in crate::window) fn set_offset_x(&mut self, tab_id: TabId, dx: f32, now: Instant) {
        if dx.abs() <= 0.1 {
            return;
        }
        self.offsets.entry(tab_id).or_default().0.set_exact(dx);
        self.last_step = Some(now);
        self.animating = true;
    }

    pub(in crate::window) fn rect_offset_for(&self, tab_id: TabId) -> (f32, f32, f32, Option<f32>) {
        let (dx, dy, dw) = self
            .offsets
            .get(&tab_id)
            .map_or((0.0, 0.0, 0.0), |(ox, oy, ow)| (ox.x, oy.x, ow.x));
        let resting_w = self.last_rects.get(&tab_id).map(|&(_, _, w)| w);
        (dx, dy, dw, resting_w)
    }

    pub(in crate::window) fn separator_offset_y(&self) -> f32 {
        self.sep_offset_y.x
    }

    #[cfg(test)]
    pub(in crate::window) fn settle_offsets(&mut self) {
        self.offsets.clear();
        self.sep_offset_y = ToolbarSlideOffset::default();
        self.animating = false;
    }
}

pub(in crate::window) type VerticalTabRestingRect = (TabId, f32, f32, f32, f32);

/// Computes deterministic resting `(x, y, w, h)` rects for every vertical tab and the pinned
/// separator so both `VerticalTabReflowState` and 2D pinned drag bounds prediction share one
/// source of truth.
pub(in crate::window) fn compute_vertical_tab_resting_rects(
    tabs: &[vetra_core::Tab],
    pinned_cols: usize,
    avail_w: f32,
    row_h: f32,
    gap_px: f32,
    pinned_sep_index: Option<usize>,
    sep_live_slot_h: f32,
) -> (Vec<VerticalTabRestingRect>, Option<f32>) {
    let cols = pinned_cols.max(1);
    let row_step = row_h + gap_px;
    let mut rects = Vec::with_capacity(tabs.len());
    let mut sep_y = None;
    let mut cursor_y = 0.0_f32;
    let mut pending_run: Vec<TabId> = Vec::new();

    let flush_run =
        |run: &mut Vec<TabId>, cursor_y: &mut f32, rects: &mut Vec<(TabId, f32, f32, f32, f32)>| {
            if run.is_empty() {
                return;
            }
            for chunk in run.chunks(cols) {
                let count = chunk.len();
                let tile_w = ((avail_w - usize_to_f32(count.saturating_sub(1)) * gap_px)
                    / usize_to_f32(count))
                .max(1.0);
                for (col, &id) in chunk.iter().enumerate() {
                    let x = usize_to_f32(col) * (tile_w + gap_px);
                    rects.push((id, x, *cursor_y, tile_w, row_h));
                }
                *cursor_y += row_step;
            }
            run.clear();
        };

    for (idx, tab) in tabs.iter().enumerate() {
        if pinned_sep_index == Some(idx) && sep_y.is_none() {
            flush_run(&mut pending_run, &mut cursor_y, &mut rects);
            sep_y = Some(cursor_y);
            cursor_y += sep_live_slot_h;
        }
        if tab.is_pinned_icon_only() {
            pending_run.push(tab.id);
        } else {
            flush_run(&mut pending_run, &mut cursor_y, &mut rects);
            rects.push((tab.id, 0.0, cursor_y, avail_w.max(1.0), row_h));
            cursor_y += row_step;
        }
    }
    flush_run(&mut pending_run, &mut cursor_y, &mut rects);
    if pinned_sep_index.is_some() && sep_y.is_none() && !rects.is_empty() {
        sep_y = Some(cursor_y);
    }

    (rects, sep_y)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn vertical_pinned_glide_layout_interpolates_continuously_without_overflow() {
        let avail_w = 125.0;
        let row_h = 34.0;
        let gap_px = 4.0;

        let at_start = compute_vertical_pinned_glide_layout(VerticalPinnedGlideInput {
            count: 2,
            cols: 4,
            avail_w: 34.0,
            row_h,
            gap_px,
            expand_phase: 0.0,
            scale_factor: 1.0,
        });
        assert!((at_start.container_height_px - 72.0).abs() < 0.01);
        assert!((at_start.tiles[1].x).abs() < 0.01);
        assert!((at_start.tiles[1].y - 38.0).abs() < 0.01);

        let at_mid = compute_vertical_pinned_glide_layout(VerticalPinnedGlideInput {
            count: 2,
            cols: 4,
            avail_w,
            row_h,
            gap_px,
            expand_phase: 0.5,
            scale_factor: 1.0,
        });
        assert!((at_mid.container_height_px - 53.0).abs() < 0.01);
        assert!(at_mid.tiles[1].x > 20.0 && at_mid.tiles[1].x < 60.0);
        assert!((at_mid.tiles[1].y - 19.0).abs() < 0.01);
        assert!(
            ((at_mid.tiles[1].x + at_mid.tiles[1].w) - avail_w).abs() < 0.01,
            "rightmost tile must stay flush with avail_w"
        );
        assert!(
            ((at_mid.tiles[1].y + row_h) - at_mid.container_height_px).abs() < 0.01,
            "last tile bottom must match container height"
        );

        let at_end = compute_vertical_pinned_glide_layout(VerticalPinnedGlideInput {
            count: 2,
            cols: 4,
            avail_w: 224.0,
            row_h,
            gap_px,
            expand_phase: 1.0,
            scale_factor: 1.0,
        });
        assert!((at_end.container_height_px - 34.0).abs() < 0.01);
        assert!((at_end.tiles[1].y).abs() < 0.01);
        assert!((at_end.tiles[0].w - 110.0).abs() < 0.01);
        assert!((at_end.tiles[1].x - 114.0).abs() < 0.01);
    }

    #[test]
    fn vertical_grid_glide_layout_handles_uneven_button_rows_without_overflow() {
        let avail_w = 160.0;
        let row_h = 28.0;
        let gap_px = 6.0;
        let layout = compute_vertical_grid_glide_layout(VerticalGridGlideInput {
            row_counts: &[4, 2],
            avail_w,
            row_h,
            gap_px,
            expand_phase: 0.5,
            scale_factor: 1.0,
        });
        assert_eq!(layout.tiles.len(), 6);
        // Rightmost tile of row 0 (idx 3) and row 1 (idx 5) stay flush with avail_w.
        assert!(((layout.tiles[3].x + layout.tiles[3].w) - avail_w).abs() < 0.01);
        assert!(((layout.tiles[5].x + layout.tiles[5].w) - avail_w).abs() < 0.01);
        // Last tile bottom stays flush with container height.
        assert!(((layout.tiles[5].y + row_h) - layout.container_height_px).abs() < 0.01);
    }

    #[test]
    fn vertical_tab_reflow_state_animates_2d_and_width_deltas_and_respects_reduce_motion() {
        let mut reflow = VerticalTabReflowState::default();
        let t0 = Instant::now();
        let id = TabId(7);

        assert!(!reflow.update_and_step(
            &[(id, 114.0, 0.0, 110.0, 34.0)],
            Some(38.0),
            true,
            t0,
            false
        ));
        assert_eq!(reflow.rect_offset_for(id), (0.0, 0.0, 0.0, Some(110.0)));

        // Tab moves from (114, 0, w=110) to (0, 38, w=224) and separator drops from 38 to 114.
        let t1 = t0 + Duration::from_millis(16);
        assert!(reflow.update_and_step(
            &[(id, 0.0, 38.0, 224.0, 34.0)],
            Some(114.0),
            true,
            t1,
            false
        ));
        let (dx, dy, dw, resting_w) = reflow.rect_offset_for(id);
        assert!(
            dx > 80.0 && dy < -20.0 && dw < -80.0 && resting_w == Some(224.0),
            "expected 2D + width FLIP offset, got ({dx}, {dy}, {dw}, {resting_w:?})"
        );
        assert!(reflow.separator_offset_y() < -50.0);

        // Reduce motion clears offsets immediately.
        let t2 = t1 + Duration::from_millis(16);
        assert!(!reflow.update_and_step(
            &[(id, 0.0, 38.0, 224.0, 34.0)],
            Some(114.0),
            true,
            t2,
            true
        ));
        assert_eq!(reflow.rect_offset_for(id), (0.0, 0.0, 0.0, Some(224.0)));
        assert_eq!(reflow.separator_offset_y(), 0.0);
    }
}
