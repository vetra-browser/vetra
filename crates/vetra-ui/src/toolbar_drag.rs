use std::collections::HashMap;
use std::time::{Duration, Instant};
use vetra_core::{AppSettings, ToolbarItem, WindowControlsSide};

use crate::WINDOW_CONTROLS_TOTAL_WIDTH_PX;
use crate::dialogs::toolbar_drag_ghost_size;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChromePanel {
    TabBar,
    UrlBar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ToolbarItemKey {
    pub(crate) item: ToolbarItem,
    pub(crate) occurrence: usize,
}

pub(crate) fn available_palette_items(
    tab_items: &[ToolbarItem],
    url_items: &[ToolbarItem],
) -> Vec<ToolbarItem> {
    ToolbarItem::ALL_ITEMS
        .into_iter()
        .filter(|&item| {
            item.is_repeatable() || (!tab_items.contains(&item) && !url_items.contains(&item))
        })
        .collect()
}

pub(crate) fn build_panel_item_keys(items: &[ToolbarItem]) -> Vec<ToolbarItemKey> {
    let mut counts: HashMap<ToolbarItem, usize> = HashMap::new();
    items
        .iter()
        .map(|&item| {
            let occ = if item.is_repeatable() {
                let c = counts.entry(item).or_insert(0);
                let out = *c;
                *c += 1;
                out
            } else {
                0
            };
            ToolbarItemKey {
                item,
                occurrence: occ,
            }
        })
        .collect()
}

pub(crate) const TOOLBAR_DRAG_THRESHOLD_PX: f32 = 5.0;

#[expect(
    clippy::struct_excessive_bools,
    reason = "independent toolbar drag lifecycle and drop-target flags"
)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct ToolbarDragState {
    pub(crate) panel: ChromePanel,
    pub(crate) index: usize,
    pub(crate) item: ToolbarItem,
    pub(crate) start_screen_x: i32,
    pub(crate) start_screen_y: i32,
    pub(crate) dragging: bool,
    pub(crate) suppress_click_popover: bool,
    /// Current pointer X in window coordinates.
    pub(crate) current_x: f32,
    pub(crate) dirty: bool,
    pub(crate) over_palette: bool,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct PaletteDragState {
    pub(crate) generation: u64,
    pub(crate) placed: Option<(ChromePanel, usize)>,
}

pub(crate) fn compute_toolbar_insert_index_by_key(
    items: &[ToolbarItemKey],
    cur_x: f32,
    bounds: &[(ToolbarItemKey, f32, f32)],
) -> usize {
    for (idx, key) in items.iter().enumerate() {
        if let Some(&(_, left, width)) = bounds.iter().find(|(b_key, _, _)| b_key == key)
            && cur_x < left + width * 0.5
        {
            return idx;
        }
    }
    items.len()
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct WindowControlsDragState {
    pub(crate) grab_offset_x: f32,
    pub(crate) current_x: f32,
    pub(crate) initial_side: WindowControlsSide,
}

pub(crate) fn compute_window_controls_drag_dx(
    side: WindowControlsSide,
    viewport_width_px: f32,
    current_x: f32,
    grab_offset_x: f32,
) -> f32 {
    let max_left = (viewport_width_px - WINDOW_CONTROLS_TOTAL_WIDTH_PX).max(0.0);
    let anchor_x = match side {
        WindowControlsSide::Left => 0.0,
        WindowControlsSide::Right => max_left,
    };
    let desired_left = (current_x - grab_offset_x).clamp(0.0, max_left);
    desired_left - anchor_x
}

pub(crate) fn resolve_tab_bar_vertical_padding(
    tab_bar_padding: Option<vetra_core::style::Edges>,
    url_bar_padding: Option<vetra_core::style::Edges>,
    tab_bar_above_url_bar: bool,
) -> (f32, f32) {
    let tab_pad_top = tab_bar_padding.map_or(0.0, |p| p.top.max(0.0));
    let tab_pad_bottom = tab_bar_padding.map_or(0.0, |p| p.bottom.max(0.0));
    if tab_bar_above_url_bar {
        (tab_pad_top, tab_pad_bottom)
    } else {
        // When `#url-bar` is on top and `#tab-bar` is below it, keep `#url-bar`'s symmetric
        // vertical padding (so its controls stay centered with `#window-controls`) and move
        // `#tab-bar`'s bottom gap to sit between `#tab-bar` and the web page instead of
        // stacking `url_bar.pb + tab_bar.pt` in the middle and leaving `0px` at the bottom.
        let url_pb = url_bar_padding.map_or(6.0, |p| p.bottom.max(0.0));
        (0.0, url_pb)
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ChromeBarDragState {
    pub(crate) bar_is_tab_bar: bool,
    pub(crate) start_y: f32,
    pub(crate) current_y: f32,
    pub(crate) dirty: bool,
}

pub(crate) fn is_toolbar_layout_default(settings: &AppSettings) -> bool {
    settings.tab_bar_items == ToolbarItem::DEFAULT_TAB_BAR_ORDER
        && settings.url_bar_items == ToolbarItem::DEFAULT_ORDER
        && settings.tab_bar_above_url_bar
        && settings.window_controls_side == WindowControlsSide::Right
        && settings.menu_button_icon == vetra_core::MenuButtonIcon::default()
        && !settings.menu_button_logo_color
        && settings.menu_button_logo_chevron
}

pub(crate) const TOOLBAR_CROSSFADE_DURATION: Duration = Duration::from_millis(180);

#[derive(Debug, Clone, Copy)]
pub(crate) struct CrossfadeGhost<T> {
    pub(crate) payload: T,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) w: f32,
    pub(crate) h: f32,
    pub(crate) initial_opacity: f32,
    pub(crate) clip_x: Option<(f32, f32)>,
    pub(crate) started_at: Instant,
}

pub(crate) fn toolbar_crossfade_progress(
    started_at: Instant,
    now: Instant,
    reduce_motion: bool,
) -> f32 {
    if reduce_motion {
        return 1.0;
    }
    let t = (now.saturating_duration_since(started_at).as_secs_f32()
        / TOOLBAR_CROSSFADE_DURATION.as_secs_f32())
    .clamp(0.0, 1.0);
    // Smooth ease-out curve shared by outgoing ghost (1 - p) and incoming item (p).
    1.0 - (1.0 - t) * (1.0 - t)
}

impl<T> CrossfadeGhost<T> {
    pub(crate) fn new(payload: T, x: f32, y: f32, w: f32, h: f32, started_at: Instant) -> Self {
        Self {
            payload,
            x,
            y,
            w,
            h,
            initial_opacity: 1.0,
            clip_x: None,
            started_at,
        }
    }

    pub(crate) fn with_initial_opacity(mut self, initial_opacity: f32) -> Self {
        self.initial_opacity = initial_opacity.clamp(0.0, 1.0);
        self
    }

    pub(crate) fn with_clip_x(mut self, clip_x: Option<(f32, f32)>) -> Self {
        self.clip_x = clip_x;
        self
    }

    pub(crate) fn opacity(&self, now: Instant, reduce_motion: bool) -> f32 {
        let rem =
            (1.0 - toolbar_crossfade_progress(self.started_at, now, reduce_motion)).clamp(0.0, 1.0);
        (self.initial_opacity * rem).clamp(0.0, 1.0)
    }

    pub(crate) fn is_finished(&self, now: Instant, reduce_motion: bool) -> bool {
        reduce_motion
            || self.initial_opacity <= 0.005
            || now.saturating_duration_since(self.started_at) >= TOOLBAR_CROSSFADE_DURATION
    }
}

pub(crate) type ToolbarFadeGhost = CrossfadeGhost<ToolbarItem>;

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ToolbarSlideOffset {
    pub(crate) x: f32,
    pub(crate) vx: f32,
    pub(crate) sync_fast: bool,
}

impl ToolbarSlideOffset {
    const DRAG_OMEGA: f32 = 26.0;
    const SYNC_OMEGA: f32 = 44.0;

    pub(crate) fn add_delta(&mut self, delta_x: f32) {
        self.x += delta_x;
        self.sync_fast = false;
    }

    pub(crate) fn add_sync_delta(&mut self, delta_x: f32) {
        self.x += delta_x;
        self.sync_fast = true;
    }

    pub(crate) fn set_exact(&mut self, x: f32) {
        self.x = x;
        self.vx = 0.0;
        self.sync_fast = false;
    }

    /// Steps a critically damped horizontal spring back toward `0.0` with zero overshoot.
    /// Background sync moves use a faster spring (`SYNC_OMEGA`, ~170ms visual settle) than local drags.
    pub(crate) fn step(&mut self, dt_secs: f32, reduce_motion: bool) -> bool {
        if reduce_motion {
            self.x = 0.0;
            self.vx = 0.0;
            self.sync_fast = false;
            return true;
        }
        if self.x.abs() < 0.08 && self.vx.abs() < 0.5 {
            self.x = 0.0;
            self.vx = 0.0;
            self.sync_fast = false;
            return true;
        }
        let omega = if self.sync_fast {
            Self::SYNC_OMEGA
        } else {
            Self::DRAG_OMEGA
        };
        let dt = dt_secs.clamp(0.0, 1.0 / 20.0);
        let exp = (-omega * dt).exp();
        // Exact analytical critically-damped solution toward target 0.
        let c1 = self.x;
        let c2 = self.vx + omega * self.x;
        self.x = (c1 + c2 * dt) * exp;
        self.vx = (self.vx - omega * c2 * dt) * exp;
        if self.x.abs() < 0.08 && self.vx.abs() < 0.5 {
            self.x = 0.0;
            self.vx = 0.0;
            self.sync_fast = false;
            true
        } else {
            false
        }
    }
}

pub(crate) fn resolve_toolbar_item_resting_x(bounds_origin_x: f32, applied_offset_x: f32) -> f32 {
    bounds_origin_x - applied_offset_x
}

pub(crate) fn global_panel_keys_for(
    settings: &AppSettings,
    panel: ChromePanel,
) -> Vec<ToolbarItemKey> {
    let tab_keys = build_panel_item_keys(&settings.tab_bar_items);
    if panel == ChromePanel::TabBar {
        return tab_keys;
    }
    let tab_spacers = settings
        .tab_bar_items
        .iter()
        .filter(|it| it.is_repeatable())
        .count();
    let mut url_keys = build_panel_item_keys(&settings.url_bar_items);
    for k in &mut url_keys {
        if k.item.is_repeatable() {
            k.occurrence += tab_spacers;
        }
    }
    url_keys
}

pub(crate) fn is_flex_toolbar_item(item: ToolbarItem) -> bool {
    matches!(item, ToolbarItem::TabStrip | ToolbarItem::AddressBar)
}

/// Returns the uniquely moved item when a single allowed item jumped across 2+ slots within a
/// strip. Returns `None` for unchanged orders, adjacent 2-item swaps (ambiguous, so both neighbors
/// slide), disallowed items, or multi-item resets.
pub(crate) fn detect_single_moved_strip_item<K: Copy + Eq>(
    old_keys: &[K],
    next_keys: &[K],
    allow: impl Fn(K) -> bool,
) -> Option<K> {
    if old_keys.len() != next_keys.len() || old_keys == next_keys {
        return None;
    }
    let mut found: Option<K> = None;
    for &candidate in old_keys {
        let same_rest = old_keys
            .iter()
            .filter(|&&k| k != candidate)
            .eq(next_keys.iter().filter(|&&k| k != candidate));
        if same_rest {
            if found.is_some() {
                return None;
            }
            found = Some(candidate);
        }
    }
    found.filter(|&k| allow(k))
}

pub(crate) fn detect_single_moved_toolbar_item(
    old_keys: &[ToolbarItemKey],
    next_keys: &[ToolbarItemKey],
) -> Option<ToolbarItemKey> {
    detect_single_moved_strip_item(old_keys, next_keys, |k| !is_flex_toolbar_item(k.item))
}

pub(crate) fn predict_toolbar_panel_sync_lefts(
    old_keys: &[ToolbarItemKey],
    old_bounds: &[(ToolbarItemKey, f32, f32)],
    next_keys: &[ToolbarItemKey],
    extra_widths: &[(ToolbarItemKey, f32)],
    gap_px: f32,
) -> Vec<(ToolbarItemKey, f32)> {
    if old_keys == next_keys || old_bounds.is_empty() {
        return Vec::new();
    }
    let gap = gap_px.max(0.0);
    let has_bounds = |key: &ToolbarItemKey| old_bounds.iter().any(|(b_key, _, _)| b_key == key);
    let is_pure_reorder =
        old_keys.len() == next_keys.len() && next_keys.iter().all(|k| old_keys.contains(k));
    if is_pure_reorder {
        let visible_old: Vec<ToolbarItemKey> =
            old_keys.iter().copied().filter(has_bounds).collect();
        let visible_next: Vec<ToolbarItemKey> =
            next_keys.iter().copied().filter(has_bounds).collect();
        if visible_old == visible_next || visible_next.is_empty() {
            return Vec::new();
        }
        return predict_toolbar_slot_lefts_by_key(&visible_next, old_bounds, gap)
            .into_iter()
            .map(|(key, new_left, _)| (key, new_left))
            .collect();
    }

    // Add/remove/cross-panel transfer: anchor items left of the first flex item (plus the flex
    // item's own left edge) to the panel's left edge, and items right of the last flex item to
    // the panel's right edge so flex resizing never causes false shifts across the bar.
    let visible_next: Vec<ToolbarItemKey> = next_keys
        .iter()
        .copied()
        .filter(|k| has_bounds(k) || !old_keys.contains(k))
        .collect();
    if visible_next.is_empty() {
        return Vec::new();
    }
    let start_x = old_bounds
        .iter()
        .map(|(_, left, _)| *left)
        .fold(f32::INFINITY, f32::min);
    let right_edge = old_bounds
        .iter()
        .map(|(_, left, width)| *left + *width)
        .fold(f32::NEG_INFINITY, f32::max);
    if !start_x.is_finite() || !right_edge.is_finite() {
        return Vec::new();
    }
    let width_of = |key: ToolbarItemKey| -> f32 {
        old_bounds
            .iter()
            .find(|(k, _, _)| *k == key)
            .map(|(_, _, w)| *w)
            .or_else(|| {
                extra_widths
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, w)| *w)
            })
            .unwrap_or_else(|| toolbar_drag_ghost_size(key.item).0)
    };

    let first_flex = visible_next
        .iter()
        .position(|k| is_flex_toolbar_item(k.item));
    let last_flex = visible_next
        .iter()
        .rposition(|k| is_flex_toolbar_item(k.item));
    let mut predicted = Vec::new();

    let left_end = first_flex.map_or(visible_next.len(), |idx| idx + 1);
    let mut cursor = start_x;
    for (idx, &key) in visible_next[..left_end].iter().enumerate() {
        if idx > 0 {
            cursor += gap;
        }
        predicted.push((key, cursor));
        cursor += width_of(key);
    }

    if let Some(flex_idx) = last_flex {
        let mut r_cursor = right_edge;
        for (offset, &key) in visible_next[flex_idx + 1..].iter().rev().enumerate() {
            if offset > 0 {
                r_cursor -= gap;
            }
            let w = width_of(key);
            let new_left = r_cursor - w;
            predicted.push((key, new_left));
            r_cursor = new_left;
        }
    }

    predicted
}

pub(crate) fn compute_toolbar_sync_slide_deltas(
    old_keys: &[ToolbarItemKey],
    old_bounds: &[(ToolbarItemKey, f32, f32)],
    next_keys: &[ToolbarItemKey],
    extra_widths: &[(ToolbarItemKey, f32)],
    gap_px: f32,
) -> Vec<(ToolbarItemKey, f32)> {
    predict_toolbar_panel_sync_lefts(old_keys, old_bounds, next_keys, extra_widths, gap_px)
        .into_iter()
        .filter_map(|(key, new_left)| {
            let &(_, old_left, _) = old_bounds.iter().find(|(b_key, _, _)| *b_key == key)?;
            let delta = old_left - new_left;
            (delta.abs() > 0.1).then_some((key, delta))
        })
        .collect()
}

pub(crate) fn predict_toolbar_slot_lefts_by_key(
    order: &[ToolbarItemKey],
    bounds: &[(ToolbarItemKey, f32, f32)],
    gap_px: f32,
) -> Vec<(ToolbarItemKey, f32, f32)> {
    let start_x = bounds
        .iter()
        .map(|(_, left, _)| *left)
        .fold(f32::INFINITY, f32::min);
    if !start_x.is_finite() {
        return Vec::new();
    }
    let mut cursor = start_x;
    let mut out = Vec::with_capacity(order.len());
    for (idx, &key) in order.iter().enumerate() {
        let Some(&(_, _, width)) = bounds.iter().find(|(b_key, _, _)| *b_key == key) else {
            return Vec::new();
        };
        if idx > 0 {
            cursor += gap_px.max(0.0);
        }
        out.push((key, cursor, width));
        cursor += width;
    }
    out
}

pub(crate) fn toolbar_customize_pulse(elapsed_secs: f32, reduce_motion: bool) -> f32 {
    if reduce_motion {
        return 0.5;
    }
    let wave = (elapsed_secs * std::f32::consts::TAU * 0.45).cos();
    0.5 - 0.5 * wave
}

pub(crate) fn compute_toolbar_reorder_by_key(
    keys: &[ToolbarItemKey],
    dragged_index: usize,
    pointer_x: f32,
    bounds: &[(ToolbarItemKey, f32, f32)],
) -> Option<(Vec<ToolbarItemKey>, usize)> {
    if dragged_index >= keys.len() {
        return None;
    }
    let dragged = keys[dragged_index];
    let mut others_with_x: Vec<(ToolbarItemKey, f32)> = keys
        .iter()
        .enumerate()
        .filter(|(idx, _)| *idx != dragged_index)
        .filter_map(|(_, &key)| {
            bounds
                .iter()
                .find(|(b_key, _, _)| *b_key == key)
                .map(|(_, left, width)| (key, left + width * 0.5))
        })
        .collect();
    if others_with_x.len() + 1 != keys.len() {
        return None;
    }
    others_with_x.sort_by(|a, b| a.1.total_cmp(&b.1));
    let insert_idx = others_with_x
        .iter()
        .filter(|(_, center_x)| pointer_x > *center_x)
        .count()
        .min(others_with_x.len());
    let mut next: Vec<ToolbarItemKey> = others_with_x.into_iter().map(|(k, _)| k).collect();
    next.insert(insert_idx, dragged);
    if next == keys {
        None
    } else {
        Some((next, insert_idx))
    }
}
