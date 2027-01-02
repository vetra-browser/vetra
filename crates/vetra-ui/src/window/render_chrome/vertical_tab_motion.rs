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

#[derive(Clone, Copy)]
struct ReflowTileSnapshot {
    id: TabId,
    target_x: f32,
    target_y: f32,
    target_w: f32,
    h: f32,
    cur_x: f32,
    cur_y: f32,
    cur_w: f32,
    peek_y: f32,
}

fn should_hold_expanding_xw(me: ReflowTileSnapshot, snapshots: &[ReflowTileSnapshot]) -> bool {
    snapshots.iter().any(|other| {
        other.id != me.id
            && (other.target_y - me.target_y).abs() > 1.0
            && (other.cur_y - me.cur_y).abs() < me.h + 1.0
            && me.target_x < other.cur_x + other.cur_w + 1.0
            && other.cur_x < me.target_x + me.target_w + 1.0
    })
}

fn xw_collides_at_cur_y(
    me: ReflowTileSnapshot,
    next_x: f32,
    next_w: f32,
    snapshots: &[ReflowTileSnapshot],
) -> bool {
    snapshots.iter().any(|other| {
        other.id != me.id
            && (other.target_y - me.target_y).abs() > 1.0
            && (other.cur_y - me.cur_y).abs() < me.h + 1.0
            && next_x < other.cur_x + other.cur_w + 1.0
            && other.cur_x < next_x + next_w + 1.0
    })
}

/// Returns the tightest `(gap_next / gap_prev)` shrink ratio so tiles converging onto the same
/// target row finish clearing horizontally right as their vertical separation reaches `row_h + 1.5`,
/// keeping vertical motion continuous instead of pausing into an L-shaped path.
fn merging_shrink_ratio(me: ReflowTileSnapshot, snapshots: &[ReflowTileSnapshot]) -> Option<f32> {
    let clearance = me.h + 1.5;
    let mut min_ratio: Option<f32> = None;
    for other in snapshots {
        if other.id == me.id || (other.target_y - me.target_y).abs() >= 1.0 {
            continue;
        }
        if me.cur_x >= other.cur_x + other.cur_w + 1.0 || other.cur_x >= me.cur_x + me.cur_w + 1.0 {
            continue;
        }
        let dist_prev = (other.cur_y - me.cur_y).abs();
        let dist_next = (other.peek_y - me.peek_y).abs();
        let gap_prev = dist_prev - clearance;
        if gap_prev > 0.5 && dist_next < dist_prev {
            let gap_next = (dist_next - clearance).max(0.0);
            let ratio = (gap_next / gap_prev).clamp(0.0, 1.0);
            min_ratio = Some(min_ratio.map_or(ratio, |cur| cur.min(ratio)));
        }
    }
    min_ratio
}

fn should_hold_merging_y(me: ReflowTileSnapshot, snapshots: &[ReflowTileSnapshot]) -> bool {
    snapshots.iter().any(|other| {
        other.id != me.id
            && (other.target_y - me.target_y).abs() < 1.0
            && me.cur_x < other.cur_x + other.cur_w + 1.0
            && other.cur_x < me.cur_x + me.cur_w + 1.0
            && ((me.peek_y - other.cur_y).abs() < me.h + 1.0
                || (me.peek_y - other.peek_y).abs() < me.h + 1.0)
    })
}

impl VerticalTabReflowState {
    fn step_choreographed_offsets(
        &mut self,
        rects: &[VerticalTabRestingRect],
        dragged_tab_id: Option<TabId>,
        live_ids: &HashSet<TabId>,
        dt: f32,
    ) {
        let mut snapshots: Vec<ReflowTileSnapshot> = rects
            .iter()
            .filter(|&&(id, ..)| Some(id) != dragged_tab_id)
            .map(|&(id, tx, ty, tw, th)| {
                let (ox, oy, ow) = self.offsets.get(&id).copied().unwrap_or_default();
                let mut peek_oy = oy;
                peek_oy.step(dt, false);
                ReflowTileSnapshot {
                    id,
                    target_x: tx,
                    target_y: ty,
                    target_w: tw,
                    h: th,
                    cur_x: tx + ox.x,
                    cur_y: ty + oy.x,
                    cur_w: (tw + ow.x).max(1.0),
                    peek_y: ty + peek_oy.x,
                }
            })
            .collect();
        let snap_by_id: HashMap<TabId, ReflowTileSnapshot> =
            snapshots.iter().map(|s| (s.id, *s)).collect();

        // Pass 1: step X/W (gating expansion until vertical clearance, and coupling shrink pace to
        // vertical convergence so merging tiles glide diagonally without stalling on Y).
        let mut xw_settled: HashMap<TabId, bool> = HashMap::with_capacity(self.offsets.len());
        for (&id, (ox, _, ow)) in &mut self.offsets {
            if !live_ids.contains(&id) {
                continue;
            }
            let prev_x_delta = ox.x;
            let prev_width_delta = ow.x;
            let hold_xw = snap_by_id
                .get(&id)
                .is_some_and(|&me| ow.x < -0.5 && should_hold_expanding_xw(me, &snapshots));
            let settled = if hold_xw {
                ox.vx = 0.0;
                ow.vx = 0.0;
                false
            } else {
                let mut xs = ox.step(dt, false);
                let mut ws = ow.step(dt, false);
                if let Some(&me) = snap_by_id.get(&id)
                    && let Some(ratio) = merging_shrink_ratio(me, &snapshots)
                {
                    let scaled_x_delta = prev_x_delta * ratio;
                    let scaled_width_delta = prev_width_delta * ratio;
                    let next_x_delta = if scaled_x_delta.abs() < ox.x.abs() {
                        scaled_x_delta
                    } else {
                        ox.x
                    };
                    let next_width_delta = if scaled_width_delta.abs() < ow.x.abs() {
                        scaled_width_delta
                    } else {
                        ow.x
                    };
                    let cand_x = me.target_x + next_x_delta;
                    let cand_w = (me.target_w + next_width_delta).max(1.0);
                    if !xw_collides_at_cur_y(me, cand_x, cand_w, &snapshots) {
                        if (next_x_delta - ox.x).abs() > 0.01 {
                            ox.x = next_x_delta;
                            ox.vx = 0.0;
                            xs = ox.x.abs() < 0.08;
                        }
                        if (next_width_delta - ow.x).abs() > 0.01 {
                            ow.x = next_width_delta;
                            ow.vx = 0.0;
                            ws = ow.x.abs() < 0.08;
                        }
                    }
                }
                xs && ws
            };
            xw_settled.insert(id, settled);
        }

        // Refresh snapshots with post-step X/W so Pass 2 sees cleared horizontal spans on the same
        // frame without introducing a 1-frame vertical stall.
        for snap in &mut snapshots {
            if let Some(&(ox, _, ow)) = self.offsets.get(&snap.id) {
                snap.cur_x = snap.target_x + ox.x;
                snap.cur_w = (snap.target_w + ow.x).max(1.0);
            }
        }
        let post_snap_by_id: HashMap<TabId, ReflowTileSnapshot> =
            snapshots.iter().map(|s| (s.id, *s)).collect();

        // Pass 2: step Y (holding only if post-step X/W still collides on the target row).
        self.offsets.retain(|id, (_, oy, _)| {
            if !live_ids.contains(id) {
                return false;
            }
            let hold_y = post_snap_by_id
                .get(id)
                .is_some_and(|&me| oy.x.abs() > 0.5 && should_hold_merging_y(me, &snapshots));
            let y_settled = if hold_y {
                oy.vx = 0.0;
                false
            } else {
                oy.step(dt, false)
            };
            !(xw_settled.get(id).copied().unwrap_or(true) && y_settled)
        });
    }

    pub(in crate::window) fn update_and_step(
        &mut self,
        rects: &[VerticalTabRestingRect],
        sep_y: Option<f32>,
        dragged_tab_id: Option<TabId>,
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
                    let width_changing = dw.abs() > 0.5;
                    if dx.abs() > 0.5 {
                        if width_changing {
                            entry.0.add_sync_delta(dx);
                        } else {
                            entry.0.add_delta(dx);
                        }
                    }
                    if dy.abs() > 0.5 {
                        entry.1.add_delta(dy);
                    }
                    if width_changing {
                        entry.2.add_sync_delta(dw);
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

        self.step_choreographed_offsets(rects, dragged_tab_id, &live_ids, dt);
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
            None,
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
            None,
            true,
            t1,
            false
        ));
        let (dx, dy, dw, resting_w) = reflow.rect_offset_for(id);
        assert!(
            dx > 70.0 && dy < -20.0 && dw < -70.0 && resting_w == Some(224.0),
            "expected 2D + width FLIP offset, got ({dx}, {dy}, {dw}, {resting_w:?})"
        );
        assert!(reflow.separator_offset_y() < -50.0);

        // Reduce motion clears offsets immediately.
        let t2 = t1 + Duration::from_millis(16);
        assert!(!reflow.update_and_step(
            &[(id, 0.0, 38.0, 224.0, 34.0)],
            Some(114.0),
            None,
            true,
            t2,
            true
        ));
        assert_eq!(reflow.rect_offset_for(id), (0.0, 0.0, 0.0, Some(224.0)));
        assert_eq!(reflow.separator_offset_y(), 0.0);
    }

    fn rects_overlap_px(a: (f32, f32, f32, f32), b: (f32, f32, f32, f32)) -> bool {
        let x_overlap = (a.0 + a.2).min(b.0 + b.2) - a.0.max(b.0);
        let y_overlap = (a.1 + a.3).min(b.1 + b.3) - a.1.max(b.1);
        x_overlap > 0.5 && y_overlap > 0.5
    }

    #[test]
    fn vertical_tab_reflow_never_overlaps_icon_tiles_during_split_or_reunite() {
        let mut reflow = VerticalTabReflowState::default();
        let mut now = Instant::now();
        let a = TabId(1);
        let b = TabId(2);
        let row_h = 34.0_f32;

        // Seed packed 2-tile row on Row 1 (`y = 38`).
        let packed_row1 = [(a, 0.0, 38.0, 110.0, row_h), (b, 114.0, 38.0, 110.0, row_h)];
        assert!(!reflow.update_and_step(&packed_row1, None, None, true, now, false));

        // 1. Split apart: A -> Row 0 (full width), B -> Row 2 (full width).
        let split_rows = [(a, 0.0, 0.0, 224.0, row_h), (b, 0.0, 76.0, 224.0, row_h)];
        for frame in 0..40 {
            now += Duration::from_millis(16);
            let animating = reflow.update_and_step(&split_rows, None, None, true, now, false);
            let (ax, ay, aw, _) = reflow.rect_offset_for(a);
            let (bx, by, bw, _) = reflow.rect_offset_for(b);
            let ra = (0.0 + ax, 0.0 + ay, 224.0 + aw, row_h);
            let rb = (0.0 + bx, 76.0 + by, 224.0 + bw, row_h);
            assert!(
                !rects_overlap_px(ra, rb),
                "split frame {frame} overlapped: A={ra:?} B={rb:?}"
            );
            if !animating {
                break;
            }
        }
        assert!(
            !reflow.is_animating(),
            "split animation must settle within 40 frames"
        );

        // 2. Reunite onto Row 0: A stays on Row 0 (left half), B flies up from Row 2 (right half).
        let packed_row0 = [(a, 0.0, 0.0, 110.0, row_h), (b, 114.0, 0.0, 110.0, row_h)];
        for frame in 0..40 {
            now += Duration::from_millis(16);
            let animating = reflow.update_and_step(&packed_row0, None, None, true, now, false);
            let (ax, ay, aw, _) = reflow.rect_offset_for(a);
            let (bx, by, bw, _) = reflow.rect_offset_for(b);
            let ra = (0.0 + ax, 0.0 + ay, 110.0 + aw, row_h);
            let rb = (114.0 + bx, 0.0 + by, 110.0 + bw, row_h);
            assert!(
                !rects_overlap_px(ra, rb),
                "reunite frame {frame} overlapped: A={ra:?} B={rb:?}"
            );
            if !animating {
                break;
            }
        }
        assert!(
            !reflow.is_animating(),
            "reunite animation must settle within 40 frames"
        );

        // 3. Split again from Row 0, then reunite symmetrically onto Row 1 (`y = 38`).
        for _ in 0..40 {
            now += Duration::from_millis(16);
            if !reflow.update_and_step(&split_rows, None, None, true, now, false) {
                break;
            }
        }
        for frame in 0..40 {
            now += Duration::from_millis(16);
            let animating = reflow.update_and_step(&packed_row1, None, None, true, now, false);
            let (ax, ay, aw, _) = reflow.rect_offset_for(a);
            let (bx, by, bw, _) = reflow.rect_offset_for(b);
            let ra = (0.0 + ax, 38.0 + ay, 110.0 + aw, row_h);
            let rb = (114.0 + bx, 38.0 + by, 110.0 + bw, row_h);
            assert!(
                !rects_overlap_px(ra, rb),
                "symmetric reunite frame {frame} overlapped: A={ra:?} B={rb:?}"
            );
            if !animating {
                break;
            }
        }
        assert!(
            !reflow.is_animating(),
            "symmetric reunite animation must settle within 40 frames"
        );
    }

    #[test]
    fn vertical_tab_reflow_moves_diagonally_without_l_shape_stalls() {
        let mut reflow = VerticalTabReflowState::default();
        let mut now = Instant::now();
        let a = TabId(1);
        let b = TabId(2);
        let dragged = TabId(99);
        let row_h = 34.0_f32;

        // Seed packed 2-tile row on Row 0 with dragged titled tab on Row 1.
        let initial = [
            (a, 0.0, 0.0, 110.0, row_h),
            (b, 114.0, 0.0, 110.0, row_h),
            (dragged, 0.0, 38.0, 224.0, row_h),
        ];
        assert!(!reflow.update_and_step(&initial, None, Some(dragged), true, now, false));

        // 1. Split: dragged tab inserts between A (Row 0) and B (Row 2).
        // Once B clears A vertically (y >= 48), it must already be expanding diagonally rather
        // than waiting for the dragged tab at y = 38 to clear.
        let split = [
            (a, 0.0, 0.0, 224.0, row_h),
            (dragged, 0.0, 38.0, 224.0, row_h),
            (b, 0.0, 76.0, 224.0, row_h),
        ];
        let mut saw_diagonal_split_expansion = false;
        for frame in 0..40 {
            now += Duration::from_millis(16);
            let animating = reflow.update_and_step(&split, None, Some(dragged), true, now, false);
            let (ax, ay, aw, _) = reflow.rect_offset_for(a);
            let (bx, by, bw, _) = reflow.rect_offset_for(b);
            let ra = (0.0 + ax, 0.0 + ay, 224.0 + aw, row_h);
            let rb = (0.0 + bx, 76.0 + by, 224.0 + bw, row_h);
            assert!(
                !rects_overlap_px(ra, rb),
                "split frame {frame} overlapped: A={ra:?} B={rb:?}"
            );
            if rb.1 >= 45.0 && rb.1 <= 68.0 && rb.2 > 130.0 {
                saw_diagonal_split_expansion = true;
            }
            if !animating {
                break;
            }
        }
        assert!(
            saw_diagonal_split_expansion,
            "B must expand diagonally while descending past A instead of waiting at the bottom"
        );

        // 2. Reunite onto Row 0: B must move monotonically upward on every frame until settled
        // (zero vertical stall frames) while shrinking smoothly with zero overlap.
        let reunite_row0 = [
            (a, 0.0, 0.0, 110.0, row_h),
            (b, 114.0, 0.0, 110.0, row_h),
            (dragged, 0.0, 38.0, 224.0, row_h),
        ];
        let mut prev_by = 76.0_f32;
        for frame in 0..40 {
            now += Duration::from_millis(16);
            let animating =
                reflow.update_and_step(&reunite_row0, None, Some(dragged), true, now, false);
            let (ax, ay, aw, _) = reflow.rect_offset_for(a);
            let (bx, by, bw, _) = reflow.rect_offset_for(b);
            let ra = (0.0 + ax, 0.0 + ay, 110.0 + aw, row_h);
            let rb = (114.0 + bx, 0.0 + by, 110.0 + bw, row_h);
            assert!(
                !rects_overlap_px(ra, rb),
                "reunite frame {frame} overlapped: A={ra:?} B={rb:?}"
            );
            if prev_by > 1.0 {
                assert!(
                    rb.1 < prev_by - 0.1,
                    "reunite frame {frame} stalled vertically at y={} (prev={prev_by})",
                    rb.1
                );
            }
            prev_by = rb.1;
            if !animating {
                break;
            }
        }
        assert!(!reflow.is_animating());
    }
}
