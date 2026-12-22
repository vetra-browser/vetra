mod credits_data;
mod dialogs;
mod fullscreen_anim;
pub mod motion;
mod pages;
pub mod style_bridge;
pub mod widgets;

use gpui::{
    Animation, AnimationExt, AnyElement, App, Bounds, ClipboardItem, Context, FocusHandle, Hsla,
    Image as GpuiImage, ImageFormat, IntoElement, KeyDownEvent, MouseMoveEvent, Pixels, Point,
    Render, RenderImage, ScrollHandle, ShapedLine, SharedString, TextAlign, TextRun,
    TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds, WindowControlArea,
    WindowDecorations, WindowHandle, WindowId, WindowKind, WindowOptions, bounds, canvas, deferred,
    div, fill, img, point, prelude::*, px, rgba, size,
};
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use raw_window_handle::HasWindowHandle;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tracing::{debug, error, info, trace, warn};
use vetra_core::model::normalize_url;
use vetra_core::{
    AppSettings, BrowserCommand, BrowserEvent, BrowserState, BrowsingHistory, FaviconCache,
    HistoryClearRange, HistoryEntryId, HistoryRetention, InternalPage, Language, SavedSession,
    SavedWindowPlacement, SavedWindowSession, ScriptEngine, ScriptLogLevel, ShortcutAction,
    ShortcutBindings, StyleSheet, TabHistoryDeltaPlan, TabHistoryItem, TabId, TabLifecycle,
    TabUrlNavPlan, TextInputState, ToolbarItem, WindowControlsSide, civil_datetime_from_unix_ms,
    days_from_civil, format_shortcut, format_wall_time, is_recordable_history_url,
    map_key_to_us_qwerty, parse_stylesheet,
};
use vetra_engine::{
    EngineEvent, EngineHostId, HostEngine, NavigationHistoryEntry, PumpWakeSignal, ViewportRect,
    WebEngine,
};

use crate::dialogs::{
    CLOSE_CONFIRM_DIALOG_HEIGHT, CLOSE_CONFIRM_DIALOG_WIDTH, CUSTOMIZE_TOOLBAR_PALETTE_WIDTH,
    CloseConfirmDialogView, CustomizeToolbarBarView, FULLSCREEN_TOAST_HEIGHT, FullscreenToastView,
    MENU_POPUP_HEIGHT, MENU_POPUP_WIDTH, MenuPopupView, ModalConfirmActionSpec, ModalConfirmSpec,
    ModalOverlayDriver, NAV_HISTORY_MENU_WIDTH, NavHistoryDirection, NavHistoryMenuAction,
    NavHistoryMenuEntry, NavHistoryMenuView, TAB_CONTEXT_MENU_HEIGHT, TAB_CONTEXT_MENU_WIDTH,
    TOOLBAR_CONTEXT_MENU_WIDTH, TabContextAction, TabContextMenuView, ToolbarContextMenuView,
    ToolbarDragGhostView, clamp_context_menu_origin, compute_customize_palette_height,
    compute_nav_history_menu_height, fullscreen_toast_copy, measure_fullscreen_toast_width,
    resolve_tab_context_menu_flags, resolve_tab_context_menu_hints, toolbar_context_menu_height,
    toolbar_drag_ghost_size, toolbar_item_icon,
};
use crate::fullscreen_anim::{
    DwmFullscreenAnimator, DwmTransitionRequest, DwmTransitionStyle, PhysicalRect,
    query_window_visual_geometry,
};
use crate::motion::{
    ClosingTabGhost, FULLSCREEN_TOAST_TOP_OFFSET_PX, ICON_SPIN_DURATION, ICON_SWAP_DURATION,
    InteractiveMotion, TAB_UNLOADED_FAVICON_OPACITY, TabBarSlideState, TabFaviconOpacityState,
    TabScrollButtonsState, apply_press_tint, caret_blink_alpha, fullscreen_chrome_reveal_phase,
    is_fullscreen_toast_keep_zone, is_fullscreen_top_center_trigger, lerp_hsla, lerp_optional_hsla,
    m3_emphasized_decelerate, m3_standard, sample_icon_swap,
};
use crate::pages::{
    APP_AUTHOR_LABEL, APP_AUTHOR_URL, AboutPageActions, AboutPageData, CreditsPageActions,
    CreditsPageData, HistoryDayGroupView, HistoryEntryRowView, HistoryPageActions, HistoryPageData,
    NewTabPageData, PendingShortcutOp, SettingsPageActions, SettingsPageData, SettingsSection,
    ShortcutEditState, UnloadedTabPageData, apply_history_day_group_toggle,
    apply_history_item_toggle, history_clear_range_label, render_about_page, render_credits_page,
    render_history_page, render_new_tab_page, render_settings_page, render_unloaded_tab_page,
    resolve_group_check_state,
};
use crate::style_bridge::{
    ResolvedInteractiveStyle, apply_animated_interactive_style, apply_style,
    resolve_css_motion_springs, resolve_interactive_style,
};
use crate::widgets::{
    AnimatedHorizontalReveal, ButtonVariant, IconGlyph, SelectState, SliderChangeEvent,
    SmoothScrollHandle, TabStripScrollOverlay, UiLabel, UiPalette, VectorIcon,
    keyboard_scroll_target_top, new_smooth_scroll_handle, resolve_optical_baseline_delta,
    sync_window_hover_state, system_prefers_overlay_scrollbars,
};

const HISTORY_PAGE_INITIAL_LIMIT: usize = 200;
const HISTORY_PAGE_LOAD_MORE_STEP: usize = 200;

fn current_unix_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn local_utc_offset_minutes_for_unix_ms(unix_ms: i64) -> i32 {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::SYSTEMTIME;
        use windows_sys::Win32::System::Time::SystemTimeToTzSpecificLocalTime;
        let utc = civil_datetime_from_unix_ms(unix_ms, 0);
        let sec = (unix_ms.rem_euclid(60_000) / 1_000) as u16;
        let ms = unix_ms.rem_euclid(1_000) as u16;
        let utc_st = SYSTEMTIME {
            wYear: utc.date.year.clamp(1601, 30827) as u16,
            wMonth: u16::from(utc.date.month),
            wDayOfWeek: 0,
            wDay: u16::from(utc.date.day),
            wHour: u16::from(utc.hour),
            wMinute: u16::from(utc.minute),
            wSecond: sec,
            wMilliseconds: ms,
        };
        let mut local_st = utc_st;
        let ok =
            unsafe { SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc_st, &mut local_st) };
        if ok != 0 {
            let utc_mins =
                days_from_civil(utc.date) * 1440 + i64::from(utc.hour) * 60 + i64::from(utc.minute);
            let local_date = vetra_core::CivilDate {
                year: i32::from(local_st.wYear),
                month: (local_st.wMonth as u8).clamp(1, 12),
                day: (local_st.wDay as u8).clamp(1, 31),
            };
            let local_mins = days_from_civil(local_date) * 1440
                + i64::from(local_st.wHour) * 60
                + i64::from(local_st.wMinute);
            return (local_mins - utc_mins).clamp(-1440, 1440) as i32;
        }
        0
    }
    #[cfg(unix)]
    {
        #[repr(C)]
        struct PosixTm {
            tm_sec: std::os::raw::c_int,
            tm_min: std::os::raw::c_int,
            tm_hour: std::os::raw::c_int,
            tm_mday: std::os::raw::c_int,
            tm_mon: std::os::raw::c_int,
            tm_year: std::os::raw::c_int,
            _rest: [std::os::raw::c_int; 16],
        }
        unsafe extern "C" {
            fn localtime_r(timep: *const i64, result: *mut PosixTm) -> *mut PosixTm;
        }
        let secs = unix_ms.div_euclid(1_000);
        let mut tm = PosixTm {
            tm_sec: 0,
            tm_min: 0,
            tm_hour: 0,
            tm_mday: 1,
            tm_mon: 0,
            tm_year: 70,
            _rest: [0; 16],
        };
        let ptr = unsafe { localtime_r(&secs, &mut tm) };
        if !ptr.is_null() {
            let utc = civil_datetime_from_unix_ms(unix_ms, 0);
            let utc_mins =
                days_from_civil(utc.date) * 1440 + i64::from(utc.hour) * 60 + i64::from(utc.minute);
            let local_date = vetra_core::CivilDate {
                year: tm.tm_year + 1900,
                month: ((tm.tm_mon + 1) as u8).clamp(1, 12),
                day: (tm.tm_mday as u8).clamp(1, 31),
            };
            let local_mins = days_from_civil(local_date) * 1440
                + i64::from(tm.tm_hour) * 60
                + i64::from(tm.tm_min);
            return (local_mins - utc_mins).clamp(-1440, 1440) as i32;
        }
        0
    }
    #[cfg(not(any(target_os = "windows", unix)))]
    {
        let _ = unix_ms;
        0
    }
}

struct SharedHistoryStore {
    history: BrowsingHistory,
    revision: u64,
    dirty_since: Option<Instant>,
}

impl SharedHistoryStore {
    fn new(history: BrowsingHistory) -> Self {
        Self {
            history,
            revision: 1,
            dirty_since: None,
        }
    }

    fn mark_dirty(&mut self, now: Instant) {
        self.revision = self.revision.wrapping_add(1).max(1);
        self.dirty_since.get_or_insert(now);
    }

    fn flush_if_due(&mut self, path: &Path, now: Instant, force: bool) {
        if let Some(since) = self.dirty_since
            && (force || now.saturating_duration_since(since) >= SESSION_SAVE_DEBOUNCE)
        {
            self.dirty_since = None;
            if let Err(err) = self.history.save_to_file(path) {
                warn!(%err, path = %path.display(), "Failed to save browsing history");
            }
        }
    }
}

const fn internal_page_icon(page: InternalPage) -> IconGlyph {
    match page {
        InternalPage::NewTab => IconGlyph::Plus,
        InternalPage::History => IconGlyph::History,
        InternalPage::Settings => IconGlyph::Settings,
        InternalPage::About => IconGlyph::Info,
        InternalPage::Credits => IconGlyph::FileText,
    }
}

const APP_NAME: &str = "Vetra";
const TOP_EDGE_REVEAL_Y: f32 = 5.0;
const TOP_EDGE_KEEP_SLOP_Y: f32 = 6.0;
const DEFAULT_EXPANDED_CHROME_BOTTOM_Y: f32 = 77.0;
const DEFAULT_TAB_BAR_HEIGHT_PX: f32 = 36.0;
const DEFAULT_URL_BAR_HEIGHT_PX: f32 = 40.0;
const WINDOW_CONTROL_BTN_WIDTH_PX: f32 = 46.0;
const WINDOW_CONTROLS_TOTAL_WIDTH_PX: f32 = WINDOW_CONTROL_BTN_WIDTH_PX * 3.0;
const WINDOW_DRAG_HANDLE_MIN_WIDTH_PX: f32 = 28.0;
const TAB_OPEN_ANIM_DURATION: Duration = Duration::from_millis(165);
const TAB_OPEN_PRUNE_AFTER: Duration = Duration::from_millis(240);
const MAX_CLOSING_TAB_GHOSTS: usize = 8;
const TAB_CONTROL_INNER_HEIGHT_PX: f32 = 18.0;
const TAB_FAVICON_SIZE_PX: f32 = 16.0;
const DEFAULT_TAB_INNER_GAP_PX: f32 = 6.0;
const DEFAULT_TAB_FONT_SIZE_PX: f32 = 13.0;
const TAB_SCROLL_BTN_WIDTH_PX: f32 = 24.0;
const TAB_SCROLL_HOLD_INITIAL_DELAY: Duration = Duration::from_millis(300);
const TAB_SCROLL_HOLD_REPEAT_INTERVAL: Duration = Duration::from_millis(60);
const TAB_SPINNER_PERIOD_MS: u64 = 800;
const NAV_CONTROL_INNER_HEIGHT_PX: f32 = 18.0;
const NAV_HISTORY_HOLD_DELAY: Duration = Duration::from_millis(380);
const NAV_HISTORY_DRAG_DOWN_THRESHOLD_PX: f32 = 6.0;
const NAV_HISTORY_TOGGLE_DEBOUNCE: Duration = Duration::from_millis(250);
const NAV_HISTORY_CONTEXT_CURSOR_OFFSET_PX: f32 = 2.0;
const SESSION_SAVE_DEBOUNCE: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, Copy)]
struct NavButtonPressState {
    direction: NavHistoryDirection,
    start_pos: Point<Pixels>,
    tab_id: Option<TabId>,
    can_nav: bool,
    menu_opened: bool,
    generation: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChromePanel {
    TabBar,
    UrlBar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct ToolbarItemKey {
    item: ToolbarItem,
    occurrence: usize,
}

fn available_palette_items(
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

fn build_panel_item_keys(items: &[ToolbarItem]) -> Vec<ToolbarItemKey> {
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

#[derive(Debug, Clone, Copy)]
struct ToolbarDragState {
    panel: ChromePanel,
    index: usize,
    /// Cursor distance from the item's left edge when the drag began.
    grab_offset_x: f32,
    /// Current pointer X in window coordinates.
    current_x: f32,
    dirty: bool,
    over_palette: bool,
}

#[derive(Debug, Clone, Copy)]
struct PaletteDragState {
    generation: u64,
    placed: Option<(ChromePanel, usize)>,
}

fn compute_toolbar_insert_index_by_key(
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

fn compute_toolbar_insert_index(
    items: &[ToolbarItem],
    cur_x: f32,
    bounds: &[(ToolbarItem, f32, f32)],
) -> usize {
    for (idx, item) in items.iter().enumerate() {
        if let Some(&(_, left, width)) = bounds.iter().find(|(b_item, _, _)| b_item == item)
            && cur_x < left + width * 0.5
        {
            return idx;
        }
    }
    items.len()
}

#[derive(Debug, Clone, Copy)]
struct WindowControlsDragState {
    grab_offset_x: f32,
    current_x: f32,
    initial_side: WindowControlsSide,
}

fn compute_window_controls_drag_dx(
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

fn resolve_tab_bar_vertical_padding(
    tab_bar_padding: Option<vetra_core::style::Edges>,
    url_bar_padding: Option<vetra_core::style::Edges>,
    tab_bar_above_url_bar: bool,
) -> (f32, f32) {
    let tab_pt = tab_bar_padding.map(|p| p.top.max(0.0)).unwrap_or(0.0);
    let tab_pb = tab_bar_padding.map(|p| p.bottom.max(0.0)).unwrap_or(0.0);
    if tab_bar_above_url_bar {
        (tab_pt, tab_pb)
    } else {
        // When `#url-bar` is on top and `#tab-bar` is below it, keep `#url-bar`'s symmetric
        // vertical padding (so its controls stay centered with `#window-controls`) and move
        // `#tab-bar`'s bottom gap to sit between `#tab-bar` and the web page instead of
        // stacking `url_bar.pb + tab_bar.pt` in the middle and leaving `0px` at the bottom.
        let url_pb = url_bar_padding.map(|p| p.bottom.max(0.0)).unwrap_or(6.0);
        (0.0, url_pb)
    }
}

#[derive(Debug, Clone, Copy)]
struct ChromeBarDragState {
    bar_is_tab_bar: bool,
    start_y: f32,
    current_y: f32,
    dirty: bool,
}

fn is_toolbar_layout_default(settings: &AppSettings) -> bool {
    settings.tab_bar_items == ToolbarItem::DEFAULT_TAB_BAR_ORDER
        && settings.url_bar_items == ToolbarItem::DEFAULT_ORDER
        && settings.tab_bar_above_url_bar
        && settings.window_controls_side == WindowControlsSide::Right
}

const TOOLBAR_CROSSFADE_DURATION: Duration = Duration::from_millis(180);

#[derive(Debug, Clone, Copy)]
struct ToolbarFadeGhost {
    item: ToolbarItem,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    started_at: Instant,
}

fn toolbar_crossfade_progress(started_at: Instant, now: Instant, reduce_motion: bool) -> f32 {
    if reduce_motion {
        return 1.0;
    }
    let t = (now.saturating_duration_since(started_at).as_secs_f32()
        / TOOLBAR_CROSSFADE_DURATION.as_secs_f32())
    .clamp(0.0, 1.0);
    // Smooth ease-out curve shared by outgoing ghost (1 - p) and incoming item (p).
    1.0 - (1.0 - t) * (1.0 - t)
}

impl ToolbarFadeGhost {
    fn opacity(&self, now: Instant, reduce_motion: bool) -> f32 {
        (1.0 - toolbar_crossfade_progress(self.started_at, now, reduce_motion)).clamp(0.0, 1.0)
    }

    fn is_finished(&self, now: Instant, reduce_motion: bool) -> bool {
        reduce_motion
            || now.saturating_duration_since(self.started_at) >= TOOLBAR_CROSSFADE_DURATION
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct ToolbarSlideOffset {
    x: f32,
    vx: f32,
    sync_fast: bool,
}

impl ToolbarSlideOffset {
    const DRAG_OMEGA: f32 = 26.0;
    const SYNC_OMEGA: f32 = 44.0;

    fn add_delta(&mut self, delta_x: f32) {
        self.x += delta_x;
        self.sync_fast = false;
    }

    fn add_sync_delta(&mut self, delta_x: f32) {
        self.x += delta_x;
        self.sync_fast = true;
    }

    fn set_exact(&mut self, x: f32) {
        self.x = x;
        self.vx = 0.0;
        self.sync_fast = false;
    }

    /// Steps a critically damped horizontal spring back toward `0.0` with zero overshoot.
    /// Background sync moves use a faster spring (`SYNC_OMEGA`, ~170ms visual settle) than local drags.
    fn step(&mut self, dt_secs: f32, reduce_motion: bool) -> bool {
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

fn compute_toolbar_drag_visual_dx(drag: ToolbarDragState, current_slot_left: f32) -> f32 {
    (drag.current_x - drag.grab_offset_x) - current_slot_left
}

fn resolve_toolbar_item_resting_x(bounds_origin_x: f32, applied_offset_x: f32) -> f32 {
    bounds_origin_x - applied_offset_x
}

fn global_panel_keys_for(settings: &AppSettings, panel: ChromePanel) -> Vec<ToolbarItemKey> {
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

fn is_flex_toolbar_item(item: ToolbarItem) -> bool {
    matches!(item, ToolbarItem::TabStrip | ToolbarItem::AddressBar)
}

/// Returns the uniquely moved non-flex item when a single item jumped across 2+ slots within a
/// panel. Returns `None` for unchanged orders, adjacent 2-item swaps (ambiguous), flex containers,
/// or multi-item resets.
fn detect_single_moved_toolbar_item(
    old_keys: &[ToolbarItemKey],
    next_keys: &[ToolbarItemKey],
) -> Option<ToolbarItemKey> {
    if old_keys.len() != next_keys.len() || old_keys == next_keys {
        return None;
    }
    let mut found: Option<ToolbarItemKey> = None;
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
    found.filter(|k| !is_flex_toolbar_item(k.item))
}

fn predict_toolbar_panel_sync_lefts(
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

    let left_end = first_flex.map(|idx| idx + 1).unwrap_or(visible_next.len());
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

fn compute_toolbar_sync_slide_deltas(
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

fn predict_toolbar_slot_lefts_by_key(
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

fn predict_toolbar_slot_lefts(
    order: &[ToolbarItem],
    bounds: &[(ToolbarItem, f32, f32)],
    gap_px: f32,
) -> Vec<(ToolbarItem, f32, f32)> {
    let start_x = bounds
        .iter()
        .map(|(_, left, _)| *left)
        .fold(f32::INFINITY, f32::min);
    if !start_x.is_finite() {
        return Vec::new();
    }
    let mut cursor = start_x;
    let mut out = Vec::with_capacity(order.len());
    for (idx, &item) in order.iter().enumerate() {
        let Some(&(_, _, width)) = bounds.iter().find(|(b_item, _, _)| *b_item == item) else {
            return Vec::new();
        };
        if idx > 0 {
            cursor += gap_px.max(0.0);
        }
        out.push((item, cursor, width));
        cursor += width;
    }
    out
}

fn toolbar_customize_pulse(elapsed_secs: f32, reduce_motion: bool) -> f32 {
    if reduce_motion {
        return 0.5;
    }
    let wave = (elapsed_secs * std::f32::consts::TAU * 0.45).cos();
    0.5 - 0.5 * wave
}

fn compute_toolbar_reorder_by_key(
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

fn compute_toolbar_reorder(
    items: &[ToolbarItem],
    dragged: ToolbarItem,
    pointer_x: f32,
    bounds: &[(ToolbarItem, f32, f32)],
) -> Option<Vec<ToolbarItem>> {
    if !items.contains(&dragged) {
        return None;
    }
    let mut others_with_x: Vec<(ToolbarItem, f32)> = items
        .iter()
        .copied()
        .filter(|&item| item != dragged)
        .filter_map(|item| {
            bounds
                .iter()
                .find(|(b_item, _, _)| *b_item == item)
                .map(|(_, left, width)| (item, left + width * 0.5))
        })
        .collect();
    if others_with_x.len() + 1 != items.len() {
        return None;
    }
    others_with_x.sort_by(|a, b| a.1.total_cmp(&b.1));
    let insert_idx = others_with_x
        .iter()
        .filter(|(_, center_x)| pointer_x > *center_x)
        .count();
    let mut next: Vec<ToolbarItem> = others_with_x.into_iter().map(|(item, _)| item).collect();
    next.insert(insert_idx.min(next.len()), dragged);
    if next == items { None } else { Some(next) }
}

const TAB_DRAG_THRESHOLD_PX: f32 = 4.0;
const TAB_DRAG_SWAP_OVERLAP_FRAC: f32 = 0.35;
const TAB_DRAG_DIRECTION_REVERSE_PX: f32 = 6.0;
const TAB_DRAG_AUTOSCROLL_EDGE_PX: f32 = 28.0;
const TAB_DRAG_AUTOSCROLL_MAX_SPEED_PX: f32 = 12.0;

#[derive(Debug, Clone, Copy)]
struct TabDragState {
    tab_id: TabId,
    /// Window-logical X where the left mouse button was pressed down.
    start_x: f32,
    /// Cursor distance from the tab's visual left edge when drag was armed.
    grab_offset_x: f32,
    /// Current pointer X in window-logical coordinates.
    current_x: f32,
    /// Furthest visual left X reached in the active `move_dir` (turning-point anchor).
    turn_anchor_left: f32,
    /// Active drag movement direction: `+1` right, `-1` left, `0` not yet established.
    move_dir: i8,
    /// True once pointer moved at least `TAB_DRAG_THRESHOLD_PX` horizontally.
    dragging: bool,
    /// True if tab order changed at least once during this drag.
    dirty: bool,
}

fn compute_tab_drag_visual_left(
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

fn compute_tab_drag_visual_dx(
    drag: TabDragState,
    current_slot_left: f32,
    dragged_width: f32,
    viewport_left: f32,
    viewport_right: f32,
) -> f32 {
    compute_tab_drag_visual_left(drag, dragged_width, viewport_left, viewport_right)
        - current_slot_left
}

fn step_tab_drag_direction(move_dir: &mut i8, turn_anchor_left: &mut f32, visual_left: f32) {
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

fn step_tab_drag_reorder(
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

fn compute_tab_reorder_target(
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

fn predict_tab_slot_lefts(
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

fn compute_tab_drag_autoscroll_delta(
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

fn should_show_nav_button(can_nav: bool, hide_when_empty: bool) -> bool {
    !hide_when_empty || can_nav
}

fn should_trigger_nav_drag_menu(start_y: f32, current_y: f32) -> bool {
    (current_y - start_y) >= NAV_HISTORY_DRAG_DOWN_THRESHOLD_PX
}

fn was_nav_menu_recently_closed(
    closed_at: Option<(NavHistoryDirection, Instant)>,
    direction: NavHistoryDirection,
    now: Instant,
) -> bool {
    closed_at.is_some_and(|(dir, at)| {
        dir == direction && now.saturating_duration_since(at) <= NAV_HISTORY_TOGGLE_DEBOUNCE
    })
}

fn stylesheet_has_base_id_rule(stylesheet: &StyleSheet, id: &str) -> bool {
    stylesheet.rules.iter().any(|rule| {
        rule.selectors
            .iter()
            .any(|sel| !sel.hover && sel.id.as_deref() == Some(id))
    })
}

fn resolve_new_tab_btn_style(stylesheet: &StyleSheet) -> ResolvedInteractiveStyle {
    let mut resolved = resolve_interactive_style(stylesheet, Some("new-tab-btn"), &["nav-btn"]);
    if !stylesheet_has_base_id_rule(stylesheet, "new-tab-btn") {
        let tab_base = stylesheet.resolve(None, &["tab"]);
        if let Some(tab_pad) = tab_base.padding {
            resolved.base.padding = Some(vetra_core::style::Edges {
                top: tab_pad.top,
                right: tab_pad.top,
                bottom: tab_pad.bottom,
                left: tab_pad.bottom,
            });
        }
        if tab_base.border_radius.is_some() {
            resolved.base.border_radius = tab_base.border_radius;
        }
    }
    resolved
}

fn decode_favicon_render_image(png_bytes: &[u8], cx: &App) -> Option<Arc<RenderImage>> {
    if png_bytes.is_empty() {
        return None;
    }
    let image = GpuiImage::from_bytes(ImageFormat::Png, png_bytes.to_vec());
    let render_image = image.to_image_data(cx.svg_renderer()).ok()?;
    (render_image.frame_count() > 0).then_some(render_image)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TabLeadingVisual {
    Internal(IconGlyph),
    LoadingSpinner,
    SiteFavicon,
    FallbackGlobe,
}

fn address_bar_text_for_tab(tab: &vetra_core::Tab) -> String {
    if tab.internal_page() == Some(InternalPage::NewTab) {
        String::new()
    } else {
        tab.url.clone()
    }
}

fn resolve_tab_leading_visual(
    tab: &vetra_core::Tab,
    has_decoded_favicon: bool,
) -> TabLeadingVisual {
    match tab.internal_page() {
        Some(InternalPage::NewTab) => TabLeadingVisual::Internal(IconGlyph::Plus),
        Some(InternalPage::History) => TabLeadingVisual::Internal(IconGlyph::History),
        Some(InternalPage::Settings) => TabLeadingVisual::Internal(IconGlyph::Settings),
        Some(InternalPage::About) => TabLeadingVisual::Internal(IconGlyph::Info),
        Some(InternalPage::Credits) => TabLeadingVisual::Internal(IconGlyph::FileText),
        None => {
            if tab.lifecycle != TabLifecycle::Unloaded && tab.is_loading {
                TabLeadingVisual::LoadingSpinner
            } else if has_decoded_favicon {
                TabLeadingVisual::SiteFavicon
            } else {
                TabLeadingVisual::FallbackGlobe
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReloadIconAnim {
    None,
    Spin(u64),
    Swap { nonce: u64, to_stop: bool },
}

fn active_tab_shows_stop_button(tab: Option<&vetra_core::Tab>) -> bool {
    tab.is_some_and(|t| !t.is_internal() && t.lifecycle != TabLifecycle::Unloaded && t.is_loading)
}

fn tab_css_classes(tab: &vetra_core::Tab, is_active: bool) -> Vec<&'static str> {
    let mut classes = vec!["tab"];
    if is_active {
        classes.push("active");
    }
    if tab.lifecycle == TabLifecycle::Unloaded {
        classes.push("unloaded");
    } else if !tab.is_internal() && tab.is_loading {
        classes.push("loading");
    }
    classes
}

fn address_text_vertical_positions(
    bounds_y: Pixels,
    bounds_height: Pixels,
    line_height: Pixels,
    delta_y: Pixels,
) -> (Pixels, Pixels) {
    let box_y = bounds_y + ((bounds_height - line_height) * 0.5).max(px(0.0));
    (box_y, box_y + delta_y)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum TopEdgePointerSample {
    WindowMove { x: f32, y: f32, client_width: f32 },
    LeavePoll { x: f32, y: f32, client_width: f32 },
}

fn prepare_settings_file_for_reveal(path: &Path, settings: &AppSettings) -> PathBuf {
    if !path.exists()
        && let Err(err) = settings.save_to_file(path)
    {
        warn!(%err, path = %path.display(), "Failed to materialize settings file before reveal");
    }
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

fn resolve_profile_dir_path(theme_path: &Path, settings_path: &Path) -> Option<PathBuf> {
    theme_path
        .parent()
        .or_else(|| settings_path.parent())
        .filter(|p| !p.as_os_str().is_empty())
        .map(|dir| std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf()))
}

fn apply_initial_auto_hide(state: &mut BrowserState, settings: &AppSettings) {
    if settings.auto_hide_tabs {
        state.set_panel_visible("tab-bar", false);
    }
}

fn should_reduce_motion(settings: &AppSettings) -> bool {
    !settings.animations
}

fn favicons_cache_path(session_path: &Path) -> PathBuf {
    session_path.with_file_name("favicons.cache")
}

fn history_file_path(session_path: &Path) -> PathBuf {
    session_path.with_file_name("history.cfg")
}

fn hydrate_tabs_from_favicon_cache(state: &mut BrowserState, cache: &FaviconCache) {
    for tab in &mut state.tabs {
        if !tab.is_internal() && tab.favicon_png.is_none() {
            tab.favicon_png = cache.get(&tab.url);
        }
    }
}

fn build_persisted_window_session(
    state: &BrowserState,
    window: Option<SavedWindowPlacement>,
    settings: &AppSettings,
) -> SavedWindowSession {
    let mut snap = SavedWindowSession::from_browser_state_and_window(state, window);
    if settings.history_retention == HistoryRetention::Never {
        snap.clear_tab_history();
    }
    snap
}

fn populate_initial_tabs_from_window(
    state: &mut BrowserState,
    settings: &AppSettings,
    session_path: &Path,
    initial_urls: &[String],
    restored_window: Option<&SavedWindowSession>,
) -> FaviconCache {
    let cache = FaviconCache::load_from_file(&favicons_cache_path(session_path));
    if settings.restore_previous_tabs
        && let Some(saved_win) = restored_window
    {
        let win = if settings.history_retention == HistoryRetention::Never {
            saved_win.clone().without_tab_history()
        } else {
            saved_win.clone()
        };
        let single = SavedSession::from_windows(vec![win]);
        if state.restore_session(&single) {
            hydrate_tabs_from_favicon_cache(state, &cache);
            return cache;
        }
    }
    for (idx, url) in initial_urls.iter().enumerate() {
        state.open_tab(url.clone(), idx == 0);
    }
    if state.tabs.is_empty() {
        state.open_tab(InternalPage::NewTab.url(), true);
    }
    hydrate_tabs_from_favicon_cache(state, &cache);
    cache
}

#[cfg(test)]
fn populate_initial_tabs(
    state: &mut BrowserState,
    settings: &AppSettings,
    session_path: &Path,
    initial_urls: &[String],
) -> FaviconCache {
    let restored = SavedSession::load_from_file(session_path).map(|saved| SavedWindowSession {
        tabs: saved.tabs,
        active_index: saved.active_index,
        window: saved.window,
    });
    populate_initial_tabs_from_window(
        state,
        settings,
        session_path,
        initial_urls,
        restored.as_ref(),
    )
}

fn flush_unsaved_session_slot(slot: &Mutex<Option<SavedSession>>, path: &Path) {
    let pending = slot.lock().ok().and_then(|mut guard| guard.take());
    if let Some(session) = pending
        && !session.all_windows().is_empty()
        && let Err(err) = session.save_to_file(path)
    {
        warn!(%err, path = %path.display(), "Failed to flush session on shutdown");
    }
}

fn flush_unsaved_favicons_slot(slot: &Mutex<Option<FaviconCache>>, path: &Path) {
    let pending = slot.lock().ok().and_then(|mut guard| guard.take());
    if let Some(cache) = pending
        && let Err(err) = cache.save_to_file(path)
    {
        warn!(%err, path = %path.display(), "Failed to flush favicon cache on shutdown");
    }
}

fn flush_shared_history_slot(slot: &Mutex<SharedHistoryStore>, path: &Path) {
    if let Ok(mut guard) = slot.lock() {
        guard.flush_if_due(path, Instant::now(), true);
    }
}

fn next_top_edge_state(
    currently_near_top: bool,
    sample: TopEdgePointerSample,
    expanded_chrome_bottom_y: f32,
    menu_popup_open: bool,
) -> bool {
    if currently_near_top && menu_popup_open {
        return true;
    }
    if !currently_near_top {
        return match sample {
            TopEdgePointerSample::WindowMove { x, y, client_width } => {
                (0.0..client_width.max(1.0)).contains(&x) && (0.0..=TOP_EDGE_REVEAL_Y).contains(&y)
            }
            TopEdgePointerSample::LeavePoll { .. } => false,
        };
    }
    let (x, y, client_width) = match sample {
        TopEdgePointerSample::WindowMove { x, y, client_width }
        | TopEdgePointerSample::LeavePoll { x, y, client_width } => (x, y, client_width),
    };
    let keep_bottom = expanded_chrome_bottom_y.max(TOP_EDGE_REVEAL_Y);
    (0.0..client_width.max(1.0)).contains(&x) && (-TOP_EDGE_KEEP_SLOP_Y..=keep_bottom).contains(&y)
}

const CONTENT_FULLSCREEN_EXIT_TIMEOUT: Duration = Duration::from_millis(180);
const WINDOW_VIEWPORT_TRANSITION_TIMEOUT: Duration = Duration::from_millis(500);

#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct FullscreenState {
    browser_fullscreen: bool,
    content_tabs: HashSet<TabId>,
    pending_content_exits: HashMap<TabId, Instant>,
}

impl FullscreenState {
    fn is_tab_content_fullscreen(&self, tab_id: Option<TabId>) -> bool {
        tab_id.is_some_and(|id| self.content_tabs.contains(&id))
    }

    fn is_active(&self, active_web_tab: Option<TabId>) -> bool {
        self.browser_fullscreen || self.is_tab_content_fullscreen(active_web_tab)
    }

    fn on_content_fullscreen_changed(
        &mut self,
        tab_id: TabId,
        fullscreen: bool,
        active_web_tab: Option<TabId>,
    ) -> Option<(TabId, bool)> {
        if !fullscreen {
            self.content_tabs.remove(&tab_id);
            self.pending_content_exits.remove(&tab_id);
            return None;
        }
        if active_web_tab != Some(tab_id) {
            self.content_tabs.remove(&tab_id);
            self.pending_content_exits.remove(&tab_id);
            return Some((tab_id, false));
        }
        self.pending_content_exits.remove(&tab_id);
        self.content_tabs.insert(tab_id);
        None
    }

    fn request_exit_content_fullscreen(
        &mut self,
        tab_id: TabId,
        active_web_tab: Option<TabId>,
        now: Instant,
    ) -> (TabId, bool) {
        let is_active_tab = active_web_tab == Some(tab_id);
        let will_cause_resize = !self.browser_fullscreen && is_active_tab;
        if is_active_tab && self.content_tabs.contains(&tab_id) {
            self.pending_content_exits
                .entry(tab_id)
                .or_insert(now + CONTENT_FULLSCREEN_EXIT_TIMEOUT);
        } else {
            self.content_tabs.remove(&tab_id);
            self.pending_content_exits.remove(&tab_id);
        }
        (tab_id, will_cause_resize)
    }

    fn toggle_f11(&mut self, active_web_tab: Option<TabId>, now: Instant) -> Vec<(TabId, bool)> {
        if self.is_tab_content_fullscreen(active_web_tab) {
            let was_browser_fs = self.browser_fullscreen;
            self.browser_fullscreen = false;
            let already_pending =
                active_web_tab.is_some_and(|id| self.pending_content_exits.contains_key(&id));
            if already_pending && !was_browser_fs {
                self.pending_content_exits.clear();
                let mut exits: Vec<(TabId, bool)> =
                    self.content_tabs.drain().map(|id| (id, true)).collect();
                exits.sort_by_key(|(id, _)| id.0);
                return exits;
            }
            let mut exits: Vec<(TabId, bool)> = self
                .content_tabs
                .iter()
                .copied()
                .map(|id| (id, true))
                .collect();
            for &(id, _) in &exits {
                if Some(id) == active_web_tab {
                    self.pending_content_exits
                        .insert(id, now + CONTENT_FULLSCREEN_EXIT_TIMEOUT);
                } else {
                    self.content_tabs.remove(&id);
                    self.pending_content_exits.remove(&id);
                }
            }
            exits.sort_by_key(|(id, _)| id.0);
            return exits;
        }
        self.browser_fullscreen = !self.browser_fullscreen;
        Vec::new()
    }

    fn expire_pending_exits(&mut self, now: Instant) -> bool {
        if self.pending_content_exits.is_empty() {
            return false;
        }
        let expired: Vec<TabId> = self
            .pending_content_exits
            .iter()
            .filter_map(|(&id, &deadline)| (now >= deadline).then_some(id))
            .collect();
        if expired.is_empty() {
            return false;
        }
        for id in expired {
            self.pending_content_exits.remove(&id);
            self.content_tabs.remove(&id);
        }
        true
    }

    fn forget_tab(&mut self, tab_id: TabId) {
        self.content_tabs.remove(&tab_id);
        self.pending_content_exits.remove(&tab_id);
    }

    fn exit_all_for_ui_reveal(&mut self) -> Vec<(TabId, bool)> {
        self.browser_fullscreen = false;
        self.pending_content_exits.clear();
        let mut exits: Vec<(TabId, bool)> =
            self.content_tabs.drain().map(|id| (id, true)).collect();
        exits.sort_by_key(|(id, _)| id.0);
        exits
    }

    fn reconcile_active_web_tab(&mut self, active_web_tab: Option<TabId>) -> Vec<(TabId, bool)> {
        let stale: Vec<TabId> = self
            .content_tabs
            .iter()
            .copied()
            .filter(|&id| Some(id) != active_web_tab)
            .collect();
        if stale.is_empty() {
            return Vec::new();
        }
        let will_cause_resize = !self.browser_fullscreen;
        let mut exits = Vec::with_capacity(stale.len());
        for id in stale {
            self.content_tabs.remove(&id);
            self.pending_content_exits.remove(&id);
            exits.push((id, will_cause_resize));
        }
        exits.sort_by_key(|(id, _)| id.0);
        exits
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct ViewportTransitionGuard {
    saved_window_size: Option<(u32, u32)>,
    saved_windowed_viewport: Option<ViewportRect>,
    awaiting_window_size: Option<((u32, u32), Instant)>,
}

impl ViewportTransitionGuard {
    fn begin_enter_fullscreen(
        &mut self,
        current_window_size: (u32, u32),
        current_viewport: ViewportRect,
        monitor_size: (u32, u32),
        now: Instant,
    ) -> Option<ViewportRect> {
        if current_window_size.0 > 0 && current_window_size.1 > 0 {
            self.saved_window_size = Some(current_window_size);
        }
        if current_viewport.width > 0 && current_viewport.height > 0 {
            self.saved_windowed_viewport = Some(current_viewport);
        }
        if monitor_size.0 == 0 || monitor_size.1 == 0 {
            self.awaiting_window_size = None;
            return None;
        }
        if current_window_size != monitor_size {
            self.awaiting_window_size =
                Some((monitor_size, now + WINDOW_VIEWPORT_TRANSITION_TIMEOUT));
        } else {
            self.awaiting_window_size = None;
        }
        Some(ViewportRect {
            x: 0,
            y: 0,
            width: monitor_size.0,
            height: monitor_size.1,
        })
    }

    fn begin_exit_fullscreen(
        &mut self,
        current_window_size: (u32, u32),
        now: Instant,
    ) -> Option<ViewportRect> {
        let restored_vp = self.saved_windowed_viewport.take();
        if let Some(target_win) = self.saved_window_size.take()
            && target_win != current_window_size
        {
            self.awaiting_window_size =
                Some((target_win, now + WINDOW_VIEWPORT_TRANSITION_TIMEOUT));
        } else {
            self.awaiting_window_size = None;
        }
        restored_vp
    }

    fn filter_canvas_viewport(
        &mut self,
        window_size: (u32, u32),
        candidate: ViewportRect,
        now: Instant,
    ) -> Option<ViewportRect> {
        if let Some((expected_win, deadline)) = self.awaiting_window_size {
            if window_size == expected_win || now >= deadline {
                self.awaiting_window_size = None;
            } else {
                return None;
            }
        }
        Some(candidate)
    }
}

fn window_physical_size(window: &Window) -> (u32, u32) {
    let scale = window.scale_factor();
    let vp = window.viewport_size();
    (
        (f32::from(vp.width) * scale).max(1.0).round() as u32,
        (f32::from(vp.height) * scale).max(1.0).round() as u32,
    )
}

fn window_monitor_physical_size(window: &Window, cx: &App) -> Option<(u32, u32)> {
    let display = window.display(cx)?;
    let scale = window.scale_factor();
    let bounds = display.bounds();
    let w = (f32::from(bounds.size.width) * scale).round() as u32;
    let h = (f32::from(bounds.size.height) * scale).round() as u32;
    (w > 0 && h > 0).then_some((w, h))
}

async fn wait_for_next_pump_turn(
    signal: &PumpWakeSignal,
    executor: &gpui::BackgroundExecutor,
    max_interval: Duration,
) {
    let mut parked_once = false;
    let mut active_timer: Option<(Instant, gpui::Task<()>)> = None;
    std::future::poll_fn(|task_cx| {
        let now = Instant::now();
        if !parked_once && signal.has_immediate_work(now) {
            // Yield once behind any foreground tasks queued during `on_tick` (such as
            // `window.toggle_fullscreen()`), so parent `SetWindowPos` runs right before
            // `engine.tick()` resizes the child CEF HWND in the very same frame batch.
            parked_once = true;
            task_cx.waker().wake_by_ref();
            return std::task::Poll::Pending;
        }
        parked_once = true;
        let Some(wait) = signal.poll_next_turn(now, max_interval, Some(task_cx.waker())) else {
            return std::task::Poll::Ready(());
        };
        let desired_deadline = now + wait;
        let needs_new_timer = match &active_timer {
            None => true,
            Some((timer_deadline, _)) => {
                timer_deadline.saturating_duration_since(desired_deadline)
                    > Duration::from_micros(250)
            }
        };
        if needs_new_timer {
            active_timer = Some((desired_deadline, executor.timer(wait)));
        }
        if let Some((_, ref mut timer_task)) = active_timer
            && std::pin::Pin::new(timer_task).poll(task_cx).is_ready()
        {
            return std::task::Poll::Ready(());
        }
        std::task::Poll::Pending
    })
    .await;
}

#[derive(Debug, Clone, Copy)]
struct SavedWin32Placement {
    style: isize,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

fn is_background_test_mode() -> bool {
    matches!(
        std::env::var("VETRA_TEST_BACKGROUND").as_deref(),
        Ok("1" | "true" | "TRUE" | "yes")
    )
}

fn is_persist_window_test_mode() -> bool {
    matches!(
        std::env::var("VETRA_TEST_PERSIST_WINDOW").as_deref(),
        Ok("1" | "true" | "TRUE" | "yes")
    )
}

fn should_persist_window_bounds() -> bool {
    !is_background_test_mode() || is_persist_window_test_mode()
}

const DEFAULT_WINDOW_X: f32 = 120.0;
const DEFAULT_WINDOW_Y: f32 = 80.0;
const DEFAULT_WINDOW_WIDTH: f32 = 1280.0;
const DEFAULT_WINDOW_HEIGHT: f32 = 820.0;
const MIN_SAVED_WINDOW_WIDTH: f32 = 320.0;
const MIN_SAVED_WINDOW_HEIGHT: f32 = 240.0;
const TITLEBAR_VISIBLE_FLOOR_PX: f32 = 48.0;
const DISPLAY_CENTER_MARGIN_PX: f32 = 2.0;

#[derive(Clone)]
struct DisplayLayoutSnapshot {
    display_id: gpui::DisplayId,
    uuid: Option<String>,
    bounds: Bounds<Pixels>,
    visible_bounds: Bounds<Pixels>,
    is_primary: bool,
}

#[derive(Clone, Copy, PartialEq)]
struct ResolvedInitialWindow {
    window_bounds: WindowBounds,
    display_id: Option<gpui::DisplayId>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum SampledWindowState {
    Minimized {
        restore_to_maximized: bool,
        restore_bounds: Option<(f32, f32, f32, f32)>,
    },
    Fullscreen,
    Maximized {
        restore_bounds: (f32, f32, f32, f32),
    },
    Windowed {
        bounds: (f32, f32, f32, f32),
    },
}

fn wrap_window_bounds(rect: Bounds<Pixels>, maximized: bool) -> WindowBounds {
    if maximized {
        WindowBounds::Maximized(rect)
    } else {
        WindowBounds::Windowed(rect)
    }
}

fn resolve_initial_window_placement(
    saved: Option<&SavedWindowPlacement>,
    displays: &[DisplayLayoutSnapshot],
    workspace_coords: bool,
) -> ResolvedInitialWindow {
    let Some(win) = saved else {
        return ResolvedInitialWindow {
            window_bounds: WindowBounds::Windowed(bounds(
                point(px(DEFAULT_WINDOW_X), px(DEFAULT_WINDOW_Y)),
                size(px(DEFAULT_WINDOW_WIDTH), px(DEFAULT_WINDOW_HEIGHT)),
            )),
            display_id: None,
        };
    };

    if displays.is_empty() {
        let w = win.width.max(MIN_SAVED_WINDOW_WIDTH);
        let h = win.height.max(MIN_SAVED_WINDOW_HEIGHT);
        return ResolvedInitialWindow {
            window_bounds: wrap_window_bounds(
                bounds(point(px(win.x), px(win.y)), size(px(w), px(h))),
                win.maximized,
            ),
            display_id: None,
        };
    }

    let saved_cx = win.x + win.width * 0.5;
    let saved_cy = win.y + win.height * 0.5;
    let matched_by_uuid = win
        .display_uuid
        .as_deref()
        .and_then(|uuid| displays.iter().find(|d| d.uuid.as_deref() == Some(uuid)));
    let matched_by_center = matched_by_uuid.or_else(|| {
        displays.iter().find(|d| {
            let left = d.bounds.origin.x.as_f32();
            let top = d.bounds.origin.y.as_f32();
            let right = left + d.bounds.size.width.as_f32();
            let bottom = top + d.bounds.size.height.as_f32();
            (left..right).contains(&saved_cx) && (top..bottom).contains(&saved_cy)
        })
    });
    let matched_same_display = matched_by_center.is_some();
    let target = matched_by_center
        .or_else(|| displays.iter().find(|d| d.is_primary))
        .unwrap_or(&displays[0]);

    let mon_left = target.bounds.origin.x.as_f32();
    let mon_top = target.bounds.origin.y.as_f32();
    let mon_w = target.bounds.size.width.as_f32().max(1.0);
    let mon_h = target.bounds.size.height.as_f32().max(1.0);

    // On Windows, `GetWindowPlacement` / `SetWindowPlacement` express `rcNormalPosition` in
    // workspace coordinates (where `bounds.origin` maps to the top-left of `rcWork`), while
    // usable dimensions come from `visible_bounds.size`.
    let work_origin = if workspace_coords {
        target.bounds.origin
    } else {
        target.visible_bounds.origin
    };
    let work_left = work_origin.x.as_f32();
    let work_top = work_origin.y.as_f32();
    let work_w = target.visible_bounds.size.width.as_f32().max(1.0);
    let work_h = target.visible_bounds.size.height.as_f32().max(1.0);

    let min_w = MIN_SAVED_WINDOW_WIDTH.min(work_w);
    let min_h = MIN_SAVED_WINDOW_HEIGHT.min(work_h);
    let w = win.width.clamp(min_w, work_w);
    let h = win.height.clamp(min_h, work_h);

    let clamp_into_work = |raw_x: f32, raw_y: f32| -> (f32, f32) {
        let max_x = (work_left + work_w - w).max(work_left);
        let max_y = (work_top + work_h - h).max(work_top);
        (raw_x.clamp(work_left, max_x), raw_y.clamp(work_top, max_y))
    };

    let (x, y) = if !matched_same_display {
        clamp_into_work(win.x, win.y)
    } else {
        let max_titlebar_y = (work_top + work_h - TITLEBAR_VISIBLE_FLOOR_PX).max(work_top);
        let candidate_x = win.x;
        let candidate_y = win.y.clamp(work_top, max_titlebar_y);
        let center_x = candidate_x + w * 0.5;
        let center_y = candidate_y + h * 0.5;
        let margin_x = DISPLAY_CENTER_MARGIN_PX.min(mon_w * 0.25);
        let margin_y = DISPLAY_CENTER_MARGIN_PX.min(mon_h * 0.25);
        let center_in_monitor = center_x >= mon_left + margin_x
            && center_x <= mon_left + mon_w - margin_x
            && center_y >= mon_top + margin_y
            && center_y <= mon_top + mon_h - margin_y;
        if center_in_monitor {
            (candidate_x, candidate_y)
        } else {
            clamp_into_work(candidate_x, candidate_y)
        }
    };

    ResolvedInitialWindow {
        window_bounds: wrap_window_bounds(
            bounds(point(px(x), px(y)), size(px(w), px(h))),
            win.maximized,
        ),
        display_id: Some(target.display_id),
    }
}

fn collect_display_snapshots(cx: &App) -> Vec<DisplayLayoutSnapshot> {
    let primary_id = cx.primary_display().map(|d| d.id());
    cx.displays()
        .into_iter()
        .map(|d| {
            let id = d.id();
            DisplayLayoutSnapshot {
                display_id: id,
                uuid: d.uuid().ok().map(|u| u.to_string()),
                bounds: d.bounds(),
                visible_bounds: d.visible_bounds(),
                is_primary: primary_id == Some(id),
            }
        })
        .collect()
}

fn resolve_initial_window_for_app(
    saved: Option<&SavedWindowPlacement>,
    cx: &App,
) -> ResolvedInitialWindow {
    let snapshots = collect_display_snapshots(cx);
    resolve_initial_window_placement(saved, &snapshots, cfg!(target_os = "windows"))
}

fn next_tracked_window_placement(
    previous: Option<&SavedWindowPlacement>,
    sampled: SampledWindowState,
    display_uuid: Option<String>,
) -> Option<SavedWindowPlacement> {
    let fallback_uuid = || {
        display_uuid
            .clone()
            .or_else(|| previous.and_then(|p| p.display_uuid.clone()))
    };
    match sampled {
        SampledWindowState::Fullscreen => previous.cloned(),
        SampledWindowState::Minimized {
            restore_to_maximized,
            restore_bounds,
        } => {
            if let Some(prev) = previous {
                let mut kept = prev.clone();
                kept.maximized = restore_to_maximized;
                Some(kept)
            } else if let Some((x, y, w, h)) = restore_bounds {
                SavedWindowPlacement::new(x, y, w, h, restore_to_maximized, fallback_uuid())
            } else {
                None
            }
        }
        SampledWindowState::Maximized {
            restore_bounds: (x, y, w, h),
        } => SavedWindowPlacement::new(x, y, w, h, true, fallback_uuid())
            .or_else(|| previous.cloned()),
        SampledWindowState::Windowed {
            bounds: (x, y, w, h),
        } => {
            // Ignore Win32 minimized sentinel (-32000) or off-screen background tile coordinates.
            if x <= -30_000.0 || y <= -30_000.0 {
                return previous.cloned();
            }
            SavedWindowPlacement::new(x, y, w, h, false, fallback_uuid())
                .or_else(|| previous.cloned())
        }
    }
}

fn sample_window_placement_state(window: &Window, in_app_fullscreen: bool) -> SampledWindowState {
    if in_app_fullscreen || window.is_fullscreen() {
        return SampledWindowState::Fullscreen;
    }

    let wb = window.window_bounds();
    let b = wb.get_bounds();
    let rect_tuple = (
        b.origin.x.as_f32(),
        b.origin.y.as_f32(),
        b.size.width.as_f32(),
        b.size.height.as_f32(),
    );

    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetWindowPlacement, IsIconic, IsWindow, WINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED,
        };

        let hwnd_raw = raw_window_hwnd_usize(window);
        if hwnd_raw != 0 {
            let hwnd = hwnd_raw as HWND;
            unsafe {
                if IsWindow(hwnd) != 0 && IsIconic(hwnd) != 0 {
                    let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
                    wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
                    let restore_to_maximized = GetWindowPlacement(hwnd, &mut wp) != 0
                        && (wp.flags & WPF_RESTORETOMAXIMIZED) != 0;
                    let restore_bounds =
                        (rect_tuple.2 > 0.0 && rect_tuple.3 > 0.0).then_some(rect_tuple);
                    return SampledWindowState::Minimized {
                        restore_to_maximized,
                        restore_bounds,
                    };
                }
            }
        }
    }

    match wb {
        WindowBounds::Fullscreen(_) => SampledWindowState::Fullscreen,
        WindowBounds::Maximized(_) => SampledWindowState::Maximized {
            restore_bounds: rect_tuple,
        },
        WindowBounds::Windowed(_) => SampledWindowState::Windowed { bounds: rect_tuple },
    }
}

#[cfg(target_os = "windows")]
fn notify_windows_taskbar_fullscreen(hwnd: windows_sys::Win32::Foundation::HWND, fullscreen: bool) {
    use windows_sys::Win32::Foundation::{BOOL, HWND};
    use windows_sys::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows_sys::core::{GUID, HRESULT};

    #[repr(C)]
    struct ITaskbarList2 {
        lp_vtbl: *const ITaskbarList2Vtbl,
    }

    #[repr(C)]
    struct ITaskbarList2Vtbl {
        query_interface: unsafe extern "system" fn(
            *mut ITaskbarList2,
            *const GUID,
            *mut *mut core::ffi::c_void,
        ) -> HRESULT,
        add_ref: unsafe extern "system" fn(*mut ITaskbarList2) -> u32,
        release: unsafe extern "system" fn(*mut ITaskbarList2) -> u32,
        hr_init: unsafe extern "system" fn(*mut ITaskbarList2) -> HRESULT,
        add_tab: unsafe extern "system" fn(*mut ITaskbarList2, HWND) -> HRESULT,
        delete_tab: unsafe extern "system" fn(*mut ITaskbarList2, HWND) -> HRESULT,
        activate_tab: unsafe extern "system" fn(*mut ITaskbarList2, HWND) -> HRESULT,
        set_active_alt: unsafe extern "system" fn(*mut ITaskbarList2, HWND) -> HRESULT,
        mark_fullscreen_window:
            unsafe extern "system" fn(*mut ITaskbarList2, HWND, BOOL) -> HRESULT,
    }

    const CLSID_TASKBAR_LIST: GUID = GUID {
        data1: 0x56FD_F344,
        data2: 0xFD6D,
        data3: 0x11D0,
        data4: [0x95, 0x8A, 0x00, 0x60, 0x97, 0xC9, 0xA0, 0x90],
    };
    const IID_ITASKBAR_LIST2: GUID = GUID {
        data1: 0x602D_4995,
        data2: 0xB13A,
        data3: 0x429B,
        data4: [0xA6, 0x6E, 0x19, 0x35, 0xE4, 0x4F, 0x43, 0x17],
    };

    struct CachedTaskbarList(*mut ITaskbarList2);

    impl Drop for CachedTaskbarList {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let vtbl = (*self.0).lp_vtbl;
                    if !vtbl.is_null() {
                        let _ = ((*vtbl).release)(self.0);
                    }
                }
            }
        }
    }

    thread_local! {
        static TASKBAR_LIST: Cell<Option<*mut ITaskbarList2>> = const { Cell::new(None) };
        static TASKBAR_LIST_GUARD: RefCell<Option<CachedTaskbarList>> = const { RefCell::new(None) };
    }

    TASKBAR_LIST.with(|slot| unsafe {
        let taskbar = match slot.get() {
            Some(existing) if !existing.is_null() => existing,
            _ => {
                let mut raw_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
                let hr = CoCreateInstance(
                    &CLSID_TASKBAR_LIST,
                    std::ptr::null_mut(),
                    CLSCTX_INPROC_SERVER,
                    &IID_ITASKBAR_LIST2,
                    &mut raw_ptr,
                );
                if hr < 0 || raw_ptr.is_null() {
                    return;
                }
                let created = raw_ptr.cast::<ITaskbarList2>();
                let vtbl = (*created).lp_vtbl;
                if vtbl.is_null() || ((*vtbl).hr_init)(created) < 0 {
                    if !vtbl.is_null() {
                        let _ = ((*vtbl).release)(created);
                    }
                    return;
                }
                slot.set(Some(created));
                TASKBAR_LIST_GUARD.with(|guard| {
                    *guard.borrow_mut() = Some(CachedTaskbarList(created));
                });
                created
            }
        };
        let vtbl = (*taskbar).lp_vtbl;
        if !vtbl.is_null() {
            let _ = ((*vtbl).mark_fullscreen_window)(taskbar, hwnd, i32::from(fullscreen));
        }
    });
}

fn finalize_win32_fullscreen_transition(hwnd_raw: usize, fullscreen: bool, notify_taskbar: bool) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HWND, RECT};
        use windows_sys::Win32::Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GWL_STYLE, GetClientRect, GetWindowLongPtrW, HWND_TOP, IsWindow, SWP_FRAMECHANGED,
            SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos,
            WS_MAXIMIZE,
        };

        if hwnd_raw == 0 {
            return;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 {
                return;
            }
            if fullscreen {
                // `gpui_platform_windows::toggle_fullscreen` keeps `WS_MAXIMIZE` set if the
                // window was maximized beforehand; clear it while fullscreen so Windows Shell
                // treats the window as a true full-monitor surface rather than a maximized frame.
                let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
                if (style & (WS_MAXIMIZE as isize)) != 0 {
                    let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, style & !(WS_MAXIMIZE as isize));
                    let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                    let mut info: MONITORINFO = std::mem::zeroed();
                    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                    if GetMonitorInfoW(monitor, &mut info) != 0 {
                        let rc = info.rcMonitor;
                        let monitor_w = rc.right - rc.left;
                        let monitor_h = rc.bottom - rc.top;
                        let mut client_rc = RECT {
                            left: 0,
                            top: 0,
                            right: 0,
                            bottom: 0,
                        };
                        let already_sized = GetClientRect(hwnd, &mut client_rc) != 0
                            && (client_rc.right - client_rc.left) == monitor_w
                            && (client_rc.bottom - client_rc.top) == monitor_h;
                        let flags = if already_sized {
                            SWP_FRAMECHANGED
                                | SWP_NOACTIVATE
                                | SWP_NOZORDER
                                | SWP_NOMOVE
                                | SWP_NOSIZE
                        } else {
                            SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOZORDER
                        };
                        let _ = SetWindowPos(
                            hwnd, HWND_TOP, rc.left, rc.top, monitor_w, monitor_h, flags,
                        );
                    }
                }
            }
            if notify_taskbar {
                notify_windows_taskbar_fullscreen(hwnd, fullscreen);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (hwnd_raw, fullscreen);
    }
}

fn apply_background_test_window_fullscreen(
    hwnd_raw: usize,
    fullscreen: bool,
    saved_slot: &Mutex<Option<SavedWin32Placement>>,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HWND, RECT};
        use windows_sys::Win32::Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromWindow,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GWL_STYLE, GetWindowLongPtrW, GetWindowRect, HWND_BOTTOM, IsWindow, SWP_FRAMECHANGED,
            SWP_NOACTIVATE, SWP_SHOWWINDOW, SetWindowLongPtrW, SetWindowPos, WS_CAPTION,
            WS_MAXIMIZE, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_SYSMENU, WS_THICKFRAME,
        };

        if hwnd_raw == 0 {
            return;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 {
                return;
            }
            if fullscreen {
                let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
                let mut rc = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                if GetWindowRect(hwnd, &mut rc) != 0 {
                    saved_slot
                        .lock()
                        .expect("background test fullscreen placement lock")
                        .get_or_insert(SavedWin32Placement {
                            style,
                            x: rc.left,
                            y: rc.top,
                            width: rc.right - rc.left,
                            height: rc.bottom - rc.top,
                        });
                }
                let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
                let mut info: MONITORINFO = std::mem::zeroed();
                info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                if GetMonitorInfoW(monitor, &mut info) != 0 {
                    let monitor_w = info.rcMonitor.right - info.rcMonitor.left;
                    let monitor_h = info.rcMonitor.bottom - info.rcMonitor.top;
                    let strip_mask = (WS_CAPTION
                        | WS_THICKFRAME
                        | WS_SYSMENU
                        | WS_MINIMIZEBOX
                        | WS_MAXIMIZEBOX
                        | WS_MAXIMIZE) as isize;
                    let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, style & !strip_mask);
                    let _ = SetWindowPos(
                        hwnd,
                        HWND_BOTTOM,
                        rc.left,
                        rc.top,
                        monitor_w,
                        monitor_h,
                        SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
                    );
                }
            } else if let Some(saved) = saved_slot
                .lock()
                .expect("background test fullscreen placement lock")
                .take()
            {
                let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, saved.style);
                let _ = SetWindowPos(
                    hwnd,
                    HWND_BOTTOM,
                    saved.x,
                    saved.y,
                    saved.width,
                    saved.height,
                    SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
                );
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (hwnd_raw, fullscreen, saved_slot);
    }
}

fn show_window_in_background_test_mode(hwnd_raw: usize) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GetWindowLongPtrW, HWND_BOTTOM, IsWindow, SWP_FRAMECHANGED,
            SWP_NOACTIVATE, SWP_SHOWWINDOW, SetWindowLongPtrW, SetWindowPos, WS_EX_APPWINDOW,
            WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        };

        if hwnd_raw == 0 {
            return;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 {
                return;
            }
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let new_ex_style = (ex_style & !(WS_EX_APPWINDOW as isize))
                | (WS_EX_TOOLWINDOW as isize)
                | (WS_EX_NOACTIVATE as isize);
            let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex_style);
            let slot = ((std::process::id() / 4) % 64) as i32;
            let tile_x = -31_000 + (slot % 8) * 2_800;
            let tile_y = -31_000 + (slot / 8) * 1_700;
            let _ = SetWindowPos(
                hwnd,
                HWND_BOTTOM,
                tile_x,
                tile_y,
                1280,
                820,
                SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
            );
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = hwnd_raw;
    }
}

fn align_popup_hwnd_origin_for_cursor(
    cursor_x: i32,
    cursor_y: i32,
    win_w: i32,
    win_h: i32,
    area_left: i32,
    area_top: i32,
    area_right: i32,
    area_bottom: i32,
    offset_px: i32,
) -> (i32, i32) {
    let margin = offset_px.max(4);
    let x = if cursor_x + offset_px + win_w > area_right - margin {
        (cursor_x - offset_px - win_w).max(area_left + margin)
    } else {
        (cursor_x + offset_px).max(area_left + margin)
    };
    let y = if cursor_y + offset_px + win_h > area_bottom - margin {
        (cursor_y - offset_px - win_h).max(area_top + margin)
    } else {
        (cursor_y + offset_px).max(area_top + margin)
    };
    (x, y)
}

fn capture_cursor_screen_pos() -> Option<(i32, i32)> {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::POINT;
        use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

        let mut pt = POINT { x: 0, y: 0 };
        if unsafe { GetCursorPos(&mut pt) } != 0 {
            return Some((pt.x, pt.y));
        }
        None
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

fn client_point_to_screen_px(
    hwnd_raw: usize,
    x_logical: f32,
    y_logical: f32,
    scale_factor: f32,
) -> Option<(i32, i32)> {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HWND, POINT};
        use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
        use windows_sys::Win32::UI::WindowsAndMessaging::IsWindow;

        if hwnd_raw == 0 {
            return None;
        }
        let hwnd = hwnd_raw as HWND;
        let s = if scale_factor.is_finite() && scale_factor > 0.01 {
            scale_factor
        } else {
            1.0
        };
        let mut pt = POINT {
            x: (x_logical * s).round() as i32,
            y: (y_logical * s).round() as i32,
        };
        unsafe {
            if IsWindow(hwnd) == 0 || ClientToScreen(hwnd, &mut pt) == 0 {
                return None;
            }
        }
        Some((pt.x, pt.y))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (hwnd_raw, x_logical, y_logical, scale_factor);
        None
    }
}

fn is_point_inside_hwnd_rect(hwnd_raw: usize, x: i32, y: i32) -> bool {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HWND, RECT};
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsWindow};

        if hwnd_raw == 0 {
            return false;
        }
        let hwnd = hwnd_raw as HWND;
        let mut wr = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe {
            if IsWindow(hwnd) == 0 || GetWindowRect(hwnd, &mut wr) == 0 {
                return false;
            }
        }
        x >= wr.left && x < wr.right && y >= wr.top && y < wr.bottom
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (hwnd_raw, x, y);
        false
    }
}

fn screen_point_to_client_logical(
    hwnd_raw: usize,
    screen_x: i32,
    screen_y: i32,
    scale_factor: f32,
) -> Option<(f32, f32)> {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HWND, POINT};
        use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
        use windows_sys::Win32::UI::WindowsAndMessaging::IsWindow;

        if hwnd_raw == 0 {
            return None;
        }
        let hwnd = hwnd_raw as HWND;
        let s = if scale_factor.is_finite() && scale_factor > 0.01 {
            scale_factor
        } else {
            1.0
        };
        let mut pt = POINT {
            x: screen_x,
            y: screen_y,
        };
        unsafe {
            if IsWindow(hwnd) == 0 || ScreenToClient(hwnd, &mut pt) == 0 {
                return None;
            }
        }
        Some((pt.x as f32 / s, pt.y as f32 / s))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (hwnd_raw, screen_x, screen_y, scale_factor);
        None
    }
}

fn left_mouse_button_down() -> bool {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
        unsafe { (GetAsyncKeyState(VK_LBUTTON as i32) as u16 & 0x8000) != 0 }
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

fn any_mouse_button_down() -> bool {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
            GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON,
        };

        unsafe {
            (GetAsyncKeyState(VK_LBUTTON as i32) as u16 & 0x8000) != 0
                || (GetAsyncKeyState(VK_RBUTTON as i32) as u16 & 0x8000) != 0
                || (GetAsyncKeyState(VK_MBUTTON as i32) as u16 & 0x8000) != 0
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// Converts a `WindowKind::PopUp` window created by `gpui_platform_windows 0.3` (which uses
/// `WS_OVERLAPPED` and leaves an invisible 16x39px non-client frame) into a true frameless
/// `WS_POPUP` menu with `WS_EX_NOACTIVATE` + `MA_NOACTIVATE`, placed 1:1 at device-pixel bounds.
#[allow(clippy::too_many_arguments)]
fn configure_frameless_popup_menu_hwnd(
    hwnd_raw: usize,
    target_x_px: i32,
    target_y_px: i32,
    width_logical: f32,
    height_logical: f32,
    scale_factor: f32,
    background_test: bool,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GWL_STYLE, GetWindowLongPtrW, HWND_BOTTOM, HWND_TOPMOST, IsWindow,
            SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetWindowLongPtrW, SetWindowPos,
            WS_BORDER, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
            WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
        };

        if hwnd_raw == 0 {
            return;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 {
                return;
            }
            let frame_bits = (WS_CAPTION
                | WS_THICKFRAME
                | WS_BORDER
                | WS_SYSMENU
                | WS_MINIMIZEBOX
                | WS_MAXIMIZEBOX) as isize;
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let new_style = (style & !frame_bits) | (WS_POPUP as isize);
            if new_style != style {
                let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, new_style);
            }

            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let new_ex_style = (ex_style & !(WS_EX_APPWINDOW as isize))
                | (WS_EX_TOOLWINDOW as isize)
                | (WS_EX_NOACTIVATE as isize);
            if new_ex_style != ex_style {
                let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex_style);
            }
            ensure_noactivate_popup_hwnd(hwnd);

            let s = if scale_factor.is_finite() && scale_factor > 0.01 {
                scale_factor
            } else {
                1.0
            };
            let w_px = (width_logical * s).round().max(1.0) as i32;
            let h_px = (height_logical * s).round().max(1.0) as i32;
            let (pos_x, pos_y, z_order) = if background_test {
                (-30_500, -30_500, HWND_BOTTOM)
            } else {
                (target_x_px, target_y_px, HWND_TOPMOST)
            };
            let _ = SetWindowPos(
                hwnd,
                z_order,
                pos_x,
                pos_y,
                w_px,
                h_px,
                SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
            );
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (
        hwnd_raw,
        target_x_px,
        target_y_px,
        width_logical,
        height_logical,
        scale_factor,
        background_test,
    );
}

/// Configures a frameless `WS_POPUP` floating tool window owned by `owner_hwnd_raw`
/// so it stays above the browser window and its CEF child `HWND`s without using
/// `HWND_TOPMOST` (so switching to another application cleanly covers it).
#[allow(clippy::too_many_arguments)]
fn configure_owned_floating_panel_hwnd(
    hwnd_raw: usize,
    owner_hwnd_raw: usize,
    target_x_px: i32,
    target_y_px: i32,
    width_logical: f32,
    height_logical: f32,
    scale_factor: f32,
    background_test: bool,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GWL_STYLE, GWLP_HWNDPARENT, GetWindowLongPtrW, HWND_BOTTOM,
            HWND_NOTOPMOST, HWND_TOP, IsWindow, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_SHOWWINDOW,
            SetWindowLongPtrW, SetWindowPos, WS_BORDER, WS_CAPTION, WS_EX_APPWINDOW,
            WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_MAXIMIZEBOX, WS_MINIMIZEBOX,
            WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
        };

        if hwnd_raw == 0 {
            return;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 {
                return;
            }
            let frame_bits = (WS_CAPTION
                | WS_THICKFRAME
                | WS_BORDER
                | WS_SYSMENU
                | WS_MINIMIZEBOX
                | WS_MAXIMIZEBOX) as isize;
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let new_style = (style & !frame_bits) | (WS_POPUP as isize);
            if new_style != style {
                let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, new_style);
            }

            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let new_ex_style = (ex_style & !(WS_EX_APPWINDOW as isize) & !(WS_EX_TOPMOST as isize))
                | (WS_EX_TOOLWINDOW as isize)
                | (WS_EX_NOACTIVATE as isize);
            if new_ex_style != ex_style {
                let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex_style);
            }
            if owner_hwnd_raw != 0 {
                let owner = owner_hwnd_raw as HWND;
                if IsWindow(owner) != 0 {
                    let current_owner = GetWindowLongPtrW(hwnd, GWLP_HWNDPARENT);
                    if current_owner != owner as isize {
                        let _ = SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, owner as isize);
                    }
                }
            }
            ensure_noactivate_popup_hwnd(hwnd);

            let s = if scale_factor.is_finite() && scale_factor > 0.01 {
                scale_factor
            } else {
                1.0
            };
            let w_px = (width_logical * s).round().max(1.0) as i32;
            let h_px = (height_logical * s).round().max(1.0) as i32;
            let (pos_x, pos_y, z_order) = if background_test {
                (-30_500, -30_500, HWND_BOTTOM)
            } else {
                (target_x_px, target_y_px, HWND_TOP)
            };
            if (ex_style & (WS_EX_TOPMOST as isize)) != 0 {
                let _ = SetWindowPos(
                    hwnd,
                    HWND_NOTOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE
                        | windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOMOVE
                        | windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOSIZE,
                );
            }
            let _ = SetWindowPos(
                hwnd,
                z_order,
                pos_x,
                pos_y,
                w_px,
                h_px,
                SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
            );
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (
        hwnd_raw,
        owner_hwnd_raw,
        target_x_px,
        target_y_px,
        width_logical,
        height_logical,
        scale_factor,
        background_test,
    );
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DimmingScrimInput {
    PassThrough,
    Block,
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn dimming_scrim_wndproc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::Graphics::Gdi::{
        BLACK_BRUSH, BeginPaint, EndPaint, FillRect, GetStockObject, PAINTSTRUCT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DefWindowProcW, MA_NOACTIVATE, WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_PAINT,
    };

    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            if !hdc.is_null() {
                let brush = unsafe { GetStockObject(BLACK_BRUSH) };
                unsafe {
                    FillRect(hdc, &ps.rcPaint, brush);
                    EndPaint(hwnd, &ps);
                }
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn ensure_dimming_scrim_hwnd(
    existing_raw: usize,
    owner_hwnd_raw: usize,
    input: DimmingScrimInput,
) -> usize {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::Graphics::Dwm::{
            DWMNCRP_DISABLED, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_NCRENDERING_POLICY,
            DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmSetWindowAttribute,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, IDC_ARROW, IsWindow, LoadCursorW, RegisterClassExW, WNDCLASSEXW,
            WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
        };

        unsafe {
            if existing_raw != 0 && IsWindow(existing_raw as HWND) != 0 {
                return existing_raw;
            }
            let owner = if owner_hwnd_raw != 0 && IsWindow(owner_hwnd_raw as HWND) != 0 {
                owner_hwnd_raw as HWND
            } else {
                std::ptr::null_mut()
            };
            let class_name: Vec<u16> = "VetraDimmingScrim\0".encode_utf16().collect();
            let arrow_cursor = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(dimming_scrim_wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: std::ptr::null_mut(),
                hIcon: std::ptr::null_mut(),
                hCursor: arrow_cursor,
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class_name.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            let _ = RegisterClassExW(&wc);
            let mut ex_style = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED;
            if input == DimmingScrimInput::PassThrough {
                ex_style |= WS_EX_TRANSPARENT;
            }
            let hwnd = CreateWindowExW(
                ex_style,
                class_name.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                -30_500,
                -30_500,
                1,
                1,
                owner,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return 0;
            }
            let corner_pref = DWMWCP_DONOTROUND as u32;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&raw const corner_pref).cast(),
                std::mem::size_of::<u32>() as u32,
            );
            let nc_policy = DWMNCRP_DISABLED as u32;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_NCRENDERING_POLICY as u32,
                (&raw const nc_policy).cast(),
                std::mem::size_of::<u32>() as u32,
            );
            let border_none = DWMWA_COLOR_NONE;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR as u32,
                (&raw const border_none).cast(),
                std::mem::size_of::<u32>() as u32,
            );
            hwnd as usize
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (existing_raw, owner_hwnd_raw, input);
        0
    }
}

fn destroy_dimming_scrim_hwnd(scrim_hwnd_raw: usize) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyWindow, IsWindow};
        if scrim_hwnd_raw == 0 {
            return;
        }
        let hwnd = scrim_hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 {
                let _ = DestroyWindow(hwnd);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = scrim_hwnd_raw;
}

const CUSTOMIZE_SCRIM_ALPHA: u8 = 128;
const MODAL_SCRIM_ALPHA: u8 = 148;

#[derive(Debug, Clone, Copy, PartialEq)]
struct ModalScrimGeometry {
    rect: fullscreen_anim::PhysicalRect,
    top_radius_px: f32,
    bottom_radius_px: f32,
}

fn compute_customize_scrim_geometry(
    full_geom: ModalScrimGeometry,
    chrome_bottom_screen_y: i32,
) -> ModalScrimGeometry {
    let bottom = full_geom.rect.top + full_geom.rect.height;
    let max_top = (bottom - 1).max(full_geom.rect.top);
    let top = chrome_bottom_screen_y.clamp(full_geom.rect.top, max_top);
    let height = (bottom - top).max(1);
    ModalScrimGeometry {
        rect: fullscreen_anim::PhysicalRect {
            left: full_geom.rect.left,
            top,
            width: full_geom.rect.width.max(1),
            height,
        },
        top_radius_px: 0.0,
        bottom_radius_px: full_geom.bottom_radius_px,
    }
}

fn compute_modal_scrim_geometry(
    client_rect: fullscreen_anim::PhysicalRect,
    extended_frame_rect: Option<fullscreen_anim::PhysicalRect>,
    scale_factor: f32,
    system_window_frame: bool,
    is_maximized: bool,
    is_fullscreen: bool,
) -> ModalScrimGeometry {
    let s = if scale_factor.is_finite() && scale_factor > 0.01 {
        scale_factor
    } else {
        1.0
    };
    if is_maximized || is_fullscreen {
        return ModalScrimGeometry {
            rect: client_rect,
            top_radius_px: 0.0,
            bottom_radius_px: 0.0,
        };
    }

    let outer_radius = 8.0 * s;
    if let Some(ext) = extended_frame_rect {
        let inferred_border = (client_rect.left - ext.left)
            .max((ext.left + ext.width) - (client_rect.left + client_rect.width))
            .max((ext.top + ext.height) - (client_rect.top + client_rect.height));
        let border_px = if inferred_border > 0 {
            inferred_border.min((4.0 * s).ceil() as i32)
        } else {
            s.round().max(1.0) as i32
        };
        let left = client_rect.left.max(ext.left + border_px);
        let top = client_rect.top.max(ext.top + border_px);
        let right = (client_rect.left + client_rect.width).min(ext.left + ext.width - border_px);
        let bottom = (client_rect.top + client_rect.height).min(ext.top + ext.height - border_px);
        let rect = fullscreen_anim::PhysicalRect::from_ltrb(left, top, right, bottom)
            .unwrap_or(client_rect);
        let inner_radius = (outer_radius - border_px as f32).max(0.0);
        ModalScrimGeometry {
            rect,
            top_radius_px: if system_window_frame {
                0.0
            } else {
                inner_radius
            },
            bottom_radius_px: inner_radius,
        }
    } else {
        let border_px = s.round().max(1.0) as i32;
        let top = if system_window_frame {
            client_rect.top
        } else {
            client_rect.top + border_px
        };
        let rect = fullscreen_anim::PhysicalRect::from_ltrb(
            client_rect.left,
            top,
            client_rect.left + client_rect.width,
            client_rect.top + client_rect.height,
        )
        .unwrap_or(client_rect);
        let inner_radius = (outer_radius - border_px as f32).max(0.0);
        ModalScrimGeometry {
            rect,
            top_radius_px: if system_window_frame {
                0.0
            } else {
                inner_radius
            },
            bottom_radius_px: inner_radius,
        }
    }
}

fn fill_rounded_scrim_premultiplied_bgra(
    buf: &mut [u32],
    width: usize,
    height: usize,
    top_radius_px: f32,
    bottom_radius_px: f32,
    alpha: u8,
) {
    let total = width.saturating_mul(height);
    if total == 0 || buf.len() < total {
        return;
    }
    let buf = &mut buf[..total];
    let solid = (alpha as u32) << 24;
    let max_r = 0.5 * (width.min(height) as f32);
    let r_top = top_radius_px.clamp(0.0, max_r);
    let r_bot = bottom_radius_px.clamp(0.0, max_r);
    if r_top <= 0.01 && r_bot <= 0.01 {
        buf.fill(solid);
        return;
    }

    let paint_corner_row = |row: &mut [u32], dist_y: f32, r: f32| {
        row.fill(solid);
        if r <= 0.01 || dist_y >= r {
            return;
        }
        let cols = (r.ceil() as usize).min(width / 2 + 1).min(width);
        let dy = r - dist_y;
        for i in 0..cols {
            let dist_x = i as f32 + 0.5;
            if dist_x < r {
                let d = (r - dist_x).hypot(dy);
                let cov = (r + 0.5 - d).clamp(0.0, 1.0);
                let a = (alpha as f32 * cov).round() as u8;
                let px_val = (a as u32) << 24;
                row[i] = px_val;
                row[width - 1 - i] = px_val;
            }
        }
    };

    let top_rows = (r_top.ceil() as usize).min(height);
    let bot_rows = (r_bot.ceil() as usize).min(height.saturating_sub(top_rows));
    let mid_end = height - bot_rows;
    if top_rows < mid_end {
        buf[top_rows * width..mid_end * width].fill(solid);
    }
    for y in 0..top_rows {
        let row = &mut buf[y * width..(y + 1) * width];
        paint_corner_row(row, y as f32 + 0.5, r_top);
    }
    for y in mid_end..height {
        let row = &mut buf[y * width..(y + 1) * width];
        let dist_from_bottom = (height - 1 - y) as f32 + 0.5;
        paint_corner_row(row, dist_from_bottom, r_bot);
    }
}

fn query_modal_scrim_geometry(
    parent_hwnd_raw: usize,
    fallback_rect: fullscreen_anim::PhysicalRect,
    scale_factor: f32,
    system_window_frame: bool,
    is_fullscreen: bool,
) -> ModalScrimGeometry {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
        use windows_sys::Win32::Graphics::Dwm::{
            DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
        };
        use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetClientRect, IsWindow, IsZoomed};

        if parent_hwnd_raw != 0 {
            let hwnd = parent_hwnd_raw as HWND;
            unsafe {
                if IsWindow(hwnd) != 0 {
                    let is_maximized = !is_fullscreen && IsZoomed(hwnd) != 0;
                    let mut rc = RECT {
                        left: 0,
                        top: 0,
                        right: 0,
                        bottom: 0,
                    };
                    let client_rect = if GetClientRect(hwnd, &mut rc) != 0 {
                        let mut tl = POINT {
                            x: rc.left,
                            y: rc.top,
                        };
                        let mut br = POINT {
                            x: rc.right,
                            y: rc.bottom,
                        };
                        if ClientToScreen(hwnd, &mut tl) != 0 && ClientToScreen(hwnd, &mut br) != 0
                        {
                            fullscreen_anim::PhysicalRect::from_ltrb(tl.x, tl.y, br.x, br.y)
                                .unwrap_or(fallback_rect)
                        } else {
                            fallback_rect
                        }
                    } else {
                        fallback_rect
                    };

                    let mut ext_rc = RECT {
                        left: 0,
                        top: 0,
                        right: 0,
                        bottom: 0,
                    };
                    let ext_rect = if DwmGetWindowAttribute(
                        hwnd,
                        DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                        (&raw mut ext_rc).cast(),
                        std::mem::size_of::<RECT>() as u32,
                    ) == 0
                    {
                        fullscreen_anim::PhysicalRect::from_ltrb(
                            ext_rc.left,
                            ext_rc.top,
                            ext_rc.right,
                            ext_rc.bottom,
                        )
                    } else {
                        None
                    };

                    return compute_modal_scrim_geometry(
                        client_rect,
                        ext_rect,
                        scale_factor,
                        system_window_frame,
                        is_maximized,
                        is_fullscreen,
                    );
                }
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = parent_hwnd_raw;

    compute_modal_scrim_geometry(
        fallback_rect,
        None,
        scale_factor,
        system_window_frame,
        false,
        is_fullscreen,
    )
}

fn present_dimming_scrim_hwnd(
    scrim_hwnd_raw: usize,
    geom: ModalScrimGeometry,
    alpha: u8,
    background_test: bool,
) {
    present_dimming_scrim_hwnd_with_factor(scrim_hwnd_raw, geom, alpha, 255, background_test);
}

fn present_dimming_scrim_hwnd_with_factor(
    scrim_hwnd_raw: usize,
    geom: ModalScrimGeometry,
    alpha: u8,
    factor_alpha: u8,
    background_test: bool,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HWND, POINT, SIZE};
        use windows_sys::Win32::Graphics::Gdi::{
            AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
            CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC,
            ReleaseDC, SelectObject,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            HWND_BOTTOM, HWND_TOP, IsWindow, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
            SWP_SHOWWINDOW, SetWindowPos, ULW_ALPHA, UpdateLayeredWindow,
        };

        if scrim_hwnd_raw == 0 {
            return;
        }
        let hwnd = scrim_hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 {
                return;
            }
            if background_test {
                let _ = SetWindowPos(
                    hwnd,
                    HWND_BOTTOM,
                    -30_500,
                    -30_500,
                    1,
                    1,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                return;
            }

            let w = geom.rect.width.max(1);
            let h = geom.rect.height.max(1);
            let screen_dc = GetDC(std::ptr::null_mut());
            if screen_dc.is_null() {
                return;
            }
            let mem_dc = CreateCompatibleDC(screen_dc);
            if mem_dc.is_null() {
                let _ = ReleaseDC(std::ptr::null_mut(), screen_dc);
                return;
            }
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = w;
            bmi.bmiHeader.biHeight = -h; // top-down DIB
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let dib = CreateDIBSection(
                screen_dc,
                &bmi,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            if !dib.is_null() && !bits.is_null() {
                let old_obj = SelectObject(mem_dc, dib.cast());
                let pixel_len = (w as usize).saturating_mul(h as usize);
                let pixels = std::slice::from_raw_parts_mut(bits.cast::<u32>(), pixel_len);
                fill_rounded_scrim_premultiplied_bgra(
                    pixels,
                    w as usize,
                    h as usize,
                    geom.top_radius_px,
                    geom.bottom_radius_px,
                    alpha,
                );
                let pt_dst = POINT {
                    x: geom.rect.left,
                    y: geom.rect.top,
                };
                let size = SIZE { cx: w, cy: h };
                let pt_src = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: factor_alpha,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let _ = UpdateLayeredWindow(
                    hwnd, screen_dc, &pt_dst, &size, mem_dc, &pt_src, 0, &blend, ULW_ALPHA,
                );
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOP,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                );
                let _ = SelectObject(mem_dc, old_obj);
                let _ = DeleteObject(dib.cast());
            } else if !dib.is_null() {
                let _ = DeleteObject(dib.cast());
            }
            let _ = DeleteDC(mem_dc);
            let _ = ReleaseDC(std::ptr::null_mut(), screen_dc);
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (scrim_hwnd_raw, geom, alpha, factor_alpha, background_test);
}

fn set_dimming_scrim_opacity_factor(
    scrim_hwnd_raw: usize,
    factor_alpha: u8,
    background_test: bool,
) -> bool {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::Graphics::Gdi::{AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            IsWindow, ULW_ALPHA, UpdateLayeredWindow,
        };

        if scrim_hwnd_raw == 0 || background_test {
            return false;
        }
        let hwnd = scrim_hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 {
                return false;
            }
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: factor_alpha,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(
                hwnd,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null(),
                0,
                &blend,
                ULW_ALPHA,
            ) != 0
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (scrim_hwnd_raw, factor_alpha, background_test);
        false
    }
}

fn set_dimming_scrim_passthrough(scrim_hwnd_raw: usize) {
    #[cfg(target_os = "windows")]
    if scrim_hwnd_raw != 0 {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GetWindowLongPtrW, IsWindow, SetWindowLongPtrW, WS_EX_TRANSPARENT,
        };

        let hwnd = scrim_hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 {
                let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                let next = ex | (WS_EX_TRANSPARENT as isize);
                if next != ex {
                    let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
                }
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = scrim_hwnd_raw;
}

pub(crate) fn sync_modal_overlay_hwnds(
    popup_hwnd_raw: usize,
    scrim_hwnd_raw: usize,
    target_x_px: i32,
    y_px: i32,
    scrim_factor: u8,
    background_test: bool,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            IsWindow, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
        };

        if background_test {
            return;
        }
        let _ = set_dimming_scrim_opacity_factor(scrim_hwnd_raw, scrim_factor, false);
        if popup_hwnd_raw != 0 {
            let hwnd = popup_hwnd_raw as HWND;
            unsafe {
                if IsWindow(hwnd) != 0 {
                    let _ = SetWindowPos(
                        hwnd,
                        std::ptr::null_mut(),
                        target_x_px,
                        y_px,
                        0,
                        0,
                        SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE,
                    );
                }
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (
        popup_hwnd_raw,
        scrim_hwnd_raw,
        target_x_px,
        y_px,
        scrim_factor,
        background_test,
    );
}

fn prepare_modal_exit_hwnds(
    owner_hwnd_raw: usize,
    scrim_hwnd_raw: usize,
    popup_hwnd_raw: usize,
    background_test: bool,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            HWND_TOP, IsWindow, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow,
            SetWindowPos,
        };

        set_window_enabled(owner_hwnd_raw, true);
        set_dimming_scrim_passthrough(scrim_hwnd_raw);
        if popup_hwnd_raw != 0 {
            ensure_clickthrough_popup_hwnd(popup_hwnd_raw as HWND);
        }
        if background_test {
            return;
        }
        unsafe {
            if owner_hwnd_raw != 0 && IsWindow(owner_hwnd_raw as HWND) != 0 {
                let owner = owner_hwnd_raw as HWND;
                let _ = SetForegroundWindow(owner);
                let _ = SetFocus(owner);
            }
            if scrim_hwnd_raw != 0 && IsWindow(scrim_hwnd_raw as HWND) != 0 {
                let _ = SetWindowPos(
                    scrim_hwnd_raw as HWND,
                    HWND_TOP,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                );
            }
            if popup_hwnd_raw != 0 && IsWindow(popup_hwnd_raw as HWND) != 0 {
                let _ = SetWindowPos(
                    popup_hwnd_raw as HWND,
                    HWND_TOP,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                );
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (
        owner_hwnd_raw,
        scrim_hwnd_raw,
        popup_hwnd_raw,
        background_test,
    );
}

fn set_window_enabled(hwnd_raw: usize, enabled: bool) {
    #[cfg(target_os = "windows")]
    if hwnd_raw != 0 {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
        use windows_sys::Win32::UI::WindowsAndMessaging::IsWindow;
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 {
                let _ = EnableWindow(hwnd, i32::from(enabled));
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (hwnd_raw, enabled);
}

#[allow(clippy::too_many_arguments)]
fn configure_owned_modal_dialog_hwnd(
    hwnd_raw: usize,
    owner_hwnd_raw: usize,
    target_x_px: i32,
    target_y_px: i32,
    width_logical: f32,
    height_logical: f32,
    scale_factor: f32,
    background_test: bool,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GWL_STYLE, GWLP_HWNDPARENT, GetWindowLongPtrW, HWND_BOTTOM,
            HWND_NOTOPMOST, HWND_TOP, IsWindow, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
            SWP_NOSIZE, SWP_SHOWWINDOW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos,
            WS_BORDER, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
            WS_EX_TOPMOST, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
        };

        if hwnd_raw == 0 {
            return;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 {
                return;
            }
            let frame_bits = (WS_CAPTION
                | WS_THICKFRAME
                | WS_BORDER
                | WS_SYSMENU
                | WS_MINIMIZEBOX
                | WS_MAXIMIZEBOX) as isize;
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let new_style = (style & !frame_bits) | (WS_POPUP as isize);
            if new_style != style {
                let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, new_style);
            }

            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let new_ex_style = (ex_style
                & !(WS_EX_APPWINDOW as isize)
                & !(WS_EX_TOPMOST as isize)
                & !(WS_EX_NOACTIVATE as isize))
                | (WS_EX_TOOLWINDOW as isize);
            if new_ex_style != ex_style {
                let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex_style);
            }
            if owner_hwnd_raw != 0 {
                let owner = owner_hwnd_raw as HWND;
                if IsWindow(owner) != 0 {
                    let current_owner = GetWindowLongPtrW(hwnd, GWLP_HWNDPARENT);
                    if current_owner != owner as isize {
                        let _ = SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, owner as isize);
                    }
                }
            }
            if (ex_style & (WS_EX_TOPMOST as isize)) != 0 {
                let _ = SetWindowPos(
                    hwnd,
                    HWND_NOTOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                );
            }
            {
                use windows_sys::Win32::Graphics::Dwm::{
                    DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DwmSetWindowAttribute,
                };
                let border_none = DWMWA_COLOR_NONE;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_BORDER_COLOR as u32,
                    (&raw const border_none).cast(),
                    std::mem::size_of::<u32>() as u32,
                );
            }

            let s = if scale_factor.is_finite() && scale_factor > 0.01 {
                scale_factor
            } else {
                1.0
            };
            let w_px = (width_logical * s).round().max(1.0) as i32;
            let h_px = (height_logical * s).round().max(1.0) as i32;
            if background_test {
                let _ = SetWindowPos(
                    hwnd,
                    HWND_BOTTOM,
                    -30_500,
                    -30_500,
                    w_px,
                    h_px,
                    SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
                );
            } else {
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOP,
                    target_x_px,
                    target_y_px,
                    w_px,
                    h_px,
                    SWP_FRAMECHANGED | SWP_SHOWWINDOW,
                );
                let _ = SetForegroundWindow(hwnd);
                let _ = SetFocus(hwnd);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (
        hwnd_raw,
        owner_hwnd_raw,
        target_x_px,
        target_y_px,
        width_logical,
        height_logical,
        scale_factor,
        background_test,
    );
}

/// Configures a click-through `WS_POPUP` drag ghost owned by `owner_hwnd_raw` and centered
/// under `(center_x_px, center_y_px)` without `HWND_TOPMOST`.
#[allow(clippy::too_many_arguments)]
fn configure_drag_ghost_hwnd(
    hwnd_raw: usize,
    owner_hwnd_raw: usize,
    center_x_px: i32,
    center_y_px: i32,
    width_logical: f32,
    height_logical: f32,
    scale_factor: f32,
    background_test: bool,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GWL_STYLE, GWLP_HWNDPARENT, GetWindowLongPtrW, HWND_BOTTOM,
            HWND_NOTOPMOST, HWND_TOP, IsWindow, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
            SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowLongPtrW, SetWindowPos, WS_BORDER, WS_CAPTION,
            WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
            WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
        };

        if hwnd_raw == 0 {
            return;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 {
                return;
            }
            let frame_bits = (WS_CAPTION
                | WS_THICKFRAME
                | WS_BORDER
                | WS_SYSMENU
                | WS_MINIMIZEBOX
                | WS_MAXIMIZEBOX) as isize;
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let new_style = (style & !frame_bits) | (WS_POPUP as isize);
            if new_style != style {
                let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, new_style);
            }
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let new_ex_style = (ex_style
                & !(WS_EX_APPWINDOW as isize)
                & !(WS_EX_TOPMOST as isize)
                & !(WS_EX_TRANSPARENT as isize))
                | (WS_EX_TOOLWINDOW as isize)
                | (WS_EX_NOACTIVATE as isize);
            if new_ex_style != ex_style {
                let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex_style);
            }
            if owner_hwnd_raw != 0 {
                let owner = owner_hwnd_raw as HWND;
                if IsWindow(owner) != 0 {
                    let current_owner = GetWindowLongPtrW(hwnd, GWLP_HWNDPARENT);
                    if current_owner != owner as isize {
                        let _ = SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, owner as isize);
                    }
                }
            }
            ensure_clickthrough_popup_hwnd(hwnd);

            let s = if scale_factor.is_finite() && scale_factor > 0.01 {
                scale_factor
            } else {
                1.0
            };
            let w_px = (width_logical * s).round().max(1.0) as i32;
            let h_px = (height_logical * s).round().max(1.0) as i32;
            let (pos_x, pos_y, z_order) = if background_test {
                (-30_500, -30_500, HWND_BOTTOM)
            } else {
                (center_x_px - w_px / 2, center_y_px - h_px / 2, HWND_TOP)
            };
            if (ex_style & (WS_EX_TOPMOST as isize)) != 0 {
                let _ = SetWindowPos(
                    hwnd,
                    HWND_NOTOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                );
            }
            let _ = SetWindowPos(
                hwnd,
                z_order,
                pos_x,
                pos_y,
                w_px,
                h_px,
                SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
            );
            tracing::debug!(
                hwnd = hwnd_raw,
                owner = owner_hwnd_raw,
                pos_x,
                pos_y,
                w_px,
                h_px,
                scale_factor = s,
                "Configured drag ghost window"
            );
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (
        hwnd_raw,
        owner_hwnd_raw,
        center_x_px,
        center_y_px,
        width_logical,
        height_logical,
        scale_factor,
        background_test,
    );
}

fn move_drag_ghost_hwnd(
    hwnd_raw: usize,
    center_x_px: i32,
    center_y_px: i32,
    width_logical: f32,
    height_logical: f32,
    scale_factor: f32,
    background_test: bool,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            IsWindow, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
        };
        if hwnd_raw == 0 {
            return;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 {
                return;
            }
            let s = if scale_factor.is_finite() && scale_factor > 0.01 {
                scale_factor
            } else {
                1.0
            };
            let w_px = (width_logical * s).round().max(1.0) as i32;
            let h_px = (height_logical * s).round().max(1.0) as i32;
            let (pos_x, pos_y) = if background_test {
                (-30_500, -30_500)
            } else {
                (center_x_px - w_px / 2, center_y_px - h_px / 2)
            };
            let started = Instant::now();
            let _ = SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                pos_x,
                pos_y,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
            );
            let elapsed_ms = started.elapsed().as_secs_f32() * 1000.0;
            if elapsed_ms >= 4.0 {
                tracing::debug!(pos_x, pos_y, elapsed_ms, "Slow drag ghost SetWindowPos");
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (
        hwnd_raw,
        center_x_px,
        center_y_px,
        width_logical,
        height_logical,
        scale_factor,
        background_test,
    );
}

fn hide_drag_ghost_hwnd(hwnd_raw: usize) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindow, SW_HIDE, ShowWindow};
        if hwnd_raw == 0 {
            return;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = hwnd_raw;
}

fn was_menu_recently_closed(closed_at: Option<Instant>, now: Instant) -> bool {
    closed_at.is_some_and(|at| now.saturating_duration_since(at) <= NAV_HISTORY_TOGGLE_DEBOUNCE)
}

fn align_popup_hwnd_origin_for_anchor(
    anchor_x: i32,
    anchor_y: i32,
    win_w: i32,
    win_h: i32,
    area_left: i32,
    area_top: i32,
    area_right: i32,
    area_bottom: i32,
) -> (i32, i32) {
    let margin = 4;
    let max_right = area_right - margin;
    let max_bottom = area_bottom - margin;
    let x = if anchor_x + win_w > max_right {
        (max_right - win_w).max(area_left + margin)
    } else {
        anchor_x.max(area_left + margin)
    };
    let y = if anchor_y + win_h > max_bottom {
        (anchor_y - win_h).max(area_top + margin)
    } else {
        anchor_y.max(area_top + margin)
    };
    (x, y)
}

fn resize_popup_hwnd(hwnd_raw: usize, width_logical: f32, height_logical: f32, scale_factor: f32) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            IsWindow, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SetWindowPos,
        };

        if hwnd_raw == 0 {
            return;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 {
                return;
            }
            let s = if scale_factor.is_finite() && scale_factor > 0.01 {
                scale_factor
            } else {
                1.0
            };
            let w = (width_logical * s).round().max(1.0) as i32;
            let h = (height_logical * s).round().max(1.0) as i32;
            let _ = SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                w,
                h,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOZORDER,
            );
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (hwnd_raw, width_logical, height_logical, scale_factor);
}

fn ensure_initial_window_maximized(hwnd_raw: usize) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            IsWindow, IsZoomed, SW_MAXIMIZE, ShowWindow,
        };

        if hwnd_raw == 0 {
            return;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 && IsZoomed(hwnd) == 0 {
                let _ = ShowWindow(hwnd, SW_MAXIMIZE);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = hwnd_raw;
    }
}

fn apply_hidden_test_window_bounds(
    hwnd_raw: usize,
    resolved_bounds: WindowBounds,
    scale_factor: f32,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HWND, RECT};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GWL_STYLE, GetClientRect, GetWindowLongPtrW, GetWindowRect, HWND_BOTTOM,
            IsWindow, SWP_FRAMECHANGED, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
            SetWindowLongPtrW, SetWindowPos, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
            WS_MAXIMIZE,
        };

        if hwnd_raw == 0 {
            return;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 {
                return;
            }
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let new_ex_style = (ex_style & !(WS_EX_APPWINDOW as isize))
                | (WS_EX_TOOLWINDOW as isize)
                | (WS_EX_NOACTIVATE as isize);
            let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex_style);

            let mut win_rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            let mut client_rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            let _ = GetWindowRect(hwnd, &mut win_rc);
            let _ = GetClientRect(hwnd, &mut client_rc);
            let border_w =
                ((win_rc.right - win_rc.left) - (client_rc.right - client_rc.left)).max(0);
            let border_h =
                ((win_rc.bottom - win_rc.top) - (client_rc.bottom - client_rc.top)).max(0);
            let left_off = border_w / 2;
            let top_off = border_h / 2;

            let s = if scale_factor.is_finite() && scale_factor > 0.01 {
                scale_factor
            } else {
                1.0
            };
            let b = resolved_bounds.get_bounds();
            let client_x = (b.origin.x.as_f32() * s).round() as i32;
            let client_y = (b.origin.y.as_f32() * s).round() as i32;
            let client_w = (b.size.width.as_f32() * s).round().max(1.0) as i32;
            let client_h = (b.size.height.as_f32() * s).round().max(1.0) as i32;
            let outer_x = client_x - left_off;
            let outer_y = client_y - top_off;
            let outer_w = client_w + border_w;
            let outer_h = client_h + border_h;

            // Ensure `WS_MAXIMIZE` is cleared first so `SetWindowPos` updates `rcNormalPosition`.
            let base_style = GetWindowLongPtrW(hwnd, GWL_STYLE) & !(WS_MAXIMIZE as isize);
            let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, base_style);
            let _ = SetWindowPos(
                hwnd,
                HWND_BOTTOM,
                outer_x,
                outer_y,
                outer_w,
                outer_h,
                SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_HIDEWINDOW,
            );

            if matches!(resolved_bounds, WindowBounds::Maximized(_)) {
                let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, base_style | (WS_MAXIMIZE as isize));
                let _ = SetWindowPos(
                    hwnd,
                    HWND_BOTTOM,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE,
                );
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (hwnd_raw, resolved_bounds, scale_factor);
    }
}

pub(crate) fn raw_window_hwnd_usize(window: &Window) -> usize {
    #[cfg(target_os = "windows")]
    {
        if let Ok(wh) = HasWindowHandle::window_handle(window)
            && let raw_window_handle::RawWindowHandle::Win32(win32) = wh.as_raw()
        {
            return win32.hwnd.get() as usize;
        }
    }
    let _ = window;
    0
}

#[derive(Clone, Copy, Debug)]
struct ClientCursorPoll {
    x: f32,
    y: f32,
    client_width: f32,
    client_height: f32,
    app_foreground: bool,
}

fn poll_client_cursor_logical(hwnd_raw: usize, scale: f32) -> Option<ClientCursorPoll> {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
        use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetClientRect, GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId, IsWindow,
        };

        if hwnd_raw == 0 {
            return None;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 {
                return None;
            }
            let mut pt = POINT { x: 0, y: 0 };
            if GetCursorPos(&mut pt) == 0 {
                return None;
            }
            if ScreenToClient(hwnd, &mut pt) == 0 {
                return None;
            }
            let mut rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            if GetClientRect(hwnd, &mut rc) == 0 {
                return None;
            }
            let fg = GetForegroundWindow();
            let mut fg_pid: u32 = 0;
            let app_foreground = (fg as usize) != 0
                && GetWindowThreadProcessId(fg, &mut fg_pid) != 0
                && fg_pid == std::process::id();
            let s = if scale.is_finite() && scale > 0.01 {
                scale
            } else {
                1.0
            };
            Some(ClientCursorPoll {
                x: pt.x as f32 / s,
                y: pt.y as f32 / s,
                client_width: ((rc.right - rc.left).max(1) as f32) / s,
                client_height: ((rc.bottom - rc.top).max(1) as f32) / s,
                app_foreground,
            })
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (hwnd_raw, scale);
        None
    }
}

#[cfg(target_os = "windows")]
const NOACTIVATE_ORIG_WNDPROC_PROP: &[u16] = &[
    b'V' as u16,
    b'e' as u16,
    b't' as u16,
    b'r' as u16,
    b'a' as u16,
    b'N' as u16,
    b'o' as u16,
    b'A' as u16,
    b'c' as u16,
    b't' as u16,
    b'P' as u16,
    b'r' as u16,
    b'o' as u16,
    b'c' as u16,
    0,
];

#[cfg(target_os = "windows")]
unsafe extern "system" fn noactivate_popup_wndproc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, DefWindowProcW, GetPropW, MA_NOACTIVATE, RemovePropW, WM_MOUSEACTIVATE,
        WM_NCDESTROY,
    };

    if msg == WM_MOUSEACTIVATE {
        return MA_NOACTIVATE as _;
    }
    let orig = unsafe { GetPropW(hwnd, NOACTIVATE_ORIG_WNDPROC_PROP.as_ptr()) };
    if msg == WM_NCDESTROY && !orig.is_null() {
        unsafe {
            let _ = RemovePropW(hwnd, NOACTIVATE_ORIG_WNDPROC_PROP.as_ptr());
        }
    }
    if !orig.is_null() {
        let orig_fn: unsafe extern "system" fn(
            windows_sys::Win32::Foundation::HWND,
            u32,
            windows_sys::Win32::Foundation::WPARAM,
            windows_sys::Win32::Foundation::LPARAM,
        ) -> windows_sys::Win32::Foundation::LRESULT = unsafe { std::mem::transmute(orig) };
        unsafe { CallWindowProcW(Some(orig_fn), hwnd, msg, wparam, lparam) }
    } else {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }
}

#[cfg(target_os = "windows")]
const CLICKTHROUGH_ORIG_WNDPROC_PROP: &[u16] = &[
    b'V' as u16,
    b'e' as u16,
    b't' as u16,
    b'r' as u16,
    b'a' as u16,
    b'C' as u16,
    b'l' as u16,
    b'k' as u16,
    b'T' as u16,
    b'h' as u16,
    b'r' as u16,
    b'u' as u16,
    b'P' as u16,
    b'r' as u16,
    b'o' as u16,
    b'c' as u16,
    0,
];

#[cfg(target_os = "windows")]
unsafe extern "system" fn clickthrough_popup_wndproc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, DefWindowProcW, GetPropW, HTTRANSPARENT, MA_NOACTIVATE, RemovePropW,
        WM_MOUSEACTIVATE, WM_NCDESTROY, WM_NCHITTEST,
    };

    if msg == WM_MOUSEACTIVATE {
        return MA_NOACTIVATE as _;
    }
    if msg == WM_NCHITTEST {
        return HTTRANSPARENT as _;
    }
    let orig = unsafe { GetPropW(hwnd, CLICKTHROUGH_ORIG_WNDPROC_PROP.as_ptr()) };
    if msg == WM_NCDESTROY && !orig.is_null() {
        unsafe {
            let _ = RemovePropW(hwnd, CLICKTHROUGH_ORIG_WNDPROC_PROP.as_ptr());
        }
    }
    if !orig.is_null() {
        let orig_fn: unsafe extern "system" fn(
            windows_sys::Win32::Foundation::HWND,
            u32,
            windows_sys::Win32::Foundation::WPARAM,
            windows_sys::Win32::Foundation::LPARAM,
        ) -> windows_sys::Win32::Foundation::LRESULT = unsafe { std::mem::transmute(orig) };
        unsafe { CallWindowProcW(Some(orig_fn), hwnd, msg, wparam, lparam) }
    } else {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }
}

#[cfg(target_os = "windows")]
fn ensure_clickthrough_popup_hwnd(hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWLP_WNDPROC, GetWindowLongPtrW, IsWindow, SetPropW, SetWindowLongPtrW,
    };

    if hwnd.is_null() {
        return;
    }
    unsafe {
        if IsWindow(hwnd) == 0 {
            return;
        }
        let hook_fn: unsafe extern "system" fn(
            windows_sys::Win32::Foundation::HWND,
            u32,
            windows_sys::Win32::Foundation::WPARAM,
            windows_sys::Win32::Foundation::LPARAM,
        ) -> windows_sys::Win32::Foundation::LRESULT = clickthrough_popup_wndproc;
        let hook_addr = hook_fn as usize as isize;
        let cur_proc = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
        if cur_proc != 0
            && cur_proc != hook_addr
            && SetPropW(
                hwnd,
                CLICKTHROUGH_ORIG_WNDPROC_PROP.as_ptr(),
                cur_proc as HANDLE,
            ) != 0
        {
            let _ = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, hook_addr);
        }
    }
}

#[cfg(target_os = "windows")]
static WINDOW_CONTROLS_ORIG_WNDPROC_PROP: [u16; 27] = [
    b'V' as u16,
    b'e' as u16,
    b't' as u16,
    b'r' as u16,
    b'a' as u16,
    b'W' as u16,
    b'i' as u16,
    b'n' as u16,
    b'C' as u16,
    b't' as u16,
    b'r' as u16,
    b'l' as u16,
    b'D' as u16,
    b'i' as u16,
    b'a' as u16,
    b'g' as u16,
    b'O' as u16,
    b'r' as u16,
    b'i' as u16,
    b'g' as u16,
    b'W' as u16,
    b'n' as u16,
    b'd' as u16,
    b'P' as u16,
    b'r' as u16,
    b'c' as u16,
    0,
];

#[cfg(target_os = "windows")]
static LAST_NCHITTEST_RET: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
#[cfg(target_os = "windows")]
static WIN_CTRL_ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cfg(target_os = "windows")]
static WIN_CTRL_HEIGHT_PX: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
#[cfg(target_os = "windows")]
static WIN_CTRL_BTN_WIDTH_PX: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
#[cfg(target_os = "windows")]
static WIN_CTRL_ON_LEFT: AtomicBool = AtomicBool::new(false);
#[cfg(target_os = "windows")]
const WM_APP_START_WINDOW_MOVE: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 0x41;
#[cfg(target_os = "windows")]
static WINDOW_CAPTION_DRAGGING: AtomicBool = AtomicBool::new(false);

fn window_controls_rect_contains_point(
    x: f32,
    y: f32,
    viewport_w: f32,
    controls_h: f32,
    side: WindowControlsSide,
) -> bool {
    if controls_h <= 0.0 || viewport_w <= 0.0 || y < 0.0 || y >= controls_h {
        return false;
    }
    let left = match side {
        WindowControlsSide::Left => 0.0,
        WindowControlsSide::Right => (viewport_w - WINDOW_CONTROLS_TOTAL_WIDTH_PX).max(0.0),
    };
    let right = left + WINDOW_CONTROLS_TOTAL_WIDTH_PX;
    x >= left && x < right
}

fn request_system_window_move(hwnd_raw: usize, window: &Window) {
    #[cfg(target_os = "windows")]
    {
        let _ = window;
        if hwnd_raw != 0 {
            let hwnd = hwnd_raw as windows_sys::Win32::Foundation::HWND;
            unsafe {
                let _ = windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                    hwnd,
                    WM_APP_START_WINDOW_MOVE,
                    0,
                    0,
                );
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = hwnd_raw;
        window.start_window_move();
    }
}

#[cfg(target_os = "windows")]
fn update_window_controls_hit_rect(active: bool, height_px: f32, btn_width_px: f32, on_left: bool) {
    WIN_CTRL_ACTIVE.store(active, Ordering::Relaxed);
    WIN_CTRL_HEIGHT_PX.store(height_px.round().max(0.0) as i32, Ordering::Relaxed);
    WIN_CTRL_BTN_WIDTH_PX.store(btn_width_px.round().max(0.0) as i32, Ordering::Relaxed);
    WIN_CTRL_ON_LEFT.store(on_left, Ordering::Relaxed);
}

#[cfg(target_os = "windows")]
fn hit_test_window_controls_from_client_rect(
    client_x: i32,
    client_y: i32,
    client_w: i32,
) -> Option<isize> {
    if !WIN_CTRL_ACTIVE.load(Ordering::Relaxed) {
        return None;
    }
    let height_px = WIN_CTRL_HEIGHT_PX.load(Ordering::Relaxed);
    let btn_w = WIN_CTRL_BTN_WIDTH_PX.load(Ordering::Relaxed);
    if height_px <= 0 || btn_w <= 0 || client_w <= 0 {
        return None;
    }
    let total_w = btn_w * 3;
    let on_left = WIN_CTRL_ON_LEFT.load(Ordering::Relaxed);
    let left = if on_left { 0 } else { client_w - total_w };
    let right = left + total_w;
    if client_y < 0 || client_y >= height_px || client_x < left || client_x >= right {
        return None;
    }
    let rel_x = client_x - left;
    if on_left {
        if rel_x < btn_w {
            Some(20) // HTCLOSE
        } else if rel_x < btn_w * 2 {
            Some(8) // HTMINBUTTON
        } else {
            Some(9) // HTMAXBUTTON
        }
    } else if rel_x < btn_w {
        Some(8) // HTMINBUTTON
    } else if rel_x < btn_w * 2 {
        Some(9) // HTMAXBUTTON
    } else {
        Some(20) // HTCLOSE
    }
}

#[cfg(target_os = "windows")]
fn ht_name(code: isize) -> &'static str {
    match code {
        0 => "HTNOWHERE",
        1 => "HTCLIENT",
        2 => "HTCAPTION",
        3 => "HTSYSMENU",
        8 => "HTMINBUTTON",
        9 => "HTMAXBUTTON",
        10 => "HTLEFT",
        11 => "HTRIGHT",
        12 => "HTTOP",
        13 => "HTTOPLEFT",
        14 => "HTTOPRIGHT",
        15 => "HTBOTTOM",
        16 => "HTBOTTOMLEFT",
        17 => "HTBOTTOMRIGHT",
        20 => "HTCLOSE",
        _ => "HT_OTHER",
    }
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn window_controls_diag_wndproc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, ReleaseCapture, VK_LBUTTON,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, DefWindowProcW, GetClientRect, GetCursorPos, GetPropW, IDC_SIZEALL,
        IsIconic, IsZoomed, LoadCursorW, RemovePropW, SetCursor, WM_CLOSE, WM_EXITSIZEMOVE,
        WM_LBUTTONDOWN, WM_LBUTTONUP, WM_NCDESTROY, WM_NCHITTEST, WM_NCLBUTTONDBLCLK,
        WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_NCMOUSELEAVE, WM_SETCURSOR, WM_SYSCOMMAND,
    };

    if msg == WM_APP_START_WINDOW_MOVE {
        let lbutton_down = unsafe { (GetAsyncKeyState(VK_LBUTTON as i32) as u16 & 0x8000) != 0 };
        if lbutton_down {
            let mut pt = POINT { x: 0, y: 0 };
            unsafe {
                let _ = ReleaseCapture();
                if GetCursorPos(&mut pt) != 0 {
                    let move_lparam =
                        (((pt.y as i16 as u16) as u32) << 16) | ((pt.x as i16 as u16) as u32);
                    WINDOW_CAPTION_DRAGGING.store(true, Ordering::Relaxed);
                    let move_cursor = LoadCursorW(std::ptr::null_mut(), IDC_SIZEALL);
                    if !move_cursor.is_null() {
                        SetCursor(move_cursor);
                    }
                    // Call DefWindowProcW directly (bypassing gpui's handle_nc_mouse_down_msg)
                    // so gpui does not re-dispatch this synthetic press as click_count == 2.
                    DefWindowProcW(hwnd, WM_NCLBUTTONDOWN, 2, move_lparam as isize);
                    WINDOW_CAPTION_DRAGGING.store(false, Ordering::Relaxed);
                }
            }
        }
        return 0;
    }

    if msg == WM_EXITSIZEMOVE || msg == WM_NCLBUTTONUP {
        WINDOW_CAPTION_DRAGGING.store(false, Ordering::Relaxed);
    }
    if msg == WM_NCLBUTTONDOWN && wparam == 2 {
        WINDOW_CAPTION_DRAGGING.store(true, Ordering::Relaxed);
        unsafe {
            let move_cursor = LoadCursorW(std::ptr::null_mut(), IDC_SIZEALL);
            if !move_cursor.is_null() {
                SetCursor(move_cursor);
            }
        }
    }
    if msg == WM_SETCURSOR
        && (lparam & 0xffff) == 2
        && WINDOW_CAPTION_DRAGGING.load(Ordering::Relaxed)
    {
        let lbutton_down = unsafe { (GetAsyncKeyState(VK_LBUTTON as i32) as u16 & 0x8000) != 0 };
        if lbutton_down {
            unsafe {
                let move_cursor = LoadCursorW(std::ptr::null_mut(), IDC_SIZEALL);
                if !move_cursor.is_null() {
                    SetCursor(move_cursor);
                    return 1;
                }
            }
        } else {
            WINDOW_CAPTION_DRAGGING.store(false, Ordering::Relaxed);
        }
    }

    let orig = unsafe { GetPropW(hwnd, WINDOW_CONTROLS_ORIG_WNDPROC_PROP.as_ptr()) };
    if msg == WM_NCDESTROY && !orig.is_null() {
        unsafe {
            let _ = RemovePropW(hwnd, WINDOW_CONTROLS_ORIG_WNDPROC_PROP.as_ptr());
        }
    }
    let mut ret = if !orig.is_null() {
        let orig_fn: unsafe extern "system" fn(
            windows_sys::Win32::Foundation::HWND,
            u32,
            windows_sys::Win32::Foundation::WPARAM,
            windows_sys::Win32::Foundation::LPARAM,
        ) -> windows_sys::Win32::Foundation::LRESULT = unsafe { std::mem::transmute(orig) };
        unsafe { CallWindowProcW(Some(orig_fn), hwnd, msg, wparam, lparam) }
    } else {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    };

    if msg == WM_NCLBUTTONDOWN && wparam == 2 {
        // CallWindowProcW runs the modal SC_MOVE loop until mouse-up, so clear the flag once it returns.
        WINDOW_CAPTION_DRAGGING.store(false, Ordering::Relaxed);
    }

    match msg {
        WM_NCHITTEST => {
            // `gpui` checks window-control hitboxes by monotonically increasing `HitboxId`
            // against a potentially stale `mouse_hit_test`, so animations on hover/press can
            // momentarily flip `WM_NCHITTEST` back to `HTCLIENT` mid-click. Also in windowed mode
            // `gpui_platform_windows` returns `HTTOP`/`HTTOPRIGHT` across the top `frame_y` pixels
            // right over the buttons. Resolve caption buttons directly from their anchored box.
            let sx = (lparam & 0xffff) as i16 as i32;
            let sy = ((lparam >> 16) & 0xffff) as i16 as i32;
            let mut pt = POINT { x: sx, y: sy };
            let mut rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            if unsafe { ScreenToClient(hwnd, &mut pt) != 0 && GetClientRect(hwnd, &mut rc) != 0 } {
                if let Some(ht) =
                    hit_test_window_controls_from_client_rect(pt.x, pt.y, rc.right - rc.left)
                {
                    ret = ht;
                }
            }
            LAST_NCHITTEST_RET.store(ret, Ordering::Relaxed);
        }
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK | WM_NCLBUTTONUP | WM_NCMOUSELEAVE => {
            let name = match msg {
                WM_NCLBUTTONDOWN => "WM_NCLBUTTONDOWN",
                WM_NCLBUTTONDBLCLK => "WM_NCLBUTTONDBLCLK",
                WM_NCLBUTTONUP => "WM_NCLBUTTONUP",
                _ => "WM_NCMOUSELEAVE",
            };
            let sx = (lparam & 0xffff) as i16 as i32;
            let sy = ((lparam >> 16) & 0xffff) as i16 as i32;
            let mut pt = POINT { x: sx, y: sy };
            unsafe {
                let _ = ScreenToClient(hwnd, &mut pt);
            }
            let last_ht = LAST_NCHITTEST_RET.load(Ordering::Relaxed);
            let zoomed = unsafe { IsZoomed(hwnd) != 0 };
            let iconic = unsafe { IsIconic(hwnd) != 0 };
            tracing::debug!(
                target: "vetra::window_controls",
                msg = name,
                ht = wparam,
                ht_name = ht_name(wparam as isize),
                last_ht = last_ht,
                last_ht_name = ht_name(last_ht),
                screen_x = sx,
                screen_y = sy,
                client_x = pt.x,
                client_y = pt.y,
                zoomed,
                iconic,
                ret,
                "window control NC message"
            );
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP => {
            let cx = (lparam & 0xffff) as i16 as i32;
            let cy = ((lparam >> 16) & 0xffff) as i16 as i32;
            let mut rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            let has_rc = unsafe { GetClientRect(hwnd, &mut rc) != 0 };
            if has_rc && cy <= 64 && cx >= (rc.right - rc.left) - 180 {
                let name = if msg == WM_LBUTTONDOWN {
                    "WM_LBUTTONDOWN"
                } else {
                    "WM_LBUTTONUP"
                };
                let last_ht = LAST_NCHITTEST_RET.load(Ordering::Relaxed);
                let zoomed = unsafe { IsZoomed(hwnd) != 0 };
                let iconic = unsafe { IsIconic(hwnd) != 0 };
                tracing::debug!(
                    target: "vetra::window_controls",
                    msg = name,
                    client_x = cx,
                    client_y = cy,
                    client_w = rc.right - rc.left,
                    last_ht = last_ht,
                    last_ht_name = ht_name(last_ht),
                    zoomed,
                    iconic,
                    ret,
                    "client click near window controls"
                );
            }
        }
        WM_SYSCOMMAND => {
            let cmd = wparam & 0xfff0;
            if matches!(cmd, 0xf020 | 0xf030 | 0xf060 | 0xf120) {
                let cmd_name = match cmd {
                    0xf020 => "SC_MINIMIZE",
                    0xf030 => "SC_MAXIMIZE",
                    0xf060 => "SC_CLOSE",
                    0xf120 => "SC_RESTORE",
                    _ => "SC_OTHER",
                };
                tracing::debug!(
                    target: "vetra::window_controls",
                    msg = "WM_SYSCOMMAND",
                    cmd = cmd_name,
                    ret,
                    "window syscommand"
                );
            }
        }
        WM_CLOSE => {
            tracing::debug!(
                target: "vetra::window_controls",
                msg = "WM_CLOSE",
                ret,
                "window close requested"
            );
        }
        _ => {}
    }
    ret
}

#[cfg(target_os = "windows")]
fn ensure_window_controls_diag_hook(hwnd_raw: usize) {
    use windows_sys::Win32::Foundation::{HANDLE, HWND};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWLP_WNDPROC, GetWindowLongPtrW, IsWindow, SetPropW, SetWindowLongPtrW,
    };

    if hwnd_raw == 0 {
        return;
    }
    let hwnd = hwnd_raw as HWND;
    unsafe {
        if IsWindow(hwnd) == 0 {
            return;
        }
        let hook_fn: unsafe extern "system" fn(
            HWND,
            u32,
            windows_sys::Win32::Foundation::WPARAM,
            windows_sys::Win32::Foundation::LPARAM,
        ) -> windows_sys::Win32::Foundation::LRESULT = window_controls_diag_wndproc;
        let hook_addr = hook_fn as usize as isize;
        let cur_proc = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
        if cur_proc != 0
            && cur_proc != hook_addr
            && SetPropW(
                hwnd,
                WINDOW_CONTROLS_ORIG_WNDPROC_PROP.as_ptr(),
                cur_proc as HANDLE,
            ) != 0
        {
            let _ = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, hook_addr);
        }
    }
}

/// Marks a `WindowKind::PopUp` `HWND` as `WS_EX_NOACTIVATE` and overrides `gpui_platform_windows`'s
/// `WM_MOUSEACTIVATE => MA_ACTIVATE` with `MA_NOACTIVATE` so clicking the popup neither darkens its
/// Windows 11 DWM shadow to active-window shadow nor steals Win32 keyboard focus from CEF / host.
#[cfg(target_os = "windows")]
fn ensure_noactivate_popup_hwnd(toast_hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GWLP_WNDPROC, GetWindowLongPtrW, IsWindow, SetPropW, SetWindowLongPtrW,
        WS_EX_NOACTIVATE,
    };

    if toast_hwnd.is_null() {
        return;
    }
    unsafe {
        if IsWindow(toast_hwnd) == 0 {
            return;
        }
        let ex_style = GetWindowLongPtrW(toast_hwnd, GWL_EXSTYLE);
        let noactivate_bit = WS_EX_NOACTIVATE as isize;
        if (ex_style & noactivate_bit) == 0 {
            let _ = SetWindowLongPtrW(toast_hwnd, GWL_EXSTYLE, ex_style | noactivate_bit);
        }

        let hook_fn: unsafe extern "system" fn(
            windows_sys::Win32::Foundation::HWND,
            u32,
            windows_sys::Win32::Foundation::WPARAM,
            windows_sys::Win32::Foundation::LPARAM,
        ) -> windows_sys::Win32::Foundation::LRESULT = noactivate_popup_wndproc;
        let hook_addr = hook_fn as usize as isize;
        let cur_proc = GetWindowLongPtrW(toast_hwnd, GWLP_WNDPROC);
        if cur_proc != 0
            && cur_proc != hook_addr
            && SetPropW(
                toast_hwnd,
                NOACTIVATE_ORIG_WNDPROC_PROP.as_ptr(),
                cur_proc as HANDLE,
            ) != 0
        {
            let _ = SetWindowLongPtrW(toast_hwnd, GWLP_WNDPROC, hook_addr);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn sync_fullscreen_toast_hwnd(
    toast_hwnd_raw: usize,
    parent_hwnd_raw: usize,
    width_logical_px: f32,
    height_logical_px: f32,
    phase: f32,
    top_offset_logical_px: f32,
    scale_factor: f32,
    show: bool,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
        use windows_sys::Win32::Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITORINFO,
            MonitorFromPoint, MonitorFromWindow,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetClientRect, GetWindowRect, HWND_TOPMOST, IsWindow, SWP_NOACTIVATE, SWP_NOSIZE,
            SWP_SHOWWINDOW, SetWindowPos,
        };

        if toast_hwnd_raw == 0 {
            return;
        }
        let toast_hwnd = toast_hwnd_raw as HWND;
        unsafe {
            if IsWindow(toast_hwnd) == 0 {
                return;
            }
            ensure_noactivate_popup_hwnd(toast_hwnd);
            let ref_hwnd = if parent_hwnd_raw != 0 && IsWindow(parent_hwnd_raw as HWND) != 0 {
                parent_hwnd_raw as HWND
            } else {
                toast_hwnd
            };
            let monitor = MonitorFromWindow(ref_hwnd, MONITOR_DEFAULTTONEAREST);
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(monitor, &mut info) == 0 {
                return;
            }
            let mut toast_rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            let mut client_rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            if GetWindowRect(toast_hwnd, &mut toast_rc) == 0
                || GetClientRect(toast_hwnd, &mut client_rc) == 0
            {
                return;
            }

            let s = if scale_factor.is_finite() && scale_factor > 0.01 {
                scale_factor
            } else {
                1.0
            };
            let cur_win_w = (toast_rc.right - toast_rc.left).max(0);
            let cur_win_h = (toast_rc.bottom - toast_rc.top).max(0);
            let cur_client_w = (client_rc.right - client_rc.left).max(0);
            let cur_client_h = (client_rc.bottom - client_rc.top).max(0);
            let border_w = (cur_win_w - cur_client_w).max(0);
            let border_h = (cur_win_h - cur_client_h).max(0);
            let left_offset = border_w / 2;
            let top_offset = border_h / 2;

            let target_client_w = (width_logical_px * s).round().max(1.0) as i32;
            let target_client_h = (height_logical_px * s).round().max(1.0) as i32;
            let target_win_w = target_client_w + border_w;
            let target_win_h = target_client_h + border_h;

            let rc = info.rcMonitor;
            let monitor_w = (rc.right - rc.left).max(1);
            let client_x = rc.left + (monitor_w - target_client_w) / 2;

            let above_pt = POINT {
                x: rc.left + monitor_w / 2,
                y: rc.top - 4,
            };
            let monitor_above = MonitorFromPoint(above_pt, MONITOR_DEFAULTTONULL);
            let has_monitor_above = (monitor_above as usize) != 0 && monitor_above != monitor;

            let visible_client_y = rc.top + (top_offset_logical_px * s).round() as i32;
            let shadow_pad = (10.0 * s).round() as i32;
            let hidden_client_y = if has_monitor_above {
                rc.top
            } else {
                rc.top - target_client_h - shadow_pad
            };
            let clamped = phase.clamp(0.0, 1.0);
            let client_y = ((hidden_client_y as f32)
                + ((visible_client_y - hidden_client_y) as f32) * clamped)
                .round() as i32;

            let phys_x = client_x - left_offset;
            let phys_y = client_y - top_offset;

            let mut flags = SWP_NOACTIVATE;
            if cur_win_w == target_win_w && cur_win_h == target_win_h {
                flags |= SWP_NOSIZE;
            }
            if show && !is_background_test_mode() {
                flags |= SWP_SHOWWINDOW;
            }
            let _ = SetWindowPos(
                toast_hwnd,
                HWND_TOPMOST,
                phys_x,
                phys_y,
                target_win_w,
                target_win_h,
                flags,
            );
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (
            toast_hwnd_raw,
            parent_hwnd_raw,
            width_logical_px,
            height_logical_px,
            phase,
            top_offset_logical_px,
            scale_factor,
            show,
        );
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PreFullscreenGeometry {
    client_rect: PhysicalRect,
    monitor_rect: PhysicalRect,
}

fn emit_script_log(level: ScriptLogLevel, message: &str) {
    match level {
        ScriptLogLevel::Trace => trace!(script_log = %message),
        ScriptLogLevel::Debug => debug!(script_log = %message),
        ScriptLogLevel::Info => info!(script_log = %message),
        ScriptLogLevel::Warn => warn!(script_log = %message),
        ScriptLogLevel::Error => error!(script_log = %message),
    }
}

fn collect_intercepted_shortcuts(
    shortcuts: &ShortcutBindings,
    script_engine: Option<&ScriptEngine>,
) -> Vec<String> {
    let mut set = shortcuts.all_canonical_shortcuts();
    if let Some(se) = script_engine
        && let Ok(bound) = se.bound_hotkeys()
    {
        for key in bound {
            if !set.contains(&key) {
                set.push(key);
            }
        }
    }
    set
}

fn apply_settings_section_switch(
    current_section: &mut SettingsSection,
    next_section: SettingsSection,
    select_state: &mut SelectState,
    shortcut_edit: &mut ShortcutEditState,
    scroll_handle: &ScrollHandle,
    smooth_scroll: &SmoothScrollHandle,
) -> bool {
    select_state.dismiss();
    if *current_section == next_section {
        return false;
    }
    *current_section = next_section;
    *shortcut_edit = ShortcutEditState::Idle;
    smooth_scroll.borrow_mut().sync_direct(0.0);
    scroll_handle.set_offset(point(px(0.0), px(0.0)));
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CaptureKeyOutcome {
    NotCapturing,
    ConsumedNoSave,
    SavedAndChanged,
}

fn record_key_during_capture(
    edit_state: &mut ShortcutEditState,
    bindings: &mut ShortcutBindings,
    ctrl: bool,
    shift: bool,
    alt: bool,
    raw_key: &str,
) -> CaptureKeyOutcome {
    let is_plain_escape =
        !ctrl && !alt && !shift && map_key_to_us_qwerty(raw_key).as_deref() == Some("escape");

    match edit_state {
        ShortcutEditState::Idle => CaptureKeyOutcome::NotCapturing,
        ShortcutEditState::Conflict { .. } => {
            if is_plain_escape {
                *edit_state = ShortcutEditState::Idle;
                CaptureKeyOutcome::ConsumedNoSave
            } else {
                CaptureKeyOutcome::NotCapturing
            }
        }
        ShortcutEditState::Recording {
            action,
            replace_index,
        } => {
            let target_action = *action;
            let target_index = *replace_index;
            if is_plain_escape {
                *edit_state = ShortcutEditState::Idle;
                return CaptureKeyOutcome::ConsumedNoSave;
            }
            if let Some(shortcut) = format_shortcut(ctrl, shift, alt, raw_key) {
                match bindings.assign_shortcut(target_action, target_index, &shortcut, false) {
                    Ok(()) => {
                        *edit_state = ShortcutEditState::Idle;
                        CaptureKeyOutcome::SavedAndChanged
                    }
                    Err(conflicting_action) => {
                        *edit_state = ShortcutEditState::Conflict {
                            action: target_action,
                            conflicting_action,
                            pending: PendingShortcutOp::Assign {
                                replace_index: target_index,
                                shortcut,
                            },
                        };
                        CaptureKeyOutcome::ConsumedNoSave
                    }
                }
            } else {
                CaptureKeyOutcome::ConsumedNoSave
            }
        }
    }
}

fn confirm_pending_shortcut_conflict(
    edit_state: &mut ShortcutEditState,
    bindings: &mut ShortcutBindings,
) -> bool {
    let current = std::mem::take(edit_state);
    match current {
        ShortcutEditState::Conflict {
            action, pending, ..
        } => match pending {
            PendingShortcutOp::Assign {
                replace_index,
                shortcut,
            } => {
                let _ = bindings.assign_shortcut(action, replace_index, &shortcut, true);
                true
            }
            PendingShortcutOp::ResetAction { .. } => {
                let _ = bindings.reset_action(action, true);
                true
            }
        },
        other => {
            *edit_state = other;
            false
        }
    }
}

fn format_window_title(active_tab_title: Option<&str>) -> String {
    match active_tab_title.map(str::trim) {
        Some(title) if !title.is_empty() && title != APP_NAME => {
            format!("{title} • {APP_NAME}")
        }
        _ => APP_NAME.to_string(),
    }
}

pub struct AppConfig {
    pub theme_path: PathBuf,
    pub script_path: PathBuf,
    pub settings_path: PathBuf,
    pub session_path: PathBuf,
    pub app_version: String,
    pub initial_urls: Vec<String>,
}

const NEW_WINDOW_CASCADE_PX: f32 = 28.0;

struct BrowserWindowEntry {
    window_id: WindowId,
    handle: WindowHandle<VetraWindow>,
    host_id: EngineHostId,
    snapshot: SavedWindowSession,
    closed_via_last_tab: bool,
}

struct WindowHub {
    shared_engine: Rc<dyn WebEngine>,
    quitting: Arc<AtomicBool>,
    restart_requested: Arc<AtomicBool>,
    unsaved_session: Arc<Mutex<Option<SavedSession>>>,
    unsaved_favicons: Arc<Mutex<Option<FaviconCache>>>,
    shared_history: Arc<Mutex<SharedHistoryStore>>,
    config: AppConfig,
    tab_id_allocator: Arc<AtomicU64>,
    next_host_id: u64,
    windows: Vec<BrowserWindowEntry>,
    exiting_all: bool,
    persist_tab_history: bool,
    last_saved_session: SavedSession,
}

impl WindowHub {
    fn alloc_host_id(&mut self) -> EngineHostId {
        let id = EngineHostId(self.next_host_id);
        self.next_host_id += 1;
        id
    }

    fn aggregate_session(&self) -> SavedSession {
        let persist = self.persist_tab_history;
        SavedSession::from_windows(
            self.windows
                .iter()
                .map(|entry| {
                    if persist {
                        entry.snapshot.clone()
                    } else {
                        entry.snapshot.clone().without_tab_history()
                    }
                })
                .collect(),
        )
    }

    fn update_window_snapshot(&mut self, host_id: EngineHostId, mut snapshot: SavedWindowSession) {
        if !self.persist_tab_history {
            snapshot.clear_tab_history();
        }
        if let Some(entry) = self.windows.iter_mut().find(|w| w.host_id == host_id) {
            entry.snapshot = snapshot;
        }
    }

    fn set_persist_tab_history(&mut self, persist: bool) {
        self.persist_tab_history = persist;
        if !persist {
            for entry in &mut self.windows {
                entry.snapshot.clear_tab_history();
            }
            if self.last_saved_session.has_tab_history() {
                let cleaned = if self.windows.is_empty() {
                    self.last_saved_session.clone().without_tab_history()
                } else {
                    self.aggregate_session()
                };
                self.save_session_now(cleaned);
            }
        }
    }

    fn save_updated_snapshots(&mut self, snapshots: Vec<(EngineHostId, SavedWindowSession)>) {
        for (hid, snap) in snapshots {
            self.update_window_snapshot(hid, snap);
        }
        let session = self.aggregate_session();
        self.save_session_now(session);
    }

    fn save_session_now(&mut self, session: SavedSession) {
        if let Ok(mut guard) = self.unsaved_session.lock() {
            *guard = None;
        }
        if session.all_windows().is_empty() {
            return;
        }
        if session != self.last_saved_session {
            match session.save_to_file(&self.config.session_path) {
                Ok(()) => {
                    self.last_saved_session = session;
                }
                Err(err) => {
                    warn!(
                        %err,
                        path = %self.config.session_path.display(),
                        "Failed to save session"
                    );
                }
            }
        }
    }

    fn stage_aggregate_unsaved(&self, session: SavedSession) {
        if let Ok(mut guard) = self.unsaved_session.lock() {
            if self.exiting_all
                || session.all_windows().is_empty()
                || session == self.last_saved_session
            {
                *guard = None;
            } else {
                *guard = Some(session);
            }
        }
    }
}

fn cascade_window_placement(base: Option<&SavedWindowPlacement>) -> Option<SavedWindowPlacement> {
    let base = base?;
    if base.maximized {
        return Some(base.clone());
    }
    SavedWindowPlacement::new(
        base.x + NEW_WINDOW_CASCADE_PX,
        base.y + NEW_WINDOW_CASCADE_PX,
        base.width,
        base.height,
        false,
        base.display_uuid.clone(),
    )
}

fn open_browser_window(
    hub: Rc<RefCell<WindowHub>>,
    restored_window: Option<SavedWindowSession>,
    initial_urls: Vec<String>,
    resolved_initial_window: ResolvedInitialWindow,
    background_test: bool,
    persist_window_test: bool,
    focus_after_restart: bool,
    focus_address_bar: bool,
    cx: &mut App,
) -> gpui::Task<Option<usize>> {
    let (
        host_id,
        engine_for_window,
        quitting_for_window,
        restart_for_window,
        unsaved_fav_for_window,
        shared_history_for_window,
        tab_id_allocator,
        cfg,
        system_window_frame,
    ) = {
        let mut inner = hub.borrow_mut();
        let host_id = inner.alloc_host_id();
        let engine_for_window: Rc<dyn WebEngine> =
            Rc::new(HostEngine::new(inner.shared_engine.clone(), host_id));
        let initial_settings = AppSettings::load_from_file(&inner.config.settings_path);
        let cfg = AppConfig {
            theme_path: inner.config.theme_path.clone(),
            script_path: inner.config.script_path.clone(),
            settings_path: inner.config.settings_path.clone(),
            session_path: inner.config.session_path.clone(),
            app_version: inner.config.app_version.clone(),
            initial_urls,
        };
        (
            host_id,
            engine_for_window,
            inner.quitting.clone(),
            inner.restart_requested.clone(),
            inner.unsaved_favicons.clone(),
            inner.shared_history.clone(),
            inner.tab_id_allocator.clone(),
            cfg,
            initial_settings.system_window_frame,
        )
    };

    let initial_window_bounds = resolved_initial_window.window_bounds;
    let open_maximized = matches!(initial_window_bounds, WindowBounds::Maximized(_));
    let hub_for_view = hub.clone();
    let hub_for_register = hub.clone();
    let initial_snapshot = restored_window.clone().unwrap_or_default();

    info!(?host_id, "Opening GPUI window");
    let open_task = cx.open_window(
        WindowOptions {
            window_bounds: Some(initial_window_bounds),
            display_id: resolved_initial_window.display_id,
            titlebar: Some(TitlebarOptions {
                title: Some(SharedString::from(APP_NAME)),
                appears_transparent: !system_window_frame,
                ..Default::default()
            }),
            window_decorations: Some(if system_window_frame {
                WindowDecorations::Server
            } else {
                WindowDecorations::Client
            }),
            focus: !background_test,
            show: !background_test,
            app_id: Some("vetra".to_string()),
            ..Default::default()
        },
        move |window, cx| {
            cx.new(|cx| {
                VetraWindow::new(
                    hub_for_view,
                    host_id,
                    tab_id_allocator,
                    restored_window,
                    engine_for_window,
                    quitting_for_window,
                    restart_for_window,
                    unsaved_fav_for_window,
                    shared_history_for_window,
                    cfg,
                    window,
                    cx,
                )
            })
        },
    );
    cx.spawn(async move |cx| match open_task.await {
        Ok(handle) => {
            let window_id = handle.window_id();
            {
                let mut inner = hub_for_register.borrow_mut();
                let snapshot = if inner.persist_tab_history {
                    initial_snapshot
                } else {
                    initial_snapshot.without_tab_history()
                };
                inner.windows.push(BrowserWindowEntry {
                    window_id,
                    handle,
                    host_id,
                    snapshot,
                    closed_via_last_tab: false,
                });
            }
            let hwnd_raw = handle
                .update(cx, |_, window, _| raw_window_hwnd_usize(window))
                .unwrap_or(0);
            if background_test {
                let scale_factor = handle
                    .update(cx, |_, window, _| window.scale_factor())
                    .unwrap_or(1.0);
                if persist_window_test {
                    apply_hidden_test_window_bounds(hwnd_raw, initial_window_bounds, scale_factor);
                    let _ = handle.update(cx, |view, window, cx| {
                        view.refresh_tracked_window_placement(window, cx);
                        view.stage_unsaved_session_snapshot(Instant::now());
                    });
                } else {
                    show_window_in_background_test_mode(hwnd_raw);
                }
            } else if open_maximized {
                ensure_initial_window_maximized(hwnd_raw);
                let _ = handle.update(cx, |view, window, cx| {
                    view.refresh_tracked_window_placement(window, cx);
                    view.stage_unsaved_session_snapshot(Instant::now());
                });
            } else {
                let _ = handle.update(cx, |view, _, _| {
                    view.stage_unsaved_session_snapshot(Instant::now());
                });
            }
            if focus_address_bar {
                let _ = handle.update(cx, |view, window, cx| {
                    view.focus_address_bar(window, cx);
                    cx.notify();
                });
            }
            if !background_test && focus_after_restart {
                let _ = handle.update(cx, |_, _, cx| {
                    cx.activate(true);
                });
                bring_restarted_window_to_front(hwnd_raw);
            }
            info!(?host_id, "GPUI window opened");
            (hwnd_raw != 0).then_some(hwnd_raw)
        }
        Err(err) => {
            tracing::error!(%err, ?host_id, "Failed to open GPUI window");
            None
        }
    })
}

pub fn run_app(engine: Box<dyn WebEngine>, config: AppConfig) {
    // Keep a handle to the engine outside GPUI's run loop so `CefEngine::shutdown()`
    // never runs mid-loop and consumes GPUI's `WM_QUIT` message.
    let engine_rc: Rc<dyn WebEngine> = Rc::from(engine);
    let engine_for_app = engine_rc.clone();
    let quitting = Arc::new(AtomicBool::new(false));
    let quitting_for_app = quitting.clone();
    let restart_requested = Arc::new(AtomicBool::new(false));
    let restart_for_app = restart_requested.clone();
    let unsaved_session: Arc<Mutex<Option<SavedSession>>> = Arc::new(Mutex::new(None));
    let unsaved_for_app = unsaved_session.clone();
    let session_path_after_run = config.session_path.clone();
    let unsaved_favicons: Arc<Mutex<Option<FaviconCache>>> = Arc::new(Mutex::new(None));
    let unsaved_favicons_for_app = unsaved_favicons.clone();
    let favicons_path_after_run = favicons_cache_path(&config.session_path);
    let history_path_after_run = history_file_path(&config.session_path);
    let initial_history_settings = AppSettings::load_from_file(&config.settings_path);
    let mut loaded_history = BrowsingHistory::load_from_file(&history_path_after_run);
    if initial_history_settings.history_retention != HistoryRetention::Never
        && loaded_history.apply_retention(
            initial_history_settings.history_retention,
            current_unix_ms(),
        ) > 0
    {
        let _ = loaded_history.save_to_file(&history_path_after_run);
    }
    let shared_history = Arc::new(Mutex::new(SharedHistoryStore::new(loaded_history)));
    let shared_history_for_app = shared_history.clone();

    gpui_platform::application().run(move |cx: &mut App| {
        let background_test = is_background_test_mode();
        let persist_window_test = is_persist_window_test_mode();
        let initial_settings = AppSettings::load_from_file(&config.settings_path);
        let persist_tab_history = initial_settings.history_retention != HistoryRetention::Never;
        let mut existing_session =
            SavedSession::load_from_file(&config.session_path).unwrap_or_default();
        if !persist_tab_history && existing_session.has_tab_history() {
            existing_session.clear_tab_history();
            let _ = existing_session.save_to_file(&config.session_path);
        }
        let hub = Rc::new(RefCell::new(WindowHub {
            shared_engine: engine_for_app.clone(),
            quitting: quitting_for_app.clone(),
            restart_requested: restart_for_app.clone(),
            unsaved_session: unsaved_for_app.clone(),
            unsaved_favicons: unsaved_favicons_for_app.clone(),
            shared_history: shared_history_for_app.clone(),
            config: AppConfig {
                theme_path: config.theme_path.clone(),
                script_path: config.script_path.clone(),
                settings_path: config.settings_path.clone(),
                session_path: config.session_path.clone(),
                app_version: config.app_version.clone(),
                initial_urls: config.initial_urls.clone(),
            },
            tab_id_allocator: Arc::new(AtomicU64::new(1)),
            next_host_id: 1,
            windows: Vec::new(),
            exiting_all: false,
            persist_tab_history,
            last_saved_session: existing_session.clone(),
        }));

        let hub_for_close = hub.clone();
        let favicons_path_for_close = favicons_cache_path(&config.session_path);
        let history_path_for_close = history_file_path(&config.session_path);
        let quitting_for_close = quitting_for_app.clone();
        let unsaved_fav_for_close = unsaved_favicons_for_app.clone();
        let shared_history_for_close = shared_history_for_app.clone();
        cx.on_window_closed(move |cx, window_id| {
            let (removed, remaining_browser_windows, exiting_all, shared_engine) = {
                let mut inner = hub_for_close.borrow_mut();
                let Some(pos) = inner.windows.iter().position(|w| w.window_id == window_id) else {
                    return;
                };
                let entry = inner.windows.remove(pos);
                let exiting_all = inner.exiting_all;
                if !exiting_all {
                    if inner.windows.is_empty() && entry.closed_via_last_tab {
                        let empty_session = SavedSession::from_windows(vec![SavedWindowSession {
                            tabs: Vec::new(),
                            active_index: 0,
                            window: entry.snapshot.window.clone(),
                        }]);
                        if let Ok(mut guard) = inner.unsaved_session.lock() {
                            *guard = None;
                        }
                        if empty_session != inner.last_saved_session {
                            match empty_session.save_to_file(&inner.config.session_path) {
                                Ok(()) => {
                                    inner.last_saved_session = empty_session;
                                }
                                Err(err) => {
                                    warn!(
                                        %err,
                                        path = %inner.config.session_path.display(),
                                        "Failed to clear session after closing last tab"
                                    );
                                }
                            }
                        }
                    } else {
                        let to_save = if inner.windows.is_empty() {
                            let snap = if inner.persist_tab_history {
                                entry.snapshot.clone()
                            } else {
                                entry.snapshot.clone().without_tab_history()
                            };
                            SavedSession::from_windows(vec![snap])
                        } else {
                            inner.aggregate_session()
                        };
                        inner.save_session_now(to_save);
                    }
                }
                (
                    entry,
                    inner.windows.len(),
                    exiting_all,
                    inner.shared_engine.clone(),
                )
            };
            let _ = shared_engine.detach_host(removed.host_id);
            info!(
                host_id = ?removed.host_id,
                remaining = remaining_browser_windows,
                exiting_all,
                "Browser window closed"
            );
            if remaining_browser_windows == 0 {
                flush_unsaved_favicons_slot(&unsaved_fav_for_close, &favicons_path_for_close);
                flush_shared_history_slot(&shared_history_for_close, &history_path_for_close);
                quitting_for_close.store(true, Ordering::Release);
                cx.quit();
            }
        })
        .detach();

        let focus_after_restart =
            !background_test && std::env::var_os("VETRA_RESTART_FOCUS").is_some();
        let saved_windows = existing_session.all_windows();
        let windows_to_open: Vec<Option<SavedWindowSession>> =
            if initial_settings.restore_previous_tabs && !saved_windows.is_empty() {
                saved_windows.into_iter().map(Some).collect()
            } else {
                vec![None]
            };

        let mut windows_to_launch: std::collections::VecDeque<(
            Option<SavedWindowSession>,
            Vec<String>,
            ResolvedInitialWindow,
        )> = windows_to_open
            .into_iter()
            .enumerate()
            .map(|(idx, restored_win)| {
                let resolved_initial_window = if background_test && !persist_window_test {
                    ResolvedInitialWindow {
                        window_bounds: WindowBounds::Windowed(bounds(
                            point(px(-10_000.0), px(-10_000.0)),
                            size(px(DEFAULT_WINDOW_WIDTH), px(DEFAULT_WINDOW_HEIGHT)),
                        )),
                        display_id: None,
                    }
                } else {
                    let placement = restored_win
                        .as_ref()
                        .and_then(|w| w.window.as_ref())
                        .or(existing_session.window.as_ref());
                    resolve_initial_window_for_app(placement, cx)
                };
                let urls = if idx == 0 {
                    config.initial_urls.clone()
                } else {
                    vec![InternalPage::NewTab.url().to_string()]
                };
                (restored_win, urls, resolved_initial_window)
            })
            .collect();

        if let Some((first_win, first_urls, first_bounds)) = windows_to_launch.pop_front() {
            let first_task = open_browser_window(
                hub.clone(),
                first_win,
                first_urls,
                first_bounds,
                background_test,
                persist_window_test,
                focus_after_restart && windows_to_launch.is_empty(),
                false,
                cx,
            );
            if windows_to_launch.is_empty() {
                first_task.detach();
            } else {
                let hub_for_launch = hub.clone();
                cx.spawn(async move |cx| {
                    let first_hwnd = first_task.await;
                    for (restored_win, urls, resolved_initial_window) in windows_to_launch {
                        let next_task = cx.update(|app| {
                            open_browser_window(
                                hub_for_launch.clone(),
                                restored_win,
                                urls,
                                resolved_initial_window,
                                background_test,
                                persist_window_test,
                                false,
                                false,
                                app,
                            )
                        });
                        let _ = next_task.await;
                    }
                    if !background_test && focus_after_restart {
                        if let Some(hwnd_raw) = first_hwnd {
                            cx.update(|app| app.activate(true));
                            bring_restarted_window_to_front(hwnd_raw);
                        }
                    }
                })
                .detach();
            }
        }

        if !background_test {
            cx.activate(true);
        }
    });

    flush_unsaved_session_slot(&unsaved_session, &session_path_after_run);
    flush_unsaved_favicons_slot(&unsaved_favicons, &favicons_path_after_run);
    flush_shared_history_slot(&shared_history, &history_path_after_run);
    engine_rc.shutdown();
    if restart_requested.load(Ordering::Acquire) {
        spawn_detached_restart();
    }
}

fn bring_restarted_window_to_front(hwnd_raw: usize) {
    #[cfg(target_os = "windows")]
    if hwnd_raw != 0 {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            BringWindowToTop, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
            SetForegroundWindow, SetWindowPos,
        };
        let hwnd = hwnd_raw as HWND;
        unsafe {
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW;
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, flags);
            let _ = SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, flags);
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = hwnd_raw;
}

fn spawn_detached_restart() {
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(err) => {
            warn!(%err, "Failed to resolve current executable path for restart");
            return;
        }
    };
    let mut cmd = std::process::Command::new(&exe);
    cmd.env("VETRA_RESTART_FOCUS", "1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    match cmd.spawn() {
        Ok(child) => {
            #[cfg(target_os = "windows")]
            unsafe {
                use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
                let _ = AllowSetForegroundWindow(child.id());
            }
            let _ = child;
        }
        Err(err) => {
            warn!(%err, exe = %exe.display(), "Failed to spawn restarted Vetra instance");
        }
    }
}

#[derive(Clone)]
struct ClosingTabVisual {
    ghost: ClosingTabGhost,
    title: String,
    classes: Vec<&'static str>,
    favicon_opacity: f32,
    leading: TabLeadingVisual,
    favicon: Option<Arc<RenderImage>>,
}

struct VetraWindow {
    state: BrowserState,
    stylesheet: StyleSheet,
    script_engine: Option<ScriptEngine>,
    engine: Rc<dyn WebEngine>,
    host_attached: Rc<RefCell<bool>>,
    last_viewport: Rc<RefCell<ViewportRect>>,
    config: AppConfig,
    address_input: TextInputState,
    address_focused: bool,
    address_dragging: bool,
    address_caret_active_at: Instant,
    address_line: Rc<RefCell<Option<ShapedLine>>>,
    address_text_origin_x: Rc<RefCell<f32>>,
    focus_handle: FocusHandle,
    theme_dirty: Arc<AtomicBool>,
    script_dirty: Arc<AtomicBool>,
    last_script_source: String,
    settings_dirty: Arc<AtomicBool>,
    _watcher: Option<RecommendedWatcher>,
    pointer_near_top: bool,
    expanded_chrome_bottom_y: Rc<RefCell<f32>>,
    measured_tab_bar_height: Rc<Cell<f32>>,
    measured_url_bar_height: Rc<Cell<f32>>,
    tab_bar_width_sample: Rc<Cell<(f32, f32)>>,
    measured_new_tab_btn_width: Rc<Cell<f32>>,
    startup_system_window_frame: bool,
    restart_requested: Arc<AtomicBool>,
    tab_bar_scroll: ScrollHandle,
    tab_bar_smooth_scroll: SmoothScrollHandle,
    tab_scroll_buttons: RefCell<TabScrollButtonsState>,
    pending_reveal_tab: Cell<Option<TabId>>,
    tab_scroll_hold_task: Rc<RefCell<Option<gpui::Task<()>>>>,
    settings_slider_dragging: bool,
    tab_bar_slide: TabBarSlideState,
    tab_widths: Rc<RefCell<HashMap<TabId, f32>>>,
    tab_bounds: Rc<RefCell<HashMap<TabId, Bounds<Pixels>>>>,
    tab_strip_viewport_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    tab_drag: Option<TabDragState>,
    tab_drag_generation: u64,
    tab_slide_offsets: HashMap<TabId, ToolbarSlideOffset>,
    tab_slide_last_step: Option<Instant>,
    opening_tabs: HashMap<TabId, Option<Instant>>,
    closing_tabs: Vec<ClosingTabVisual>,
    reload_spin_nonce: u64,
    reload_btn_was_stop: Cell<bool>,
    reload_btn_swap_nonce: Cell<u64>,
    reload_last_anim: Cell<ReloadIconAnim>,
    window_hwnd: Arc<AtomicUsize>,
    window_scale_bits: Arc<AtomicU32>,
    settings: AppSettings,
    settings_section: SettingsSection,
    settings_search_input: TextInputState,
    settings_search_focused: bool,
    settings_search_dragging: bool,
    settings_search_caret_active_at: Instant,
    settings_search_line: Rc<RefCell<Option<ShapedLine>>>,
    settings_search_text_origin_x: Rc<RefCell<f32>>,
    history_search_input: TextInputState,
    history_search_focused: bool,
    history_search_dragging: bool,
    history_search_caret_active_at: Instant,
    history_search_line: Rc<RefCell<Option<ShapedLine>>>,
    history_search_text_origin_x: Rc<RefCell<f32>>,
    history_scroll: ScrollHandle,
    history_smooth_scroll: SmoothScrollHandle,
    history_clear_range: HistoryClearRange,
    history_selected_ids: HashSet<HistoryEntryId>,
    history_selection_anchor: Option<HistoryEntryId>,
    history_visible_limit: usize,
    shared_history: Arc<Mutex<SharedHistoryStore>>,
    history_path: PathBuf,
    observed_history_revision: u64,
    tab_active_visit: HashMap<TabId, (usize, HistoryEntryId, bool)>,
    shortcut_edit: ShortcutEditState,
    numbered_shortcuts_expanded: bool,
    prefers_overlay_scrollbars: bool,
    select_state: SelectState,
    pending_focus_address_bar: bool,
    pending_close_window: bool,
    settings_scroll: ScrollHandle,
    settings_smooth_scroll: SmoothScrollHandle,
    about_scroll: ScrollHandle,
    about_smooth_scroll: SmoothScrollHandle,
    credits_scroll: ScrollHandle,
    credits_smooth_scroll: SmoothScrollHandle,
    credits_expanded: HashSet<String>,
    menu_btn_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    menu_popup_opening: bool,
    menu_window: Option<WindowHandle<MenuPopupView>>,
    menu_popup_closed_at: Option<Instant>,
    close_confirm_opening: bool,
    close_confirm_window: Option<WindowHandle<CloseConfirmDialogView>>,
    close_confirm_scrim_hwnd: usize,
    closing_confirm_window: Option<WindowHandle<CloseConfirmDialogView>>,
    closing_confirm_scrim_cell: Option<Rc<Cell<usize>>>,
    confirmed_single_window_close: bool,
    popup_dismiss_watcher_gen: u64,
    right_pressed_tab: Option<TabId>,
    middle_pressed_tab: Option<TabId>,
    tab_context_menu_opening: bool,
    tab_context_menu_window: Option<WindowHandle<TabContextMenuView>>,
    nav_back_btn_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    nav_fwd_btn_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    right_pressed_nav: Option<NavHistoryDirection>,
    nav_press_state: Option<NavButtonPressState>,
    nav_press_generation: u64,
    nav_hold_task: Rc<RefCell<Option<gpui::Task<()>>>>,
    nav_history_menu_opening: bool,
    nav_history_menu_window: Option<WindowHandle<NavHistoryMenuView>>,
    nav_history_menu_context: Option<(Option<TabId>, NavHistoryDirection)>,
    nav_history_menu_closed_at: Option<(NavHistoryDirection, Instant)>,
    nav_history_cache: HashMap<TabId, (Vec<NavigationHistoryEntry>, Vec<NavigationHistoryEntry>)>,
    customize_toolbar_active: bool,
    customize_toolbar_started_at: Option<Instant>,
    toolbar_drag: Option<ToolbarDragState>,
    toolbar_drag_generation: u64,
    palette_drag: Option<PaletteDragState>,
    palette_drag_generation: u64,
    window_controls_drag: Option<WindowControlsDragState>,
    chrome_bar_drag: Option<ChromeBarDragState>,
    toolbar_item_bounds: HashMap<ToolbarItemKey, Rc<RefCell<Option<Bounds<Pixels>>>>>,
    toolbar_slide_offsets: HashMap<ToolbarItemKey, ToolbarSlideOffset>,
    toolbar_slide_last_step: Option<Instant>,
    toolbar_fade_ghosts: Vec<ToolbarFadeGhost>,
    toolbar_item_fade_in: HashMap<ToolbarItemKey, Instant>,
    toolbar_context_menu_opening: bool,
    toolbar_context_menu_window: Option<WindowHandle<ToolbarContextMenuView>>,
    customize_toolbar_bar_opening: bool,
    customize_toolbar_bar_window: Option<WindowHandle<CustomizeToolbarBarView>>,
    customize_toolbar_bar_hwnd: usize,
    customize_toolbar_bar_last_anchor: Option<(i32, i32, i32, i32, f32)>,
    customize_toolbar_scrim_hwnd: usize,
    customize_toolbar_scrim_last_rect: Option<ModalScrimGeometry>,
    drag_ghost_opening: bool,
    drag_ghost_window: Option<WindowHandle<ToolbarDragGhostView>>,
    drag_ghost_hwnd: usize,
    drag_ghost_item: Option<ToolbarItem>,
    drag_ghost_last_screen_pos: Option<(i32, i32, f32)>,
    right_pressed_toolbar: bool,
    fullscreen_toast_opening: bool,
    fullscreen_toast_dismissed_in_trigger: bool,
    fullscreen_toast_width_px: f32,
    fullscreen_toast_window: Option<WindowHandle<FullscreenToastView>>,
    fullscreen_dwm_animator: DwmFullscreenAnimator,
    fullscreen_transition_pending_apply: Option<bool>,
    fullscreen_transition_generation: u64,
    fullscreen_viewport_pretargeted: bool,
    saved_pre_fullscreen_geometry: Option<PreFullscreenGeometry>,
    chrome_reveal_started_at: Option<Instant>,
    tab_favicons: HashMap<TabId, Arc<RenderImage>>,
    tab_favicon_opacity: RefCell<HashMap<TabId, TabFaviconOpacityState>>,
    favicon_cache: FaviconCache,
    favicons_path: PathBuf,
    favicons_dirty_since: Option<Instant>,
    unsaved_favicons: Arc<Mutex<Option<FaviconCache>>>,
    fullscreen: FullscreenState,
    applied_window_fullscreen: bool,
    applied_fullscreen_was_html5: bool,
    viewport_guard: Rc<RefCell<ViewportTransitionGuard>>,
    background_test_saved_window: Arc<Mutex<Option<SavedWin32Placement>>>,
    tracked_window_placement: Option<SavedWindowPlacement>,
    last_saved_session: SavedSession,
    pending_session: SavedSession,
    session_dirty_since: Option<Instant>,
    window_hub: Rc<RefCell<WindowHub>>,
    host_id: EngineHostId,
    last_sweep: Instant,
    last_window_title: String,
}

impl VetraWindow {
    #[allow(clippy::too_many_arguments)]
    fn new(
        window_hub: Rc<RefCell<WindowHub>>,
        host_id: EngineHostId,
        tab_id_allocator: Arc<AtomicU64>,
        restored_window: Option<SavedWindowSession>,
        engine_rc: Rc<dyn WebEngine>,
        quitting: Arc<AtomicBool>,
        restart_requested: Arc<AtomicBool>,
        unsaved_favicons: Arc<Mutex<Option<FaviconCache>>>,
        shared_history: Arc<Mutex<SharedHistoryStore>>,
        config: AppConfig,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let stylesheet = load_stylesheet_file(&config.theme_path);
        let settings = AppSettings::load_from_file(&config.settings_path);
        let startup_system_window_frame = settings.system_window_frame;
        cx.set_reduce_motion(should_reduce_motion(&settings));
        let mut state = BrowserState::with_tab_id_allocator(Default::default(), tab_id_allocator);
        state.set_language(settings.language);
        let existing_disk_session =
            SavedSession::load_from_file(&config.session_path).unwrap_or_default();
        let initial_window_hint = restored_window
            .as_ref()
            .and_then(|w| w.window.clone())
            .or_else(|| existing_disk_session.window.clone());
        let initial_tracked_window_placement = if initial_window_hint.is_some()
            || !should_persist_window_bounds()
            || is_background_test_mode()
        {
            initial_window_hint
        } else {
            let sampled = sample_window_placement_state(window, false);
            let display_uuid = window
                .display(cx)
                .and_then(|d| d.uuid().ok())
                .map(|u| u.to_string());
            next_tracked_window_placement(None, sampled, display_uuid)
        };
        let favicons_path = favicons_cache_path(&config.session_path);
        let history_path = history_file_path(&config.session_path);
        let favicon_cache = populate_initial_tabs_from_window(
            &mut state,
            &settings,
            &config.session_path,
            &config.initial_urls,
            restored_window.as_ref(),
        );
        let observed_history_revision = shared_history.lock().map(|g| g.revision).unwrap_or(1);
        let now_init = Instant::now();
        let mut initial_tab_favicons = HashMap::new();
        let mut initial_favicon_opacity = HashMap::new();
        for tab in &state.tabs {
            if let Some(ref png) = tab.favicon_png
                && let Some(render_img) = decode_favicon_render_image(png, cx)
            {
                let is_unloaded = tab.lifecycle == TabLifecycle::Unloaded;
                initial_tab_favicons.insert(tab.id, render_img);
                initial_favicon_opacity.insert(
                    tab.id,
                    TabFaviconOpacityState::new_settled(is_unloaded, now_init),
                );
            }
        }
        let initial_session = SavedSession::from_windows(vec![build_persisted_window_session(
            &state,
            initial_tracked_window_placement.clone(),
            &settings,
        )]);
        let session_dirty_since = if initial_session != existing_disk_session {
            Some(Instant::now())
        } else {
            None
        };

        let initial_addr = state
            .active_tab()
            .map(address_bar_text_for_tab)
            .unwrap_or_default();

        apply_initial_auto_hide(&mut state, &settings);
        let mut script_engine = match ScriptEngine::new() {
            Ok(se) => Some(se),
            Err(err) => {
                warn!(%err, "Failed to initialize QuickJS");
                None
            }
        };

        let mut last_script_source = String::new();
        if let Some(ref mut se) = script_engine
            && let Ok(src) = std::fs::read_to_string(&config.script_path)
        {
            match se.load_script(&src) {
                Ok(cmds) => {
                    for cmd in cmds {
                        if let BrowserCommand::Log { level, message } = cmd {
                            emit_script_log(level, &message);
                        }
                    }
                }
                Err(err) => {
                    warn!(%err, "Failed to execute init.js");
                }
            }
            last_script_source = src;
        }

        let initial_shortcuts =
            collect_intercepted_shortcuts(&settings.shortcuts, script_engine.as_ref());
        let _ = engine_rc.set_intercepted_shortcuts(&initial_shortcuts);

        let theme_dirty = Arc::new(AtomicBool::new(false));
        let script_dirty = Arc::new(AtomicBool::new(false));
        let settings_dirty = Arc::new(AtomicBool::new(false));
        let watcher = start_file_watcher(
            config.theme_path.clone(),
            config.script_path.clone(),
            config.settings_path.clone(),
            theme_dirty.clone(),
            script_dirty.clone(),
            settings_dirty.clone(),
        );

        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);

        cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                let mut changed = this.select_state.dismiss();
                if this.is_any_popup_menu_open(cx) {
                    this.close_all_popup_menus(cx);
                    changed = true;
                }
                if changed {
                    cx.notify();
                }
            }
        })
        .detach();

        cx.observe_window_bounds(window, |this, window, cx| {
            this.refresh_tracked_window_placement(window, cx);
            this.stage_unsaved_session_snapshot(Instant::now());
            if *this.host_attached.borrow() && this.is_fullscreen() {
                let win_phys = window_physical_size(window);
                let candidate = ViewportRect {
                    x: 0,
                    y: 0,
                    width: win_phys.0,
                    height: win_phys.1,
                };
                if let Some(rect) = this.viewport_guard.borrow_mut().filter_canvas_viewport(
                    win_phys,
                    candidate,
                    Instant::now(),
                ) && *this.last_viewport.borrow() != rect
                {
                    *this.last_viewport.borrow_mut() = rect;
                    let _ = this.engine.set_viewport(rect);
                }
            }
        })
        .detach();

        let weak_for_close = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            let allow_close = weak_for_close
                .update(cx, |this, cx| {
                    let (open_count, exiting_all) = {
                        let hub = this.window_hub.borrow();
                        (hub.windows.len(), hub.exiting_all)
                    };
                    if this.confirmed_single_window_close || exiting_all || open_count <= 1 {
                        this.close_close_confirm_dialog(cx);
                        this.prepare_for_window_close(window, cx);
                        true
                    } else {
                        this.open_close_confirm_dialog(window, cx);
                        false
                    }
                })
                .unwrap_or(true);
            allow_close
        });

        let initial_window_title =
            format_window_title(state.active_tab().map(|t| t.title.as_str()));
        window.set_window_title(&initial_window_title);

        let host_attached = Rc::new(RefCell::new(false));
        let last_viewport = Rc::new(RefCell::new(ViewportRect::default()));
        let viewport_guard = Rc::new(RefCell::new(ViewportTransitionGuard::default()));
        let window_hwnd = Arc::new(AtomicUsize::new(raw_window_hwnd_usize(window)));
        #[cfg(target_os = "windows")]
        if !startup_system_window_frame {
            ensure_window_controls_diag_hook(window_hwnd.load(Ordering::Relaxed));
        }
        let window_scale_bits = Arc::new(AtomicU32::new(window.scale_factor().to_bits()));

        let pump_wake = PumpWakeSignal::new();
        engine_rc.set_pump_wake_signal(Some(pump_wake.clone()));

        // Event-driven UI/engine pump loop (woken in <1ms by `PumpWakeSignal` on CEF IPC
        // or queued `EngineOp`s, with a 16ms idle ceiling for hot-reload and tab unload).
        // Pump the engine OUTSIDE `this.update_in` so Win32 messages dispatched by CEF
        // cannot re-enter GPUI while `App` is mutably borrowed.
        let engine_for_pump = engine_rc.clone();
        let hwnd_for_pump = window_hwnd.clone();
        let scale_for_pump = window_scale_bits.clone();
        let pump_wake_for_loop = pump_wake;
        cx.spawn_in(window, async move |this, cx| {
            const MAX_PUMP_INTERVAL: Duration = Duration::from_millis(16);
            let bg_executor = cx.background_executor().clone();
            loop {
                wait_for_next_pump_turn(&pump_wake_for_loop, &bg_executor, MAX_PUMP_INTERVAL).await;
                if quitting.load(Ordering::Acquire) {
                    break;
                }
                pump_wake_for_loop.begin_tick();
                engine_for_pump.tick();
                pump_wake_for_loop.end_tick();
                if quitting.load(Ordering::Acquire) {
                    break;
                }
                let leave_poll = poll_client_cursor_logical(
                    hwnd_for_pump.load(Ordering::Relaxed),
                    f32::from_bits(scale_for_pump.load(Ordering::Relaxed)),
                );
                let keep_going = this.update_in(cx, |view, window, cx| {
                    view.on_tick(leave_poll, window, cx);
                });
                if keep_going.is_err() {
                    break;
                }
            }
            engine_for_pump.set_pump_wake_signal(None);
        })
        .detach();

        let initial_now = Instant::now();
        let initial_tab_bar_visible = state.is_panel_visible("tab-bar");
        let initial_active_tab = state.active_tab;

        Self {
            state,
            stylesheet,
            script_engine,
            engine: engine_rc,
            host_attached,
            last_viewport,
            config,
            address_input: TextInputState::new(initial_addr),
            address_focused: false,
            address_dragging: false,
            address_caret_active_at: initial_now,
            address_line: Rc::new(RefCell::new(None)),
            address_text_origin_x: Rc::new(RefCell::new(0.0)),
            focus_handle,
            theme_dirty,
            script_dirty,
            last_script_source,
            settings_dirty,
            _watcher: watcher,
            pointer_near_top: false,
            expanded_chrome_bottom_y: Rc::new(RefCell::new(DEFAULT_EXPANDED_CHROME_BOTTOM_Y)),
            measured_tab_bar_height: Rc::new(Cell::new(DEFAULT_TAB_BAR_HEIGHT_PX)),
            measured_url_bar_height: Rc::new(Cell::new(DEFAULT_URL_BAR_HEIGHT_PX)),
            tab_bar_width_sample: Rc::new(Cell::new((0.0, 0.0))),
            measured_new_tab_btn_width: Rc::new(Cell::new(0.0)),
            startup_system_window_frame,
            restart_requested,
            tab_bar_scroll: ScrollHandle::new(),
            tab_bar_smooth_scroll: new_smooth_scroll_handle(),
            tab_scroll_buttons: RefCell::new(TabScrollButtonsState::new(initial_now)),
            pending_reveal_tab: Cell::new(initial_active_tab),
            tab_scroll_hold_task: Rc::new(RefCell::new(None)),
            settings_slider_dragging: false,
            tab_bar_slide: TabBarSlideState::new(initial_tab_bar_visible, initial_now),
            tab_widths: Rc::new(RefCell::new(HashMap::new())),
            tab_bounds: Rc::new(RefCell::new(HashMap::new())),
            tab_strip_viewport_bounds: Rc::new(RefCell::new(None)),
            tab_drag: None,
            tab_drag_generation: 0,
            tab_slide_offsets: HashMap::new(),
            tab_slide_last_step: None,
            opening_tabs: HashMap::new(),
            closing_tabs: Vec::new(),
            reload_spin_nonce: 0,
            reload_btn_was_stop: Cell::new(false),
            reload_btn_swap_nonce: Cell::new(0),
            reload_last_anim: Cell::new(ReloadIconAnim::None),
            window_hwnd,
            window_scale_bits,
            settings,
            settings_section: SettingsSection::default(),
            settings_search_input: TextInputState::new(""),
            settings_search_focused: false,
            settings_search_dragging: false,
            settings_search_caret_active_at: initial_now,
            settings_search_line: Rc::new(RefCell::new(None)),
            settings_search_text_origin_x: Rc::new(RefCell::new(0.0)),
            history_search_input: TextInputState::new(""),
            history_search_focused: false,
            history_search_dragging: false,
            history_search_caret_active_at: initial_now,
            history_search_line: Rc::new(RefCell::new(None)),
            history_search_text_origin_x: Rc::new(RefCell::new(0.0)),
            history_scroll: ScrollHandle::new(),
            history_smooth_scroll: new_smooth_scroll_handle(),
            history_clear_range: HistoryClearRange::default(),
            history_selected_ids: HashSet::new(),
            history_selection_anchor: None,
            history_visible_limit: HISTORY_PAGE_INITIAL_LIMIT,
            shared_history,
            history_path,
            observed_history_revision,
            tab_active_visit: HashMap::new(),
            shortcut_edit: ShortcutEditState::Idle,
            numbered_shortcuts_expanded: false,
            prefers_overlay_scrollbars: system_prefers_overlay_scrollbars(),
            select_state: SelectState::new(),
            pending_focus_address_bar: false,
            pending_close_window: false,
            settings_scroll: ScrollHandle::new(),
            settings_smooth_scroll: new_smooth_scroll_handle(),
            about_scroll: ScrollHandle::new(),
            about_smooth_scroll: new_smooth_scroll_handle(),
            credits_scroll: ScrollHandle::new(),
            credits_smooth_scroll: new_smooth_scroll_handle(),
            credits_expanded: HashSet::new(),
            menu_btn_bounds: Rc::new(RefCell::new(None)),
            menu_popup_opening: false,
            menu_window: None,
            menu_popup_closed_at: None,
            close_confirm_opening: false,
            close_confirm_window: None,
            close_confirm_scrim_hwnd: 0,
            closing_confirm_window: None,
            closing_confirm_scrim_cell: None,
            confirmed_single_window_close: false,
            popup_dismiss_watcher_gen: 0,
            right_pressed_tab: None,
            middle_pressed_tab: None,
            tab_context_menu_opening: false,
            tab_context_menu_window: None,
            nav_back_btn_bounds: Rc::new(RefCell::new(None)),
            nav_fwd_btn_bounds: Rc::new(RefCell::new(None)),
            right_pressed_nav: None,
            nav_press_state: None,
            nav_press_generation: 0,
            nav_hold_task: Rc::new(RefCell::new(None)),
            nav_history_menu_opening: false,
            nav_history_menu_window: None,
            nav_history_menu_context: None,
            nav_history_menu_closed_at: None,
            nav_history_cache: HashMap::new(),
            customize_toolbar_active: false,
            customize_toolbar_started_at: None,
            toolbar_drag: None,
            toolbar_drag_generation: 0,
            palette_drag: None,
            palette_drag_generation: 0,
            window_controls_drag: None,
            chrome_bar_drag: None,
            toolbar_item_bounds: HashMap::new(),
            toolbar_slide_offsets: HashMap::new(),
            toolbar_slide_last_step: None,
            toolbar_fade_ghosts: Vec::new(),
            toolbar_item_fade_in: HashMap::new(),
            toolbar_context_menu_opening: false,
            toolbar_context_menu_window: None,
            customize_toolbar_bar_opening: false,
            customize_toolbar_bar_window: None,
            customize_toolbar_bar_hwnd: 0,
            customize_toolbar_bar_last_anchor: None,
            customize_toolbar_scrim_hwnd: 0,
            customize_toolbar_scrim_last_rect: None,
            drag_ghost_opening: false,
            drag_ghost_window: None,
            drag_ghost_hwnd: 0,
            drag_ghost_item: None,
            drag_ghost_last_screen_pos: None,
            right_pressed_toolbar: false,
            fullscreen_toast_opening: false,
            fullscreen_toast_dismissed_in_trigger: false,
            fullscreen_toast_width_px: 280.0,
            fullscreen_toast_window: None,
            fullscreen_dwm_animator: DwmFullscreenAnimator::new(!is_background_test_mode()),
            fullscreen_transition_pending_apply: None,
            fullscreen_transition_generation: 0,
            fullscreen_viewport_pretargeted: false,
            saved_pre_fullscreen_geometry: None,
            chrome_reveal_started_at: None,
            tab_favicons: initial_tab_favicons,
            tab_favicon_opacity: RefCell::new(initial_favicon_opacity),
            favicon_cache,
            favicons_path,
            favicons_dirty_since: None,
            unsaved_favicons,
            fullscreen: FullscreenState::default(),
            applied_window_fullscreen: false,
            applied_fullscreen_was_html5: false,
            viewport_guard,
            background_test_saved_window: Arc::new(Mutex::new(None)),
            tracked_window_placement: initial_tracked_window_placement,
            last_saved_session: existing_disk_session,
            pending_session: initial_session,
            session_dirty_since,
            window_hub,
            host_id,
            last_sweep: Instant::now(),
            last_window_title: initial_window_title,
        }
    }

    fn active_web_tab_id(&self) -> Option<TabId> {
        self.state
            .active_tab()
            .filter(|tab| !tab.is_internal() && tab.lifecycle != TabLifecycle::Unloaded)
            .map(|tab| tab.id)
    }

    fn is_fullscreen(&self) -> bool {
        self.fullscreen.is_active(self.active_web_tab_id())
    }

    fn reconcile_content_fullscreen_with_active_tab(&mut self) {
        let active_web = self.active_web_tab_id();
        for (tab_id, will_resize) in self.fullscreen.reconcile_active_web_tab(active_web) {
            let _ = self.engine.exit_fullscreen(tab_id, will_resize);
        }
    }

    fn pretarget_fullscreen_viewport(&mut self, desired: bool, window: &Window, cx: &App) {
        let now = Instant::now();
        let current_win_phys = window_physical_size(window);
        let pretargeted_viewport = if desired {
            let current_vp = *self.last_viewport.borrow();
            window_monitor_physical_size(window, cx).and_then(|monitor_phys| {
                self.viewport_guard.borrow_mut().begin_enter_fullscreen(
                    current_win_phys,
                    current_vp,
                    monitor_phys,
                    now,
                )
            })
        } else {
            self.viewport_guard
                .borrow_mut()
                .begin_exit_fullscreen(current_win_phys, now)
        };
        if let Some(target_rect) = pretargeted_viewport
            && *self.host_attached.borrow()
            && *self.last_viewport.borrow() != target_rect
        {
            tracing::debug!(desired, ?target_rect, "fs_anim ui pretarget_viewport");
            *self.last_viewport.borrow_mut() = target_rect;
            let _ = self.engine.set_viewport(target_rect);
        }
    }

    fn apply_window_fullscreen_now(
        &mut self,
        desired: bool,
        open_toast_now: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let hwnd_raw = {
            let cached = self.window_hwnd.load(Ordering::Relaxed);
            if cached != 0 {
                cached
            } else {
                let fresh = raw_window_hwnd_usize(window);
                if fresh != 0 {
                    self.window_hwnd.store(fresh, Ordering::Relaxed);
                }
                fresh
            }
        };

        if is_background_test_mode() {
            let saved_slot = self.background_test_saved_window.clone();
            cx.foreground_executor()
                .spawn(async move {
                    apply_background_test_window_fullscreen(hwnd_raw, desired, &saved_slot);
                })
                .detach();
        } else {
            let notify_taskbar = !desired || open_toast_now;
            tracing::debug!(
                desired,
                open_toast_now,
                notify_taskbar,
                "fs_anim ui apply_window_fullscreen_now"
            );
            window.toggle_fullscreen();
            cx.foreground_executor()
                .spawn(async move {
                    finalize_win32_fullscreen_transition(hwnd_raw, desired, notify_taskbar);
                })
                .detach();
        }

        // Pre-target the post-transition viewport right behind the foreground window-resize task
        // so parent and child HWNDs resize in lockstep without intermediate pre-WM_SIZE layouts.
        // Skip if already pre-targeted when the opaque HTML5 scrim covered the windowed frame.
        if !desired || !self.fullscreen_viewport_pretargeted {
            self.pretarget_fullscreen_viewport(desired, window, cx);
        }
        self.fullscreen_viewport_pretargeted = false;
        if !desired {
            self.close_fullscreen_toast(cx);
        } else if open_toast_now {
            let is_content_fs = self
                .fullscreen
                .is_tab_content_fullscreen(self.active_web_tab_id());
            self.open_fullscreen_toast(is_content_fs, false, window, cx);
        }
        cx.notify();
    }

    /// Fullscreen state used for GPUI chrome layout/rendering. While a DWM transition is waiting
    /// for `freeze_hwnd` to cover the monitor before applying the Win32 toggle, keep rendering the
    /// previous chrome state so tabs/URL bar do not flash in front of the freeze capture.
    fn visual_fullscreen(&self) -> bool {
        match self.fullscreen_transition_pending_apply {
            Some(pending_desired) => !pending_desired,
            None => self.is_fullscreen(),
        }
    }

    fn try_start_fullscreen_dwm_transition(
        &mut self,
        desired: bool,
        style: DwmTransitionStyle,
        hwnd_raw: usize,
        generation: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if cx.reduce_motion() || is_background_test_mode() {
            return false;
        }
        let Some(main_window_handle) = Window::window_handle(window).downcast::<VetraWindow>()
        else {
            return false;
        };
        let Some(geom) = query_window_visual_geometry(hwnd_raw) else {
            return false;
        };
        let mon_rect = geom.monitor_rect;
        let full_rel = mon_rect.relative_to(mon_rect);

        let (from_rect, to_rect, source_rect) = if desired {
            self.saved_pre_fullscreen_geometry = Some(PreFullscreenGeometry {
                client_rect: geom.visible_rect,
                monitor_rect: mon_rect,
            });
            (
                geom.visible_rect.relative_to(mon_rect),
                full_rel,
                geom.source_rect,
            )
        } else {
            let target_rel = self
                .saved_pre_fullscreen_geometry
                .filter(|saved| saved.monitor_rect == mon_rect)
                .map(|saved| saved.client_rect.relative_to(mon_rect))
                .unwrap_or(full_rel);
            (full_rel, target_rel, None)
        };

        let (scrim_opaque_tx, scrim_opaque_rx) =
            if desired && style == DwmTransitionStyle::ScrimZoom {
                let (tx, rx) = std::sync::mpsc::sync_channel::<()>(1);
                (Some(tx), Some(rx))
            } else {
                (None, None)
            };
        let (apply_tx, apply_rx) = std::sync::mpsc::sync_channel::<()>(1);
        let (done_tx, done_rx) = std::sync::mpsc::sync_channel::<()>(1);

        let theme_bg: gpui::Rgba = UiPalette::from_stylesheet(&self.stylesheet)
            .window_bg
            .into();
        let scrim_color_rgb = (
            (theme_bg.r.clamp(0.0, 1.0) * 255.0).round() as u8,
            (theme_bg.g.clamp(0.0, 1.0) * 255.0).round() as u8,
            (theme_bg.b.clamp(0.0, 1.0) * 255.0).round() as u8,
        );

        let started = self.fullscreen_dwm_animator.start(DwmTransitionRequest {
            generation,
            main_hwnd_raw: hwnd_raw,
            monitor_rect: mon_rect,
            from_rect,
            to_rect,
            source_rect,
            entering: desired,
            style,
            scrim_color_rgb,
            on_scrim_opaque: scrim_opaque_tx.map(|tx| {
                Box::new(move || {
                    let _ = tx.try_send(());
                }) as Box<dyn FnOnce() + Send + 'static>
            }),
            on_apply_fullscreen: Box::new(move || {
                let _ = apply_tx.try_send(());
            }),
            on_complete: Box::new(move || {
                let _ = done_tx.try_send(());
            }),
        });
        if !started {
            return false;
        }

        self.fullscreen_transition_pending_apply = Some(desired);
        self.fullscreen_viewport_pretargeted = false;

        cx.spawn(async move |_, cx| {
            if let Some(scrim_opaque_rx) = scrim_opaque_rx {
                let opaque_res = cx
                    .background_executor()
                    .spawn(async move { scrim_opaque_rx.recv() })
                    .await;
                if opaque_res.is_ok() {
                    cx.update(|app| {
                        let _ = main_window_handle.update(app, |this, win, cx| {
                            if this.fullscreen_transition_generation != generation
                                || this.fullscreen_viewport_pretargeted
                            {
                                return;
                            }
                            this.pretarget_fullscreen_viewport(true, win, cx);
                            this.fullscreen_viewport_pretargeted = true;
                        });
                    });
                }
            }

            let apply_res = cx
                .background_executor()
                .spawn(async move { apply_rx.recv() })
                .await;
            if apply_res.is_ok() {
                cx.update(|app| {
                    let _ = main_window_handle.update(app, |this, win, cx| {
                        if this.fullscreen_transition_generation != generation {
                            return;
                        }
                        if let Some(pending) = this.fullscreen_transition_pending_apply.take() {
                            this.apply_window_fullscreen_now(pending, false, win, cx);
                        }
                    });
                });
            }

            let done_res = cx
                .background_executor()
                .spawn(async move { done_rx.recv() })
                .await;
            if done_res.is_ok() {
                cx.update(|app| {
                    let _ = main_window_handle.update(app, |this, win, cx| {
                        if this.fullscreen_transition_generation != generation {
                            return;
                        }
                        if let Some(pending) = this.fullscreen_transition_pending_apply.take() {
                            this.apply_window_fullscreen_now(pending, false, win, cx);
                        }
                        if desired && this.is_fullscreen() {
                            #[cfg(target_os = "windows")]
                            {
                                cx.foreground_executor()
                                    .spawn(async move {
                                        if hwnd_raw != 0 {
                                            notify_windows_taskbar_fullscreen(
                                                hwnd_raw as windows_sys::Win32::Foundation::HWND,
                                                true,
                                            );
                                        }
                                    })
                                    .detach();
                            }
                            let is_content_fs = this
                                .fullscreen
                                .is_tab_content_fullscreen(this.active_web_tab_id());
                            this.open_fullscreen_toast(is_content_fs, false, win, cx);
                        }
                    });
                });
            }
        })
        .detach();

        true
    }

    fn sync_window_fullscreen(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let desired = self.is_fullscreen();
        if desired == self.applied_window_fullscreen {
            return false;
        }

        // If an earlier transition is still in flight, cancel it and flush any deferred Win32
        // toggle before starting the opposite transition.
        self.fullscreen_dwm_animator.cancel();
        if let Some(pending_desired) = self.fullscreen_transition_pending_apply.take() {
            self.apply_window_fullscreen_now(pending_desired, false, window, cx);
        }

        self.applied_window_fullscreen = desired;
        let use_scrim_zoom = if desired {
            let is_html5 = self
                .fullscreen
                .is_tab_content_fullscreen(self.active_web_tab_id());
            self.applied_fullscreen_was_html5 = is_html5;
            is_html5
        } else {
            let was_html5 = self.applied_fullscreen_was_html5;
            self.applied_fullscreen_was_html5 = false;
            was_html5
        };
        let transition_style = if use_scrim_zoom {
            DwmTransitionStyle::ScrimZoom
        } else {
            DwmTransitionStyle::Morph
        };
        let generation = self.fullscreen_dwm_animator.next_generation();
        self.fullscreen_transition_generation = generation;

        if desired {
            self.chrome_reveal_started_at = None;
            self.select_state.dismiss();
            self.address_focused = false;
            self.address_dragging = false;
            if let Some(existing) = self.menu_window.take() {
                let _ = existing.update(cx, |_, win, _| {
                    win.remove_window();
                });
            }
            self.menu_popup_opening = false;
            if self.pointer_near_top {
                self.pointer_near_top = false;
                if self.settings.auto_hide_tabs {
                    self.state.set_panel_visible("tab-bar", false);
                }
            }
        } else {
            self.chrome_reveal_started_at = None;
        }

        let hwnd_raw = {
            let cached = self.window_hwnd.load(Ordering::Relaxed);
            if cached != 0 {
                cached
            } else {
                let fresh = raw_window_hwnd_usize(window);
                if fresh != 0 {
                    self.window_hwnd.store(fresh, Ordering::Relaxed);
                }
                fresh
            }
        };

        if !self.try_start_fullscreen_dwm_transition(
            desired,
            transition_style,
            hwnd_raw,
            generation,
            window,
            cx,
        ) {
            if !desired {
                self.chrome_reveal_started_at = (!cx.reduce_motion()).then(Instant::now);
            }
            self.apply_window_fullscreen_now(desired, true, window, cx);
        }
        true
    }

    fn sync_window_title(&mut self, window: &mut Window) {
        let desired = format_window_title(self.state.active_tab().map(|t| t.title.as_str()));
        if self.last_window_title != desired {
            window.set_window_title(&desired);
            self.last_window_title = desired;
        }
    }

    fn on_tick(
        &mut self,
        leave_poll: Option<ClientCursorPoll>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut needs_redraw = false;

        if let Some(existing) = self.menu_window
            && !cx
                .windows()
                .iter()
                .any(|win| win.window_id() == existing.window_id())
        {
            self.menu_window = None;
            needs_redraw = true;
        }

        if let Some(existing) = self.fullscreen_toast_window
            && !cx
                .windows()
                .iter()
                .any(|win| win.window_id() == existing.window_id())
        {
            self.fullscreen_toast_window = None;
        }

        if self.applied_window_fullscreen {
            let is_content_fs = self
                .fullscreen
                .is_tab_content_fullscreen(self.active_web_tab_id());
            if let Some(toast) = self.fullscreen_toast_window {
                let mut updated_width = None;
                let _ = toast.update(cx, |view, win, cx| {
                    updated_width = view.set_content_fullscreen(is_content_fs, win, cx);
                });
                if let Some(new_w) = updated_width {
                    self.fullscreen_toast_width_px = new_w;
                }
                let toast_w = self.fullscreen_toast_width_px;
                let in_keep_zone = leave_poll.is_some_and(|p| {
                    p.app_foreground
                        && is_fullscreen_toast_keep_zone(
                            p.x,
                            p.y,
                            p.client_width,
                            p.client_height,
                            toast_w,
                        )
                });
                let _ = toast.update(cx, |view, win, cx| {
                    view.set_cursor_in_keep_zone(in_keep_zone, win, cx);
                });
            } else if !self.fullscreen_toast_opening
                && let Some(p) = leave_poll
                && p.app_foreground
            {
                let fs_key = self
                    .settings
                    .shortcuts
                    .primary_display(ShortcutAction::ToggleFullscreen);
                let copy =
                    fullscreen_toast_copy(self.settings.language, is_content_fs, fs_key.as_deref());
                let toast_w = measure_fullscreen_toast_width(&copy, window);
                let in_trigger = is_fullscreen_top_center_trigger(
                    p.x,
                    p.y,
                    p.client_width,
                    p.client_height,
                    toast_w,
                );
                if !in_trigger {
                    self.fullscreen_toast_dismissed_in_trigger = false;
                } else if !self.fullscreen_toast_dismissed_in_trigger {
                    self.open_fullscreen_toast(is_content_fs, true, window, cx);
                }
            }
        } else if self.pointer_near_top && !window.is_window_hovered() {
            let menu_open = self.is_any_popup_menu_open(cx);
            let near_top = if let Some(p) = leave_poll {
                next_top_edge_state(
                    self.pointer_near_top,
                    TopEdgePointerSample::LeavePoll {
                        x: p.x,
                        y: p.y,
                        client_width: p.client_width,
                    },
                    *self.expanded_chrome_bottom_y.borrow(),
                    menu_open,
                )
            } else {
                menu_open
            };
            if self.update_pointer_near_top(near_top) {
                needs_redraw = true;
            }
        }

        // 1. Drain engine events (tick already ran outside App borrow).
        let events = self.engine.drain_events();

        for ev in events {
            match ev {
                EngineEvent::UrlChanged { tab_id, url } => {
                    let mut origin_changed = false;
                    let updated = if let Some(tab) = self.state.tab_mut(tab_id)
                        && !tab.is_internal()
                    {
                        origin_changed = tab.set_url(url.clone());
                        true
                    } else {
                        false
                    };
                    if origin_changed {
                        self.refresh_tab_cached_favicon(tab_id, Some(cx));
                    }
                    if updated {
                        self.record_or_redirect_tab_visit(tab_id, &url, Instant::now());
                        if self.state.active_tab == Some(tab_id) && !self.address_focused {
                            self.address_input.set_text(url);
                        }
                        needs_redraw = true;
                    }
                }
                EngineEvent::TitleChanged { tab_id, title } => {
                    if !title.is_empty()
                        && let Some(tab) = self.state.tab_mut(tab_id)
                        && !tab.is_internal()
                    {
                        tab.title = title.clone();
                        tab.update_current_nav_title(&title);
                        let tab_url = tab.url.clone();
                        self.update_recorded_tab_visit_title(
                            tab_id,
                            &tab_url,
                            &title,
                            Instant::now(),
                        );
                        needs_redraw = true;
                    }
                }
                EngineEvent::LoadingStateChanged {
                    tab_id,
                    is_loading,
                    can_go_back: _engine_can_go_back,
                    can_go_forward: _engine_can_go_forward,
                } => {
                    if let Some(tab) = self.state.tab_mut(tab_id)
                        && !tab.is_internal()
                        && tab.lifecycle != TabLifecycle::Unloaded
                    {
                        let loading_changed = tab.is_loading != is_loading;
                        if loading_changed {
                            tab.is_loading = is_loading;
                            debug!("Tab {tab_id:?} loading={is_loading}");
                            needs_redraw = true;
                        }
                        if !is_loading {
                            if let Some(slot) = self.tab_active_visit.get_mut(&tab_id) {
                                slot.2 = true;
                            }
                        }
                        let _ = self.engine.request_history(tab_id);
                    }
                }
                EngineEvent::HistoryEntriesReceived {
                    tab_id,
                    back,
                    current,
                    forward,
                } => {
                    let mut ordered: Vec<TabHistoryItem> =
                        Vec::with_capacity(back.len() + 1 + forward.len());
                    for entry in back.iter().rev() {
                        ordered.push(TabHistoryItem {
                            url: entry.url.clone(),
                            title: entry.title.clone(),
                        });
                    }
                    let cur_idx = ordered.len();
                    if let Some(ref cur) = current {
                        ordered.push(TabHistoryItem {
                            url: cur.url.clone(),
                            title: cur.title.clone(),
                        });
                    } else if let Some(tab) = self.state.tabs.iter().find(|t| t.id == tab_id)
                        && !tab.is_internal()
                        && !tab.url.is_empty()
                    {
                        ordered.push(TabHistoryItem {
                            url: tab.url.clone(),
                            title: tab.title.clone(),
                        });
                    }
                    for entry in &forward {
                        ordered.push(TabHistoryItem {
                            url: entry.url.clone(),
                            title: entry.title.clone(),
                        });
                    }
                    self.nav_history_cache.insert(tab_id, (back, forward));
                    if !ordered.is_empty() {
                        let prev_state = self
                            .state
                            .tabs
                            .iter()
                            .find(|t| t.id == tab_id)
                            .map(|t| (t.url.clone(), t.can_go_back, t.can_go_forward));
                        let mut reconciled_item = None;
                        if let Some(tab) = self.state.tab_mut(tab_id) {
                            tab.reconcile_engine_history(&ordered, cur_idx);
                            if let Some(slot) = self.tab_active_visit.get_mut(&tab_id)
                                && !slot.2
                            {
                                slot.0 = tab.nav_index;
                            }
                            reconciled_item = tab.nav_entries.get(tab.nav_index).cloned();
                        }
                        if let Some(item) = reconciled_item
                            && !item.title.is_empty()
                            && item.title != item.url
                        {
                            self.update_recorded_tab_visit_title(
                                tab_id,
                                &item.url,
                                &item.title,
                                Instant::now(),
                            );
                        }
                        if let Some((prev_url, prev_back, prev_fwd)) = prev_state {
                            let post_state =
                                self.state.tabs.iter().find(|t| t.id == tab_id).map(|t| {
                                    (
                                        t.url != prev_url,
                                        address_bar_text_for_tab(t),
                                        t.can_go_back != prev_back || t.can_go_forward != prev_fwd,
                                    )
                                });
                            if let Some((url_changed, addr_text, nav_changed)) = post_state {
                                if url_changed {
                                    self.refresh_tab_cached_favicon(tab_id, Some(cx));
                                    if self.state.active_tab == Some(tab_id)
                                        && !self.address_focused
                                    {
                                        self.address_input.set_text(addr_text);
                                    }
                                }
                                if url_changed || nav_changed {
                                    needs_redraw = true;
                                }
                            }
                        }
                    }
                    if let Some((Some(menu_tab_id), dir)) = self.nav_history_menu_context
                        && menu_tab_id == tab_id
                        && let Some(handle) = self.nav_history_menu_window
                    {
                        let entries = self.build_nav_history_menu_entries(tab_id, dir, cx);
                        let new_h = compute_nav_history_menu_height(entries.len());
                        let mut hwnd_info = None;
                        let _ = handle.update(cx, |view, win, cx| {
                            view.set_entries(entries, cx);
                            hwnd_info = Some((raw_window_hwnd_usize(win), win.scale_factor()));
                        });
                        if let Some((hwnd_raw, sf)) = hwnd_info {
                            resize_popup_hwnd(hwnd_raw, NAV_HISTORY_MENU_WIDTH, new_h, sf);
                        }
                    }
                }
                EngineEvent::FaviconChanged { tab_id, png_bytes } => {
                    let is_web_tab = self
                        .state
                        .tab_mut(tab_id)
                        .is_some_and(|tab| !tab.is_internal());
                    if is_web_tab {
                        match png_bytes {
                            Some(bytes) => {
                                if let Some(render_img) = decode_favicon_render_image(&bytes, cx) {
                                    let arc_bytes: Arc<[u8]> = Arc::from(bytes);
                                    let mut tab_url = None;
                                    let mut is_unloaded = false;
                                    if let Some(tab) = self.state.tab_mut(tab_id) {
                                        tab.favicon_png = Some(arc_bytes.clone());
                                        tab_url = Some(tab.url.clone());
                                        is_unloaded = tab.lifecycle == TabLifecycle::Unloaded;
                                    }
                                    let had_favicon =
                                        self.tab_favicons.insert(tab_id, render_img).is_some();
                                    if !had_favicon {
                                        self.tab_favicon_opacity.borrow_mut().insert(
                                            tab_id,
                                            TabFaviconOpacityState::new_entering(
                                                is_unloaded,
                                                Instant::now(),
                                                cx.reduce_motion(),
                                            ),
                                        );
                                    }
                                    if let Some(url) = tab_url
                                        && self.favicon_cache.insert(&url, arc_bytes)
                                    {
                                        self.stage_unsaved_favicons_snapshot(Instant::now());
                                    }
                                    debug!(?tab_id, "Updated tab favicon");
                                    needs_redraw = true;
                                }
                            }
                            None => {
                                if let Some(tab) = self.state.tab_mut(tab_id) {
                                    tab.favicon_png = None;
                                }
                                self.tab_favicon_opacity.borrow_mut().remove(&tab_id);
                                if self.tab_favicons.remove(&tab_id).is_some() {
                                    needs_redraw = true;
                                }
                            }
                        }
                    }
                }
                EngineEvent::FullscreenChanged { tab_id, fullscreen } => {
                    let active_web = self.active_web_tab_id();
                    if let Some((reject_tab, will_resize)) = self
                        .fullscreen
                        .on_content_fullscreen_changed(tab_id, fullscreen, active_web)
                    {
                        let _ = self.engine.exit_fullscreen(reject_tab, will_resize);
                    } else {
                        debug!(?tab_id, fullscreen, "Tab HTML5 fullscreen changed");
                    }
                    needs_redraw = true;
                }
                EngineEvent::FullscreenExitRequested { tab_id } => {
                    let active_web = self.active_web_tab_id();
                    let (exit_tab, will_resize) = self.fullscreen.request_exit_content_fullscreen(
                        tab_id,
                        active_web,
                        Instant::now(),
                    );
                    let _ = self.engine.exit_fullscreen(exit_tab, will_resize);
                    needs_redraw = true;
                }
                EngineEvent::HotkeyIntercepted { shortcut } => {
                    if let ShortcutEditState::Recording {
                        action,
                        replace_index,
                    } = self.shortcut_edit
                    {
                        match self.settings.shortcuts.assign_shortcut(
                            action,
                            replace_index,
                            &shortcut,
                            false,
                        ) {
                            Ok(()) => {
                                self.shortcut_edit = ShortcutEditState::Idle;
                                self.persist_and_sync_shortcuts(cx);
                            }
                            Err(conflicting_action) => {
                                self.shortcut_edit = ShortcutEditState::Conflict {
                                    action,
                                    conflicting_action,
                                    pending: PendingShortcutOp::Assign {
                                        replace_index,
                                        shortcut,
                                    },
                                };
                            }
                        }
                        needs_redraw = true;
                    } else if self.handle_browser_shortcut(&shortcut, window, cx) {
                        needs_redraw = true;
                    }
                }
            }
        }

        // 2. Hot-reload theme.css
        if self.theme_dirty.swap(false, Ordering::AcqRel) {
            self.stylesheet = load_stylesheet_file(&self.config.theme_path);
            self.tab_bar_width_sample.set((0.0, 0.0));
            self.measured_new_tab_btn_width.set(0.0);
            self.sync_dialog_palettes(cx);
            info!("Hot-reloaded theme.css");
            needs_redraw = true;
        }

        // 3. Hot-reload init.js (deduplicate duplicate Win32 file-watcher notifications for the
        //    same write so `init.js` does not execute twice in a row).
        if self.script_dirty.swap(false, Ordering::AcqRel)
            && let Ok(src) = std::fs::read_to_string(&self.config.script_path)
            && src != self.last_script_source
            && let Some(ref mut se) = self.script_engine
        {
            self.last_script_source = src.clone();
            match se.load_script(&src) {
                Ok(cmds) => {
                    self.apply_script_commands(cmds);
                    self.sync_intercepted_shortcuts();
                    info!("Hot-reloaded init.js");
                }
                Err(err) => {
                    warn!(%err, "Failed to hot-reload init.js");
                }
            }
            needs_redraw = true;
        }

        // 3b. Hot-reload settings.cfg (e.g. edited after revealing via Settings link)
        if !self.settings_slider_dragging
            && self.settings_dirty.swap(false, Ordering::AcqRel)
            && let Ok(raw) = std::fs::read_to_string(&self.config.settings_path)
            && !raw.trim().is_empty()
        {
            let loaded = AppSettings::parse(&raw);
            if loaded != self.settings {
                self.apply_loaded_settings(loaded, cx);
                info!("Hot-reloaded settings.cfg");
                needs_redraw = true;
            }
        }

        // 4. Periodic idle tab unload sweep (every 5 seconds when automatic unload is enabled).
        let now = Instant::now();
        if self.state.unload_policy.enabled
            && now.saturating_duration_since(self.last_sweep) >= Duration::from_secs(5)
        {
            self.last_sweep = now;
            let unloaded = self.state.sweep_idle_tabs(now);
            if !unloaded.is_empty() {
                for id in &unloaded {
                    let _ = self.engine.unload_tab(*id);
                }
                needs_redraw = true;
            }
        }

        if self.fullscreen.expire_pending_exits(now) {
            needs_redraw = true;
        }
        self.opening_tabs.retain(|_, opened_at| {
            opened_at.is_none_or(|t| now.saturating_duration_since(t) < TAB_OPEN_PRUNE_AFTER)
        });
        self.reconcile_content_fullscreen_with_active_tab();
        if self.sync_window_fullscreen(window, cx) {
            needs_redraw = true;
        }
        self.sync_window_title(window);
        self.sync_session_persistence(now, false);
        self.sync_favicons_persistence(now, false);
        if self.sync_history_persistence(now, false) {
            needs_redraw = true;
        }

        if needs_redraw {
            cx.notify();
        }
    }

    fn refresh_tracked_window_placement(&mut self, window: &Window, cx: &App) {
        if !should_persist_window_bounds() {
            return;
        }
        let in_fullscreen = self.is_fullscreen()
            || self.applied_window_fullscreen
            || self.fullscreen_transition_pending_apply.is_some();
        let sampled = sample_window_placement_state(window, in_fullscreen);
        let display_uuid = window
            .display(cx)
            .and_then(|d| d.uuid().ok())
            .map(|u| u.to_string());
        if let Some(next) = next_tracked_window_placement(
            self.tracked_window_placement.as_ref(),
            sampled,
            display_uuid,
        ) {
            self.tracked_window_placement = Some(next);
        }
    }

    fn current_window_session(&self) -> SavedWindowSession {
        build_persisted_window_session(
            &self.state,
            self.tracked_window_placement.clone(),
            &self.settings,
        )
    }

    fn stage_unsaved_session_snapshot(&mut self, now: Instant) {
        let mine = self.current_window_session();
        let current = {
            let mut hub = self.window_hub.borrow_mut();
            if hub.exiting_all {
                return;
            }
            hub.update_window_snapshot(self.host_id, mine.clone());
            let agg = if hub.windows.is_empty() {
                SavedSession::from_windows(vec![mine])
            } else {
                hub.aggregate_session()
            };
            hub.stage_aggregate_unsaved(agg.clone());
            agg
        };
        if current != self.pending_session {
            self.pending_session = current.clone();
            if current == self.window_hub.borrow().last_saved_session {
                self.session_dirty_since = None;
            } else {
                self.session_dirty_since.get_or_insert(now);
            }
        }
    }

    fn sync_session_persistence(&mut self, now: Instant, force: bool) {
        self.stage_unsaved_session_snapshot(now);

        let exiting_all = self.window_hub.borrow().exiting_all;
        if exiting_all {
            return;
        }
        if let Some(since) = self.session_dirty_since
            && (force || now.saturating_duration_since(since) >= SESSION_SAVE_DEBOUNCE)
        {
            self.session_dirty_since = None;
            let mut hub = self.window_hub.borrow_mut();
            let agg = hub.aggregate_session();
            hub.save_session_now(agg.clone());
            self.last_saved_session = agg;
        }
    }

    fn stage_unsaved_favicons_snapshot(&mut self, now: Instant) {
        self.favicons_dirty_since.get_or_insert(now);
        if let Ok(mut guard) = self.unsaved_favicons.lock() {
            *guard = Some(self.favicon_cache.clone());
        }
    }

    fn sync_favicons_persistence(&mut self, now: Instant, force: bool) {
        if let Some(since) = self.favicons_dirty_since
            && (force || now.saturating_duration_since(since) >= SESSION_SAVE_DEBOUNCE)
        {
            self.favicons_dirty_since = None;
            if let Ok(mut guard) = self.unsaved_favicons.lock() {
                *guard = None;
            }
            if let Err(err) = self.favicon_cache.save_to_file(&self.favicons_path) {
                warn!(
                    %err,
                    path = %self.favicons_path.display(),
                    "Failed to save favicon cache"
                );
            }
        }
    }

    fn sync_history_persistence(&mut self, now: Instant, force: bool) -> bool {
        let mut rev_changed = false;
        if let Ok(mut guard) = self.shared_history.lock() {
            if guard.revision != self.observed_history_revision {
                self.observed_history_revision = guard.revision;
                rev_changed = true;
            }
            guard.flush_if_due(&self.history_path, now, force);
        }
        rev_changed
            && self.state.active_tab().and_then(|t| t.internal_page())
                == Some(InternalPage::History)
    }

    fn refresh_tab_cached_favicon(&mut self, tab_id: TabId, cx: Option<&mut App>) {
        let url_opt = self
            .state
            .tabs
            .iter()
            .find(|t| t.id == tab_id && !t.is_internal())
            .map(|t| (t.url.clone(), t.lifecycle == TabLifecycle::Unloaded));
        let Some((url, is_unloaded)) = url_opt else {
            self.tab_favicons.remove(&tab_id);
            self.tab_favicon_opacity.borrow_mut().remove(&tab_id);
            return;
        };
        if let Some(bytes) = self.favicon_cache.get(&url) {
            if let Some(tab) = self.state.tab_mut(tab_id) {
                tab.favicon_png = Some(bytes.clone());
            }
            if let Some(app_cx) = cx
                && let Some(render_img) = decode_favicon_render_image(&bytes, app_cx)
            {
                self.tab_favicons.insert(tab_id, render_img);
                self.tab_favicon_opacity.borrow_mut().insert(
                    tab_id,
                    TabFaviconOpacityState::new_settled(is_unloaded, Instant::now()),
                );
                return;
            }
        }
        self.tab_favicons.remove(&tab_id);
        self.tab_favicon_opacity.borrow_mut().remove(&tab_id);
    }

    fn record_or_redirect_tab_visit(&mut self, tab_id: TabId, url: &str, now_instant: Instant) {
        if self.settings.history_retention == HistoryRetention::Never
            || !is_recordable_history_url(url)
        {
            return;
        }
        let (nav_idx, title) = self
            .state
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .map(|t| {
                let known_title = t
                    .nav_entries
                    .get(t.nav_index)
                    .filter(|entry| entry.url == url && entry.title != url)
                    .map(|entry| entry.title.clone())
                    .or_else(|| (t.url == url && t.title != url).then(|| t.title.clone()))
                    .unwrap_or_default();
                (t.nav_index, known_title)
            })
            .unwrap_or((0, String::new()));
        let now_ms = current_unix_ms();
        let existing_in_flight = self
            .tab_active_visit
            .get(&tab_id)
            .copied()
            .filter(|&(prev_nav_idx, _, finished)| prev_nav_idx == nav_idx && !finished);

        let mut recorded_id = None;
        if let Ok(mut guard) = self.shared_history.lock() {
            if let Some((_, prev_entry_id, _)) = existing_in_flight {
                recorded_id = guard
                    .history
                    .update_entry_redirect_url(prev_entry_id, url, now_ms);
            }
            if recorded_id.is_none() {
                recorded_id = guard.history.record_visit(
                    url,
                    &title,
                    now_ms,
                    self.settings.history_retention,
                );
            }
            if recorded_id.is_some() {
                guard.mark_dirty(now_instant);
                self.observed_history_revision = guard.revision;
            }
        }
        if let Some(id) = recorded_id {
            self.tab_active_visit.insert(tab_id, (nav_idx, id, false));
        }
    }

    fn update_recorded_tab_visit_title(
        &mut self,
        tab_id: TabId,
        url: &str,
        title: &str,
        now_instant: Instant,
    ) {
        let Some(&(_, entry_id, _)) = self.tab_active_visit.get(&tab_id) else {
            return;
        };
        if let Ok(mut guard) = self.shared_history.lock()
            && guard.history.update_entry_title(entry_id, url, title)
        {
            guard.mark_dirty(now_instant);
            self.observed_history_revision = guard.revision;
        }
    }

    fn sync_active_tab_with_engine(&mut self) {
        sync_active_tab_to_engine(
            &self.state,
            self.engine.as_ref(),
            *self.host_attached.borrow(),
        );
    }

    fn activate_tab(&mut self, id: TabId, cx: &mut Context<Self>) {
        self.activate_tab_with_load_policy(id, self.settings.auto_load_unloaded_tabs, cx);
    }

    fn activate_tab_with_load_policy(
        &mut self,
        id: TabId,
        auto_load_unloaded: bool,
        cx: &mut Context<Self>,
    ) {
        if matches!(self.shortcut_edit, ShortcutEditState::Recording { .. }) {
            self.shortcut_edit = ShortcutEditState::Idle;
        }
        let outcome = TabSwitchCtx {
            state: &mut self.state,
            select_state: &mut self.select_state,
            address_input: &mut self.address_input,
            address_focused: &mut self.address_focused,
            address_dragging: &mut self.address_dragging,
            pending_reveal_tab: &self.pending_reveal_tab,
            engine: self.engine.as_ref(),
            host_attached: *self.host_attached.borrow(),
            script_engine: &mut self.script_engine,
        }
        .activate_with_policy(id, auto_load_unloaded);
        if outcome.switched {
            self.shortcut_edit = ShortcutEditState::Idle;
            self.reconcile_content_fullscreen_with_active_tab();
            if !outcome.script_commands.is_empty() {
                self.apply_script_commands(outcome.script_commands);
            }
            self.sync_session_persistence(Instant::now(), false);
        }
        if outcome.needs_notify {
            cx.notify();
        }
    }

    fn record_closing_tab(&mut self, id: TabId) {
        if !self.settings.animations {
            self.opening_tabs.remove(&id);
            self.tab_widths.borrow_mut().remove(&id);
            return;
        }
        if let Some((idx, tab)) = self.state.tabs.iter().enumerate().find(|(_, t)| t.id == id) {
            let is_active = self.state.active_tab == Some(id);
            let is_unloaded = tab.lifecycle == TabLifecycle::Unloaded;
            let classes = tab_css_classes(tab, is_active);
            let leading = resolve_tab_leading_visual(tab, self.tab_favicons.contains_key(&id));
            let favicon = self.tab_favicons.get(&id).cloned();
            let favicon_opacity = self.tab_favicon_opacity.borrow().get(&id).map_or(
                if is_unloaded {
                    TAB_UNLOADED_FAVICON_OPACITY
                } else {
                    1.0
                },
                |s| s.current_opacity(),
            );
            let initial_width_px = self
                .tab_widths
                .borrow()
                .get(&id)
                .copied()
                .unwrap_or(self.settings.tab_max_width_px as f32)
                .max(36.0);
            let gap_px = self
                .stylesheet
                .resolve(Some("tab-bar"), &[])
                .gap
                .unwrap_or(6.0);

            if self.closing_tabs.len() >= MAX_CLOSING_TAB_GHOSTS {
                self.closing_tabs.remove(0);
            }
            self.closing_tabs.push(ClosingTabVisual {
                ghost: ClosingTabGhost {
                    id,
                    visual_index: idx,
                    initial_width_px,
                    gap_px,
                    started_at: Instant::now(),
                },
                title: tab.title.clone(),
                classes,
                favicon_opacity,
                leading,
                favicon,
            });
        }
        self.opening_tabs.remove(&id);
        self.tab_widths.borrow_mut().remove(&id);
    }

    fn open_new_tab(&mut self, url: String, cx: &mut Context<Self>) {
        self.open_new_tab_after(None, url, cx);
    }

    fn open_new_tab_after(&mut self, after_id: Option<TabId>, url: String, cx: &mut Context<Self>) {
        let id = self.state.open_tab_after(after_id, url, false);
        if self.settings.animations {
            self.opening_tabs.insert(id, None);
        }
        self.activate_tab_with_load_policy(id, true, cx);
    }

    fn duplicate_tab_ui(&mut self, source_id: TabId, cx: &mut Context<Self>) {
        let Some(new_id) = self.state.duplicate_tab(source_id, false) else {
            return;
        };
        if let Some(existing_favicon) = self.tab_favicons.get(&source_id).cloned() {
            self.tab_favicons.insert(new_id, existing_favicon);
            self.tab_favicon_opacity.borrow_mut().insert(
                new_id,
                TabFaviconOpacityState::new_settled(false, Instant::now()),
            );
        }
        if self.settings.animations {
            self.opening_tabs.insert(new_id, None);
        }
        self.activate_tab_with_load_policy(new_id, true, cx);
    }

    fn reload_or_load_tab(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        let Some((is_internal, is_unloaded, url)) =
            self.state.tabs.iter().find(|t| t.id == tab_id).map(|t| {
                (
                    t.is_internal(),
                    t.lifecycle == TabLifecycle::Unloaded,
                    t.url.clone(),
                )
            })
        else {
            return;
        };
        if is_internal {
            return;
        }
        let is_active = self.state.active_tab == Some(tab_id);
        if is_active && self.settings.animations {
            self.reload_spin_nonce = self.reload_spin_nonce.wrapping_add(1);
            self.reload_last_anim
                .set(ReloadIconAnim::Spin(self.reload_spin_nonce));
        }
        if let Some(slot) = self.tab_active_visit.get_mut(&tab_id) {
            slot.2 = true;
        }
        if is_unloaded {
            if let Some(tab) = self.state.tab_mut(tab_id) {
                tab.begin_engine_session();
            }
            let evicted = self.state.load_tab_in_place(tab_id).unwrap_or_default();
            for dead_id in evicted {
                self.fullscreen.forget_tab(dead_id);
                let _ = self.engine.unload_tab(dead_id);
            }
            if is_active {
                self.sync_active_tab_with_engine();
            } else if *self.host_attached.borrow() {
                let _ = self.engine.ensure_tab_loaded(tab_id, &url);
            }
        } else {
            self.record_or_redirect_tab_visit(tab_id, &url, Instant::now());
            let _ = self.engine.reload(tab_id);
        }
        cx.notify();
    }

    fn stop_tab_loading(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        let Some(tab) = self.state.tab_mut(tab_id) else {
            return;
        };
        if tab.is_internal() || tab.lifecycle == TabLifecycle::Unloaded {
            return;
        }
        if tab.is_loading {
            tab.is_loading = false;
            debug!(?tab_id, "Stopped tab loading");
        }
        let _ = self.engine.stop_load(tab_id);
        cx.notify();
    }

    fn unload_single_tab(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        if !self.state.unload_tab(tab_id) {
            return;
        }
        self.fullscreen.forget_tab(tab_id);
        let _ = self.engine.unload_tab(tab_id);
        if self.state.active_tab == Some(tab_id) {
            self.reconcile_content_fullscreen_with_active_tab();
            self.sync_active_tab_with_engine();
        }
        debug!(?tab_id, "Manually unloaded tab");
        cx.notify();
    }

    fn unload_other_tabs_ui(&mut self, keep_id: TabId, cx: &mut Context<Self>) {
        let unloaded = self.state.unload_other_tabs(keep_id);
        if unloaded.is_empty() {
            return;
        }
        for dead_id in &unloaded {
            self.fullscreen.forget_tab(*dead_id);
            let _ = self.engine.unload_tab(*dead_id);
        }
        if self
            .state
            .active_tab
            .is_some_and(|active| unloaded.contains(&active))
        {
            self.reconcile_content_fullscreen_with_active_tab();
            self.sync_active_tab_with_engine();
        }
        debug!(
            keep_tab_id = ?keep_id,
            count = unloaded.len(),
            "Manually unloaded other tabs"
        );
        cx.notify();
    }

    fn finish_bulk_close_sync(&mut self, prev_active: Option<TabId>, cx: &mut Context<Self>) {
        let switched = prev_active != self.state.active_tab;
        if switched {
            self.select_state.dismiss();
            self.pending_reveal_tab.set(self.state.active_tab);
            if let Some(tab) = self.state.active_tab() {
                self.address_input.set_text(address_bar_text_for_tab(tab));
                self.address_focused = false;
                self.address_dragging = false;
            }
            self.sync_active_tab_with_engine();
            if let Some(active_id) = self.state.active_tab
                && let Some(ref mut se) = self.script_engine
                && let Ok(cmds) = se.emit_event(BrowserEvent::TabActivated(active_id.0))
                && !cmds.is_empty()
            {
                self.apply_script_commands(cmds);
            }
        }
        self.reconcile_content_fullscreen_with_active_tab();
        self.sync_session_persistence(Instant::now(), false);
        cx.notify();
    }

    fn close_other_tabs_ui(&mut self, keep_id: TabId, cx: &mut Context<Self>) {
        if !self.state.tabs.iter().any(|t| t.id == keep_id) {
            return;
        }
        let victims: Vec<TabId> = self
            .state
            .tabs
            .iter()
            .filter(|t| t.id != keep_id)
            .map(|t| t.id)
            .collect();
        if victims.is_empty() {
            return;
        }
        for id in &victims {
            self.record_closing_tab(*id);
            self.tab_favicons.remove(id);
            self.tab_favicon_opacity.borrow_mut().remove(id);
            self.fullscreen.forget_tab(*id);
            let _ = self.engine.unload_tab(*id);
        }
        let prev_active = self.state.active_tab;
        let _ = self
            .state
            .close_other_tabs(keep_id, self.settings.auto_load_unloaded_tabs);
        self.finish_bulk_close_sync(prev_active, cx);
    }

    fn close_tabs_to_right_ui(&mut self, anchor_id: TabId, cx: &mut Context<Self>) {
        let Some(idx) = self.state.tabs.iter().position(|t| t.id == anchor_id) else {
            return;
        };
        let victims: Vec<TabId> = self.state.tabs[(idx + 1)..].iter().map(|t| t.id).collect();
        if victims.is_empty() {
            return;
        }
        for id in &victims {
            self.record_closing_tab(*id);
            self.tab_favicons.remove(id);
            self.tab_favicon_opacity.borrow_mut().remove(id);
            self.fullscreen.forget_tab(*id);
            let _ = self.engine.unload_tab(*id);
        }
        let prev_active = self.state.active_tab;
        let _ = self
            .state
            .close_tabs_to_right(anchor_id, self.settings.auto_load_unloaded_tabs);
        self.finish_bulk_close_sync(prev_active, cx);
    }

    fn execute_tab_context_action(
        &mut self,
        tab_id: TabId,
        action: TabContextAction,
        cx: &mut Context<Self>,
    ) {
        match action {
            TabContextAction::NewTabRight => {
                self.open_new_tab_after(Some(tab_id), InternalPage::NewTab.url().to_string(), cx);
                self.pending_focus_address_bar = true;
            }
            TabContextAction::Reload => {
                self.reload_or_load_tab(tab_id, cx);
            }
            TabContextAction::Duplicate => {
                self.duplicate_tab_ui(tab_id, cx);
            }
            TabContextAction::CopyAddress => {
                if let Some(url) = self
                    .state
                    .tabs
                    .iter()
                    .find(|t| t.id == tab_id)
                    .map(|t| t.url.trim().to_string())
                    && !url.is_empty()
                {
                    cx.write_to_clipboard(ClipboardItem::new_string(url));
                }
            }
            TabContextAction::UnloadTab => {
                self.unload_single_tab(tab_id, cx);
            }
            TabContextAction::UnloadOtherTabs => {
                self.unload_other_tabs_ui(tab_id, cx);
            }
            TabContextAction::CloseTab => {
                self.close_tab(tab_id, cx);
            }
            TabContextAction::CloseOtherTabs => {
                self.close_other_tabs_ui(tab_id, cx);
            }
            TabContextAction::CloseTabsToRight => {
                self.close_tabs_to_right_ui(tab_id, cx);
            }
            TabContextAction::CustomizeToolbar => {
                self.set_customize_toolbar_active(!self.customize_toolbar_active, cx);
            }
        }
    }

    fn open_internal_tab(&mut self, page: InternalPage, cx: &mut Context<Self>) {
        if let Some(existing_id) = self
            .state
            .tabs
            .iter()
            .find(|t| t.internal_page() == Some(page))
            .map(|t| t.id)
        {
            self.pending_reveal_tab.set(Some(existing_id));
            self.activate_tab(existing_id, cx);
            cx.notify();
        } else {
            self.open_new_tab(page.url().to_string(), cx);
        }
    }

    fn close_tab(&mut self, id: TabId, cx: &mut Context<Self>) {
        self.shortcut_edit = ShortcutEditState::Idle;
        self.record_closing_tab(id);
        self.tab_active_visit.remove(&id);
        self.tab_favicons.remove(&id);
        self.tab_favicon_opacity.borrow_mut().remove(&id);
        self.tab_bounds.borrow_mut().remove(&id);
        self.tab_slide_offsets.remove(&id);
        if self.tab_drag.is_some_and(|d| d.tab_id == id) {
            self.tab_drag = None;
            self.tab_drag_generation = self.tab_drag_generation.wrapping_add(1);
        }
        self.fullscreen.forget_tab(id);
        if self.state.tabs.len() <= 1 && self.state.tabs.iter().any(|t| t.id == id) {
            let _ = self.engine.unload_tab(id);
            self.confirmed_single_window_close = true;
            self.close_current_window(true, cx);
            return;
        }
        let outcome = TabSwitchCtx {
            state: &mut self.state,
            select_state: &mut self.select_state,
            address_input: &mut self.address_input,
            address_focused: &mut self.address_focused,
            address_dragging: &mut self.address_dragging,
            pending_reveal_tab: &self.pending_reveal_tab,
            engine: self.engine.as_ref(),
            host_attached: *self.host_attached.borrow(),
            script_engine: &mut self.script_engine,
        }
        .close_and_sync_with_policy(id, self.settings.auto_load_unloaded_tabs);
        if let Some(outcome) = outcome {
            self.reconcile_content_fullscreen_with_active_tab();
            if !outcome.script_commands.is_empty() {
                self.apply_script_commands(outcome.script_commands);
            }
            self.sync_session_persistence(Instant::now(), false);
            if outcome.needs_notify {
                cx.notify();
            }
        }
    }

    fn close_current_window(&self, from_last_tab: bool, cx: &mut Context<Self>) {
        let handle = {
            let mut hub = self.window_hub.borrow_mut();
            hub.windows
                .iter_mut()
                .find(|entry| entry.host_id == self.host_id)
                .map(|entry| {
                    if from_last_tab {
                        entry.closed_via_last_tab = true;
                    }
                    entry.handle
                })
        };
        if let Some(handle) = handle {
            cx.spawn(async move |_, cx| {
                let _ = handle.update(cx, |_, win, _| {
                    win.remove_window();
                });
            })
            .detach();
        }
    }

    fn take_closing_confirm_modal_parts(
        &mut self,
    ) -> (Option<WindowHandle<CloseConfirmDialogView>>, usize) {
        let win = self.closing_confirm_window.take();
        let scrim = self
            .closing_confirm_scrim_cell
            .take()
            .map(|c| c.replace(0))
            .unwrap_or(0);
        (win, scrim)
    }

    fn finish_closing_confirm_modal_immediately(&mut self, cx: &mut Context<Self>) {
        let (closing_win, closing_scrim) = self.take_closing_confirm_modal_parts();
        if let Some(handle) = closing_win {
            let _ = handle.update(cx, |view, win, _| {
                view.disarm_exit_callback();
                win.remove_window();
            });
        }
        if closing_scrim != 0 {
            cx.foreground_executor()
                .spawn(async move {
                    destroy_dimming_scrim_hwnd(closing_scrim);
                })
                .detach();
        }
    }

    fn close_close_confirm_dialog(&mut self, cx: &mut Context<Self>) {
        self.close_confirm_opening = false;
        let parent_hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        let active_scrim = std::mem::replace(&mut self.close_confirm_scrim_hwnd, 0);
        let active_win = self.close_confirm_window.take();
        let (closing_win, closing_scrim) = self.take_closing_confirm_modal_parts();

        set_window_enabled(parent_hwnd_raw, true);
        if active_scrim != 0 {
            destroy_dimming_scrim_hwnd(active_scrim);
        }
        if closing_scrim != 0 {
            destroy_dimming_scrim_hwnd(closing_scrim);
        }
        if let Some(existing) = active_win {
            let _ = existing.update(cx, |view, win, _| {
                view.disarm_exit_callback();
                win.remove_window();
            });
        }
        if let Some(closing) = closing_win {
            let _ = closing.update(cx, |view, win, _| {
                view.disarm_exit_callback();
                win.remove_window();
            });
        }
    }

    fn dismiss_modal_confirm_dialog(&mut self, cx: &mut Context<Self>) {
        self.close_confirm_opening = false;
        let parent_hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        let scrim_hwnd = std::mem::replace(&mut self.close_confirm_scrim_hwnd, 0);
        let Some(modal_handle) = self.close_confirm_window.take() else {
            if scrim_hwnd != 0 {
                cx.foreground_executor()
                    .spawn(async move {
                        set_window_enabled(parent_hwnd_raw, true);
                        destroy_dimming_scrim_hwnd(scrim_hwnd);
                    })
                    .detach();
            } else {
                cx.foreground_executor()
                    .spawn(async move {
                        set_window_enabled(parent_hwnd_raw, true);
                    })
                    .detach();
            }
            return;
        };

        let bg_test = is_background_test_mode();
        let should_animate = self.settings.animations && !bg_test;
        let (prev_closing_win, prev_closing_scrim) = self.take_closing_confirm_modal_parts();
        if let Some(prev) = prev_closing_win {
            let _ = prev.update(cx, |view, win, _| {
                view.disarm_exit_callback();
                win.remove_window();
            });
        }

        if !should_animate {
            cx.spawn(async move |_, cx| {
                set_window_enabled(parent_hwnd_raw, true);
                if prev_closing_scrim != 0 {
                    destroy_dimming_scrim_hwnd(prev_closing_scrim);
                }
                if scrim_hwnd != 0 {
                    destroy_dimming_scrim_hwnd(scrim_hwnd);
                }
                let _ = modal_handle.update(cx, |view, win, _| {
                    view.disarm_exit_callback();
                    win.remove_window();
                });
            })
            .detach();
            return;
        }

        let scrim_cell = Rc::new(Cell::new(scrim_hwnd));
        let scrim_cell_for_done = scrim_cell.clone();
        let weak_this = cx.entity().downgrade();
        let on_done: Rc<dyn Fn(&mut App)> = Rc::new(move |app: &mut App| {
            let finished_scrim = scrim_cell_for_done.replace(0);
            let weak = weak_this.clone();
            app.spawn(async move |cx| {
                if finished_scrim != 0 {
                    destroy_dimming_scrim_hwnd(finished_scrim);
                }
                let _ = weak.update(cx, |this, _| {
                    let matches = this
                        .closing_confirm_scrim_cell
                        .as_ref()
                        .is_some_and(|c| c.get() == 0);
                    if matches {
                        this.closing_confirm_scrim_cell = None;
                        this.closing_confirm_window = None;
                    }
                });
            })
            .detach();
        });

        self.closing_confirm_window = Some(modal_handle);
        self.closing_confirm_scrim_cell = Some(scrim_cell.clone());

        cx.spawn(async move |this, cx| {
            if prev_closing_scrim != 0 {
                destroy_dimming_scrim_hwnd(prev_closing_scrim);
            }
            let (started, popup_hwnd) = modal_handle
                .update(cx, |view, win, cx| {
                    view.begin_exit_animation(scrim_hwnd, on_done, win, cx)
                })
                .unwrap_or((false, 0));

            if started {
                prepare_modal_exit_hwnds(parent_hwnd_raw, scrim_hwnd, popup_hwnd, bg_test);
            } else {
                set_window_enabled(parent_hwnd_raw, true);
                let leftover = scrim_cell.replace(0);
                if leftover != 0 {
                    destroy_dimming_scrim_hwnd(leftover);
                }
                let _ = modal_handle.update(cx, |view, win, _| {
                    view.disarm_exit_callback();
                    win.remove_window();
                });
                let _ = this.update(cx, |view, _| {
                    let matches = view
                        .closing_confirm_scrim_cell
                        .as_ref()
                        .is_some_and(|c| c.get() == 0);
                    if matches {
                        view.closing_confirm_scrim_cell = None;
                        view.closing_confirm_window = None;
                    }
                });
            }
        })
        .detach();
    }

    fn open_modal_confirm_dialog(
        &mut self,
        spec: ModalConfirmSpec,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.close_confirm_opening {
            return;
        }
        if let Some(existing) = self.close_confirm_window {
            let alive = existing
                .update(cx, |view, win, cx| {
                    win.activate_window();
                    view.focus_dialog(win, cx);
                })
                .is_ok();
            if alive {
                return;
            }
            self.close_confirm_window = None;
        }
        self.close_all_popup_menus(cx);
        self.select_state.dismiss();
        self.finish_closing_confirm_modal_immediately(cx);

        let reduce_motion = !self.settings.animations;

        let parent_bounds = window.bounds();
        let parent_vp = window.viewport_size();
        let parent_hwnd_raw = raw_window_hwnd_usize(window);
        let parent_scale = window.scale_factor();
        let parent_w = f32::from(parent_vp.width);
        let parent_h = f32::from(parent_vp.height);
        let dlg_w = CLOSE_CONFIRM_DIALOG_WIDTH;
        let dlg_h = CLOSE_CONFIRM_DIALOG_HEIGHT;
        let local_x = ((parent_w - dlg_w) * 0.5).max(0.0);
        let local_y = ((parent_h - dlg_h) * 0.5).max(0.0);
        let popup_x = f32::from(parent_bounds.origin.x) + local_x;
        let popup_y = f32::from(parent_bounds.origin.y) + local_y;
        let popup_bounds = bounds(point(px(popup_x), px(popup_y)), size(px(dlg_w), px(dlg_h)));
        let anchor_screen_px =
            client_point_to_screen_px(parent_hwnd_raw, local_x, local_y, parent_scale);
        let client_origin_px = client_point_to_screen_px(parent_hwnd_raw, 0.0, 0.0, parent_scale);
        let client_w_px = (parent_w * parent_scale).round().max(1.0) as i32;
        let client_h_px = (parent_h * parent_scale).round().max(1.0) as i32;
        let system_window_frame = self.startup_system_window_frame;
        let is_fullscreen = self.is_fullscreen() || window.is_fullscreen();

        self.close_confirm_opening = true;
        let palette = UiPalette::from_stylesheet(&self.stylesheet);
        let bg_test = is_background_test_mode();
        let open_task = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(popup_bounds)),
                titlebar: None,
                focus: !bg_test,
                show: false,
                kind: WindowKind::PopUp,
                is_resizable: false,
                is_minimizable: false,
                window_background: WindowBackgroundAppearance::Transparent,
                app_id: Some("vetra-dialog".to_string()),
                ..Default::default()
            },
            move |win, cx| cx.new(|cx| CloseConfirmDialogView::new(palette, spec, win, cx)),
        );

        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, parent_scale));
                let (scrim_x_px, scrim_y_px) = client_origin_px.unwrap_or((
                    (f32::from(parent_bounds.origin.x) * sf).round() as i32,
                    (f32::from(parent_bounds.origin.y) * sf).round() as i32,
                ));
                let fallback_scrim_rect = fullscreen_anim::PhysicalRect {
                    left: scrim_x_px,
                    top: scrim_y_px,
                    width: client_w_px,
                    height: client_h_px,
                };
                let scrim_geom = query_modal_scrim_geometry(
                    parent_hwnd_raw,
                    fallback_scrim_rect,
                    sf,
                    system_window_frame,
                    is_fullscreen,
                );
                let scrim_hwnd =
                    ensure_dimming_scrim_hwnd(0, parent_hwnd_raw, DimmingScrimInput::Block);
                let initial_scrim_factor = if reduce_motion { 255 } else { 0 };
                present_dimming_scrim_hwnd_with_factor(
                    scrim_hwnd,
                    scrim_geom,
                    MODAL_SCRIM_ALPHA,
                    initial_scrim_factor,
                    bg_test,
                );
                let (target_x_px, target_y_px) = anchor_screen_px
                    .unwrap_or(((popup_x * sf).round() as i32, (popup_y * sf).round() as i32));
                let initial_y_px = target_y_px
                    + (ModalOverlayDriver::initial_y_offset_px(reduce_motion) * sf).round() as i32;
                configure_owned_modal_dialog_hwnd(
                    popup_hwnd,
                    parent_hwnd_raw,
                    target_x_px,
                    initial_y_px,
                    dlg_w,
                    dlg_h,
                    sf,
                    bg_test,
                );
                if !bg_test {
                    set_window_enabled(parent_hwnd_raw, false);
                }
                let _ = handle.update(cx, |view, win, cx| {
                    view.attach_host_overlay(
                        popup_hwnd,
                        scrim_hwnd,
                        target_x_px,
                        target_y_px,
                        sf,
                        bg_test,
                        cx,
                    );
                    if !bg_test {
                        win.activate_window();
                        view.focus_dialog(win, cx);
                    }
                    win.refresh();
                    cx.notify();
                });
                let attached = this
                    .update(cx, |view, _| {
                        view.close_confirm_opening = false;
                        view.close_confirm_scrim_hwnd = scrim_hwnd;
                        view.close_confirm_window = Some(handle);
                    })
                    .is_ok();
                if !attached {
                    set_window_enabled(parent_hwnd_raw, true);
                    destroy_dimming_scrim_hwnd(scrim_hwnd);
                    let _ = handle.update(cx, |_, win, _| {
                        win.remove_window();
                    });
                }
            }
            Err(err) => {
                let _ = this.update(cx, |view, cx| {
                    view.close_confirm_opening = false;
                    cx.notify();
                });
                warn!(%err, "Failed to open confirmation dialog");
            }
        })
        .detach();
    }

    fn open_close_confirm_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let weak_close_win = cx.entity().downgrade();
        let on_close_window = Rc::new(move |app: &mut App| {
            let weak = weak_close_win.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.confirmed_single_window_close = true;
                    this.close_close_confirm_dialog(cx);
                    this.close_current_window(false, cx);
                });
            })
            .detach();
        });

        let weak_exit = cx.entity().downgrade();
        let parent_handle = Window::window_handle(window).downcast::<VetraWindow>();
        let on_exit_browser = Rc::new(move |app: &mut App| {
            let weak = weak_exit.clone();
            let handle = parent_handle;
            app.spawn(async move |cx| {
                if let Some(handle) = handle {
                    let _ = handle.update(cx, |this, win, cx| {
                        this.close_close_confirm_dialog(cx);
                        this.exit_all_windows(false, win, cx);
                    });
                } else {
                    let _ = weak.update(cx, |this, cx| {
                        this.close_close_confirm_dialog(cx);
                    });
                }
            })
            .detach();
        });

        let weak_cancel = cx.entity().downgrade();
        let on_cancel = Rc::new(move |app: &mut App| {
            let weak = weak_cancel.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.dismiss_modal_confirm_dialog(cx);
                    cx.notify();
                });
            })
            .detach();
        });

        let spec = ModalConfirmSpec::close_multiple_windows(
            self.settings.language,
            on_close_window,
            on_exit_browser,
            on_cancel,
        );
        self.open_modal_confirm_dialog(spec, window, cx);
    }

    fn open_single_danger_confirm_dialog(
        &mut self,
        dialog_id: &'static str,
        title: impl Into<SharedString>,
        message: impl Into<SharedString>,
        cancel_id: &'static str,
        ok_id: &'static str,
        ok_label: impl Into<SharedString>,
        on_confirmed: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cancel_label =
            SharedString::from(self.settings.language.strings().close_confirm_cancel);
        let on_confirmed = Rc::new(on_confirmed);
        let weak_confirm = cx.entity().downgrade();
        let on_confirm = Rc::new(move |app: &mut App| {
            let weak = weak_confirm.clone();
            let cb = on_confirmed.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.dismiss_modal_confirm_dialog(cx);
                    cb(this, cx);
                });
            })
            .detach();
        });

        let weak_cancel = cx.entity().downgrade();
        let on_cancel = Rc::new(move |app: &mut App| {
            let weak = weak_cancel.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.dismiss_modal_confirm_dialog(cx);
                    cx.notify();
                });
            })
            .detach();
        });

        let spec = ModalConfirmSpec {
            dialog_id,
            title: title.into(),
            message: message.into(),
            cancel_id,
            cancel_label,
            on_cancel,
            actions: vec![ModalConfirmActionSpec {
                id: ok_id,
                label: ok_label.into(),
                variant: ButtonVariant::Danger,
                on_confirm,
            }],
            initial_focus: 1,
        };
        self.open_modal_confirm_dialog(spec, window, cx);
    }

    fn matching_selected_history_ids(&self) -> HashSet<HistoryEntryId> {
        if self.history_selected_ids.is_empty() {
            return HashSet::new();
        }
        let now_ms = current_unix_ms();
        let offset_min = local_utc_offset_minutes_for_unix_ms(now_ms);
        let query = self.history_search_input.text();
        self.shared_history
            .lock()
            .map(|guard| {
                guard
                    .history
                    .query_grouped(query, now_ms, offset_min, self.settings.language)
                    .into_iter()
                    .flat_map(|grp| grp.entries.into_iter().map(|e| e.id))
                    .filter(|id| self.history_selected_ids.contains(id))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn request_delete_selected_history_entries(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target_ids = self.matching_selected_history_ids();
        if target_ids.is_empty() {
            return;
        }
        let lang = self.settings.language;
        let strings = lang.strings();
        let message = lang.format_history_delete_selected_confirm_message(target_ids.len());

        self.open_single_danger_confirm_dialog(
            "history-delete-selected-confirm-dialog",
            strings.history_delete_confirm_title,
            message,
            "history-delete-selected-confirm-cancel",
            "history-delete-selected-confirm-ok",
            strings.history_delete_selected,
            move |this, cx| {
                let now_inst = Instant::now();
                if let Ok(mut guard) = this.shared_history.lock()
                    && guard.history.remove_many(&target_ids) > 0
                {
                    this.history_selected_ids
                        .retain(|id| !target_ids.contains(id));
                    this.history_selection_anchor = None;
                    guard.mark_dirty(now_inst);
                    guard.flush_if_due(&this.history_path, now_inst, true);
                    this.observed_history_revision = guard.revision;
                }
                cx.notify();
            },
            window,
            cx,
        );
    }

    fn request_clear_history_range(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let range = self.history_clear_range;
        let now_ms = current_unix_ms();
        let offset_min = local_utc_offset_minutes_for_unix_ms(now_ms);
        let count = self
            .shared_history
            .lock()
            .map(|g| g.history.count_in_clear_range(range, now_ms, offset_min))
            .unwrap_or(0);
        if count == 0 {
            return;
        }
        let lang = self.settings.language;
        let strings = lang.strings();
        let range_label = history_clear_range_label(range, lang);
        let message = lang.format_history_clear_confirm_message(range_label, count);

        self.open_single_danger_confirm_dialog(
            "history-clear-confirm-dialog",
            strings.history_clear_confirm_title,
            message,
            "history-clear-confirm-cancel",
            "history-clear-confirm-ok",
            strings.history_clear_confirm_action,
            move |this, cx| {
                let now_ms = current_unix_ms();
                let offset_min = local_utc_offset_minutes_for_unix_ms(now_ms);
                let now_inst = Instant::now();
                if let Ok(mut guard) = this.shared_history.lock()
                    && guard.history.clear_range(range, now_ms, offset_min) > 0
                {
                    let live_ids: HashSet<HistoryEntryId> =
                        guard.history.entries().iter().map(|e| e.id).collect();
                    this.history_selected_ids.retain(|id| live_ids.contains(id));
                    guard.mark_dirty(now_inst);
                    guard.flush_if_due(&this.history_path, now_inst, true);
                    this.observed_history_revision = guard.revision;
                }
                cx.notify();
            },
            window,
            cx,
        );
    }

    fn apply_history_retention_now(&mut self, retention: HistoryRetention, cx: &mut Context<Self>) {
        self.settings.history_retention = retention;
        if let Err(err) = self.settings.save_to_file(&self.config.settings_path) {
            warn!(%err, path = %self.config.settings_path.display(), "Failed to save settings");
        }
        let now_ms = current_unix_ms();
        let now_inst = Instant::now();
        if let Ok(mut guard) = self.shared_history.lock()
            && guard.history.apply_retention(retention, now_ms) > 0
        {
            let live_ids: HashSet<HistoryEntryId> =
                guard.history.entries().iter().map(|e| e.id).collect();
            self.history_selected_ids.retain(|id| live_ids.contains(id));
            guard.mark_dirty(now_inst);
            guard.flush_if_due(&self.history_path, now_inst, true);
            self.observed_history_revision = guard.revision;
        }
        let persist_tab_history = retention != HistoryRetention::Never;
        if !persist_tab_history {
            self.tab_active_visit.clear();
        }
        self.window_hub
            .borrow_mut()
            .set_persist_tab_history(persist_tab_history);
        self.sync_session_persistence(now_inst, true);
        cx.notify();
    }

    fn request_set_history_retention(
        &mut self,
        new_retention: HistoryRetention,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings.history_retention == new_retention {
            return;
        }
        let now_ms = current_unix_ms();
        let affected = self
            .shared_history
            .lock()
            .map(|g| g.history.count_affected_by_retention(new_retention, now_ms))
            .unwrap_or(0);
        if affected == 0 {
            self.apply_history_retention_now(new_retention, cx);
            return;
        }

        let lang = self.settings.language;
        let strings = lang.strings();
        let is_never = new_retention == HistoryRetention::Never;
        let title = if is_never {
            strings.history_retention_never_confirm_title
        } else {
            strings.history_retention_confirm_title
        };
        let message = lang.format_history_retention_confirm_message(is_never, affected);

        self.open_single_danger_confirm_dialog(
            "history-retention-confirm-dialog",
            title,
            message,
            "history-retention-confirm-cancel",
            "history-retention-confirm-ok",
            strings.history_retention_confirm_action,
            move |this, cx| {
                this.apply_history_retention_now(new_retention, cx);
            },
            window,
            cx,
        );
    }

    fn navigate_tab_normalized(&mut self, tab_id: TabId, url: String, mut cx: Option<&mut App>) {
        self.select_state.dismiss();
        if let Some(slot) = self.tab_active_visit.get_mut(&tab_id) {
            slot.2 = true;
        }
        let is_selected = self.state.active_tab == Some(tab_id);
        let language = self.settings.language;
        let plan = self
            .state
            .tab_mut(tab_id)
            .map(|tab| tab.plan_user_url_navigation(url.clone(), language));
        let Some(plan) = plan else {
            return;
        };

        match plan {
            TabUrlNavPlan::ShowInternal(_page) => {
                if let Some(tab) = self.state.tab_mut(tab_id) {
                    tab.lifecycle = if is_selected {
                        TabLifecycle::Active
                    } else {
                        TabLifecycle::Loaded
                    };
                    tab.last_active_at = Instant::now();
                    tab.is_loading = false;
                }
                self.tab_favicons.remove(&tab_id);
                self.tab_favicon_opacity.borrow_mut().remove(&tab_id);
                self.fullscreen.forget_tab(tab_id);
                let _ = self.engine.unload_tab(tab_id);
                if is_selected {
                    let _ = self.engine.set_active_tab(None);
                    let _ = self.engine.focus_host();
                }
            }
            TabUrlNavPlan::LoadFreshWeb { url } => {
                let evicted = self.state.load_tab_in_place(tab_id).unwrap_or_default();
                for dead_id in evicted {
                    self.fullscreen.forget_tab(dead_id);
                    let _ = self.engine.unload_tab(dead_id);
                }
                if let Some(tab) = self.state.tab_mut(tab_id) {
                    tab.begin_engine_session();
                }
                self.refresh_tab_cached_favicon(tab_id, cx.as_deref_mut());
                let _ = self.engine.ensure_tab_loaded(tab_id, &url);
                if is_selected {
                    let _ = self.engine.set_active_tab(Some(tab_id));
                }
                if self.engine.backend_name() == "stub" {
                    let _ = self.engine.navigate(tab_id, &url);
                }
            }
            TabUrlNavPlan::NavigateLiveWeb { url, same_url } => {
                self.refresh_tab_cached_favicon(tab_id, cx);
                if is_selected {
                    let _ = self.engine.set_active_tab(Some(tab_id));
                }
                if same_url {
                    self.record_or_redirect_tab_visit(tab_id, &url, Instant::now());
                }
                let _ = self.engine.navigate(tab_id, &url);
            }
        }
    }

    fn step_tab_history(&mut self, tab_id: TabId, delta: isize, cx: &mut Context<Self>) {
        self.select_state.dismiss();
        if let Some(slot) = self.tab_active_visit.get_mut(&tab_id) {
            slot.2 = true;
        }
        let is_selected = self.state.active_tab == Some(tab_id);
        let plan = self
            .state
            .tab_mut(tab_id)
            .and_then(|tab| tab.plan_history_delta_navigation(delta));
        let Some(plan) = plan else {
            return;
        };

        match plan {
            TabHistoryDeltaPlan::ShowInternal(_page) => {
                if let Some(tab) = self.state.tab_mut(tab_id) {
                    tab.lifecycle = if is_selected {
                        TabLifecycle::Active
                    } else {
                        TabLifecycle::Loaded
                    };
                    tab.last_active_at = Instant::now();
                    tab.is_loading = false;
                }
                self.tab_favicons.remove(&tab_id);
                self.tab_favicon_opacity.borrow_mut().remove(&tab_id);
                self.fullscreen.forget_tab(tab_id);
                let _ = self.engine.unload_tab(tab_id);
                if is_selected {
                    let _ = self.engine.set_active_tab(None);
                    let _ = self.engine.focus_host();
                }
            }
            TabHistoryDeltaPlan::EngineDelta(engine_delta) => {
                self.refresh_tab_cached_favicon(tab_id, Some(cx));
                if engine_delta != 0 {
                    let _ = self.engine.go_to_history_delta(tab_id, engine_delta);
                }
            }
            TabHistoryDeltaPlan::MaterializeInLiveEngine { url } => {
                self.refresh_tab_cached_favicon(tab_id, Some(cx));
                let _ = self.engine.navigate(tab_id, &url);
            }
            TabHistoryDeltaPlan::LoadFreshWeb { url } => {
                let evicted = self.state.load_tab_in_place(tab_id).unwrap_or_default();
                for dead_id in evicted {
                    self.fullscreen.forget_tab(dead_id);
                    let _ = self.engine.unload_tab(dead_id);
                }
                if let Some(tab) = self.state.tab_mut(tab_id) {
                    tab.begin_engine_session();
                }
                self.refresh_tab_cached_favicon(tab_id, Some(cx));
                let _ = self.engine.ensure_tab_loaded(tab_id, &url);
                if is_selected {
                    let _ = self.engine.set_active_tab(Some(tab_id));
                }
                if self.engine.backend_name() == "stub" {
                    let _ = self.engine.navigate(tab_id, &url);
                }
            }
        }

        if is_selected
            && !self.address_focused
            && let Some(tab) = self.state.active_tab()
        {
            self.address_input.set_text(address_bar_text_for_tab(tab));
        }
        self.sync_session_persistence(Instant::now(), false);
        cx.notify();
    }

    fn navigate_active(&mut self, raw_input: &str, cx: &mut Context<Self>) {
        if raw_input.trim().is_empty() {
            return;
        }
        let url = normalize_url(raw_input);
        let display_text = if InternalPage::parse(&url) == Some(InternalPage::NewTab) {
            String::new()
        } else {
            url.clone()
        };
        self.address_input.set_text(display_text);
        self.address_focused = false;
        self.address_dragging = false;
        if let Some(active_id) = self.state.active_tab {
            self.navigate_tab_normalized(active_id, url, Some(cx));
        }
        self.sync_session_persistence(Instant::now(), false);
        cx.notify();
    }

    fn queue_toolbar_crossfade(
        &mut self,
        key: ToolbarItemKey,
        dx: f32,
        dest_y: Option<f32>,
        fade_now: Instant,
    ) {
        let Some(slot) = self.toolbar_item_bounds.get(&key) else {
            return;
        };
        let prev = *slot.borrow();
        let Some(prev) = prev else {
            return;
        };
        if key.item != ToolbarItem::Spacer {
            self.toolbar_fade_ghosts.push(ToolbarFadeGhost {
                item: key.item,
                x: f32::from(prev.origin.x),
                y: f32::from(prev.origin.y),
                w: f32::from(prev.size.width),
                h: f32::from(prev.size.height),
                started_at: fade_now,
            });
            self.toolbar_item_fade_in.insert(key, fade_now);
        }
        let next_y = dest_y.map(px).unwrap_or(prev.origin.y);
        *slot.borrow_mut() = Some(Bounds::new(
            point(px(f32::from(prev.origin.x) - dx), next_y),
            prev.size,
        ));
    }

    fn apply_loaded_settings(&mut self, loaded: AppSettings, cx: &mut Context<Self>) {
        let lang_changed = self.settings.language != loaded.language;
        let animations_changed = self.settings.animations != loaded.animations;
        let auto_hide_changed = self.settings.auto_hide_tabs != loaded.auto_hide_tabs;
        let shortcuts_changed = self.settings.shortcuts != loaded.shortcuts;
        let restore_turned_on =
            !self.settings.restore_previous_tabs && loaded.restore_previous_tabs;
        let retention_changed = self.settings.history_retention != loaded.history_retention;
        if !should_reduce_motion(&loaded)
            && (self.settings.tab_bar_items != loaded.tab_bar_items
                || self.settings.url_bar_items != loaded.url_bar_items)
        {
            let active_tab = self.state.active_tab();
            let can_go_back = active_tab.is_some_and(|t| t.can_go_back);
            let can_go_forward = active_tab.is_some_and(|t| t.can_go_forward);
            let show_back = self.customize_toolbar_active
                || should_show_nav_button(can_go_back, self.settings.hide_back_when_empty);
            let show_forward = self.customize_toolbar_active
                || should_show_nav_button(can_go_forward, self.settings.hide_forward_when_empty);
            let is_item_visible = |key: &ToolbarItemKey| match key.item {
                ToolbarItem::Back => show_back,
                ToolbarItem::Forward => show_forward,
                _ => true,
            };
            let panels = [
                (ChromePanel::TabBar, "tab-bar"),
                (ChromePanel::UrlBar, "url-bar"),
            ];
            let snapshots: Vec<(
                ChromePanel,
                f32,
                Vec<ToolbarItemKey>,
                Vec<ToolbarItemKey>,
                Vec<(ToolbarItemKey, f32, f32)>,
            )> = panels
                .iter()
                .map(|&(panel, selector)| {
                    let gap_px = self
                        .stylesheet
                        .resolve(Some(selector), &[])
                        .gap
                        .unwrap_or(6.0)
                        .max(0.0);
                    let old_keys = self.global_panel_keys(panel);
                    let next_keys: Vec<ToolbarItemKey> = global_panel_keys_for(&loaded, panel)
                        .into_iter()
                        .filter(is_item_visible)
                        .collect();
                    let old_bounds: Vec<(ToolbarItemKey, f32, f32)> = old_keys
                        .iter()
                        .copied()
                        .filter(is_item_visible)
                        .filter_map(|key| {
                            self.toolbar_item_bounds
                                .get(&key)
                                .and_then(|slot| *slot.borrow())
                                .map(|b| (key, f32::from(b.origin.x), f32::from(b.size.width)))
                        })
                        .collect();
                    (panel, gap_px, old_keys, next_keys, old_bounds)
                })
                .collect();
            let extra_origins: Vec<(ToolbarItemKey, f32, f32, f32)> = snapshots
                .iter()
                .flat_map(|(_, _, _, _, bounds)| {
                    bounds.iter().filter_map(|&(k, x, w)| {
                        let y = self
                            .toolbar_item_bounds
                            .get(&k)
                            .and_then(|slot| *slot.borrow())
                            .map(|b| f32::from(b.origin.y))?;
                        Some((k, x, y, w))
                    })
                })
                .collect();
            let extra_widths: Vec<(ToolbarItemKey, f32)> =
                extra_origins.iter().map(|&(k, _, _, w)| (k, w)).collect();
            let mut queued_any = false;
            for (panel, gap_px, old_keys, next_keys, old_bounds) in snapshots {
                let visible_old_keys: Vec<ToolbarItemKey> =
                    old_keys.into_iter().filter(is_item_visible).collect();
                let predicted_lefts = predict_toolbar_panel_sync_lefts(
                    &visible_old_keys,
                    &old_bounds,
                    &next_keys,
                    &extra_widths,
                    gap_px,
                );
                let deltas = compute_toolbar_sync_slide_deltas(
                    &visible_old_keys,
                    &old_bounds,
                    &next_keys,
                    &extra_widths,
                    gap_px,
                );
                let target_y = old_bounds.iter().find_map(|&(k, _, _)| {
                    self.toolbar_item_bounds
                        .get(&k)
                        .and_then(|slot| *slot.borrow())
                        .map(|b| f32::from(b.origin.y))
                });
                let mut flights: Vec<(ToolbarItemKey, f32, f32)> = Vec::new();
                if let Some(dest_y) = target_y {
                    for &(key, new_left) in &predicted_lefts {
                        if key.item.is_repeatable() || visible_old_keys.contains(&key) {
                            continue;
                        }
                        if let Some(&(_, old_x, old_y, _)) =
                            extra_origins.iter().find(|&&(k, _, _, _)| k == key)
                        {
                            let dx = old_x - new_left;
                            let dy = old_y - dest_y;
                            if dx.abs() > 0.1 || dy.abs() > 0.1 {
                                flights.push((key, dx, dy));
                            }
                        }
                    }
                }
                let moved_in_panel =
                    detect_single_moved_toolbar_item(&visible_old_keys, &next_keys);
                tracing::debug!(
                    ?panel,
                    old_keys = ?visible_old_keys,
                    ?next_keys,
                    visible_bounds = old_bounds.len(),
                    ?deltas,
                    ?flights,
                    ?moved_in_panel,
                    "sync toolbar slide deltas"
                );
                if !deltas.is_empty() || !flights.is_empty() {
                    let fade_now = Instant::now();
                    for (key, delta) in deltas {
                        if moved_in_panel == Some(key) {
                            self.queue_toolbar_crossfade(key, delta, None, fade_now);
                            continue;
                        }
                        self.toolbar_slide_offsets
                            .entry(key)
                            .or_default()
                            .add_sync_delta(delta);
                        if let Some(slot) = self.toolbar_item_bounds.get(&key) {
                            let prev = *slot.borrow();
                            if let Some(prev) = prev {
                                *slot.borrow_mut() = Some(Bounds::new(
                                    point(px(f32::from(prev.origin.x) - delta), prev.origin.y),
                                    prev.size,
                                ));
                            }
                        }
                        queued_any = true;
                    }
                    for (key, dx, _dy) in flights {
                        if target_y.is_some() {
                            self.queue_toolbar_crossfade(key, dx, target_y, fade_now);
                        }
                    }
                }
            }
            if queued_any {
                self.toolbar_slide_last_step = None;
            }
        }
        self.settings = loaded;

        if shortcuts_changed {
            self.shortcut_edit = ShortcutEditState::Idle;
            self.sync_intercepted_shortcuts();
            self.sync_dialog_shortcut_hints(cx);
        }

        if animations_changed {
            if !self.settings.animations {
                self.opening_tabs.clear();
                self.closing_tabs.clear();
                self.toolbar_slide_offsets.clear();
                self.toolbar_slide_last_step = None;
                self.toolbar_fade_ghosts.clear();
                self.toolbar_item_fade_in.clear();
                self.chrome_reveal_started_at = None;
                self.tab_scroll_buttons
                    .borrow_mut()
                    .snap_to_targets(Instant::now());
            }
            cx.set_reduce_motion(should_reduce_motion(&self.settings));
        }

        if lang_changed {
            let language = self.settings.language;
            self.state.set_language(language);
            if let Some(menu) = self.menu_window {
                let _ = menu.update(cx, |view, _win, cx| view.set_language(language, cx));
            }
            if let Some(tab_menu) = self.tab_context_menu_window {
                let _ = tab_menu.update(cx, |view, _win, cx| view.set_language(language, cx));
            }
            if let Some(nav_menu) = self.nav_history_menu_window {
                let _ = nav_menu.update(cx, |view, _win, cx| view.set_language(language, cx));
            }
            if let Some(tb_menu) = self.toolbar_context_menu_window {
                let _ = tb_menu.update(cx, |view, _win, cx| view.set_language(language, cx));
            }
            if let Some(bar) = self.customize_toolbar_bar_window {
                let _ = bar.update(cx, |view, _win, cx| {
                    view.set_language(language, cx);
                });
            }
            if let Some(toast) = self.fullscreen_toast_window {
                let mut new_w = None;
                let _ = toast.update(cx, |view, win, cx| {
                    new_w = Some(view.set_language(language, win, cx));
                });
                if let Some(w) = new_w {
                    self.fullscreen_toast_width_px = w;
                }
            }
        }

        if auto_hide_changed {
            if self.settings.auto_hide_tabs {
                self.state
                    .set_panel_visible("tab-bar", self.pointer_near_top);
            } else {
                self.state.set_panel_visible("tab-bar", true);
            }
        }

        if retention_changed {
            let now_ms = current_unix_ms();
            let now_inst = Instant::now();
            let retention = self.settings.history_retention;
            if let Ok(mut guard) = self.shared_history.lock()
                && guard.history.apply_retention(retention, now_ms) > 0
            {
                let live_ids: HashSet<HistoryEntryId> =
                    guard.history.entries().iter().map(|e| e.id).collect();
                self.history_selected_ids.retain(|id| live_ids.contains(id));
                guard.mark_dirty(now_inst);
                guard.flush_if_due(&self.history_path, now_inst, true);
                self.observed_history_revision = guard.revision;
            }
            let persist_tab_history = retention != HistoryRetention::Never;
            if !persist_tab_history {
                self.tab_active_visit.clear();
            }
            self.window_hub
                .borrow_mut()
                .set_persist_tab_history(persist_tab_history);
            self.sync_session_persistence(now_inst, true);
        } else if restore_turned_on {
            self.sync_session_persistence(Instant::now(), true);
        }
    }

    fn set_language(&mut self, language: Language, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.language == language {
            return;
        }
        self.settings.language = language;
        if let Err(err) = self.settings.save_to_file(&self.config.settings_path) {
            warn!(%err, path = %self.config.settings_path.display(), "Failed to save settings");
        }
        self.state.set_language(language);
        if let Some(menu) = self.menu_window {
            let _ = menu.update(cx, |view, _win, cx| view.set_language(language, cx));
        }
        if let Some(tab_menu) = self.tab_context_menu_window {
            let _ = tab_menu.update(cx, |view, _win, cx| view.set_language(language, cx));
        }
        if let Some(nav_menu) = self.nav_history_menu_window {
            let _ = nav_menu.update(cx, |view, _win, cx| view.set_language(language, cx));
        }
        if let Some(tb_menu) = self.toolbar_context_menu_window {
            let _ = tb_menu.update(cx, |view, _win, cx| view.set_language(language, cx));
        }
        if let Some(bar) = self.customize_toolbar_bar_window {
            let _ = bar.update(cx, |view, _win, cx| {
                view.set_language(language, cx);
            });
        }
        if let Some(toast) = self.fullscreen_toast_window {
            let mut new_w = None;
            let _ = toast.update(cx, |view, win, cx| {
                new_w = Some(view.set_language(language, win, cx));
            });
            if let Some(w) = new_w {
                self.fullscreen_toast_width_px = w;
            }
        }
        self.sync_window_title(window);
        self.sync_session_persistence(Instant::now(), false);
        cx.notify();
    }

    fn set_animations(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.settings.animations == enabled {
            return;
        }
        self.settings.animations = enabled;
        if let Err(err) = self.settings.save_to_file(&self.config.settings_path) {
            warn!(%err, path = %self.config.settings_path.display(), "Failed to save settings");
        }
        if !enabled {
            self.opening_tabs.clear();
            self.closing_tabs.clear();
            self.chrome_reveal_started_at = None;
        }
        cx.set_reduce_motion(should_reduce_motion(&self.settings));
        cx.notify();
    }

    fn set_system_window_frame(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.settings.system_window_frame == enabled {
            return;
        }
        self.settings.system_window_frame = enabled;
        if let Err(err) = self.settings.save_to_file(&self.config.settings_path) {
            warn!(%err, path = %self.config.settings_path.display(), "Failed to save settings");
        }
        cx.notify();
    }

    fn settings_require_restart(&self) -> bool {
        let mut startup = self.settings.clone();
        startup.system_window_frame = self.startup_system_window_frame;
        self.settings.requires_restart_vs(&startup)
    }

    fn prepare_for_window_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_slider_dragging {
            self.settings_slider_dragging = false;
            let _ = self.settings.save_to_file(&self.config.settings_path);
        }
        self.refresh_tracked_window_placement(window, cx);
        self.close_customize_toolbar_bar(cx);
        let close_now = Instant::now();
        let mine = self.current_window_session();
        {
            let mut hub = self.window_hub.borrow_mut();
            hub.update_window_snapshot(self.host_id, mine);
        }
        self.sync_favicons_persistence(close_now, true);
    }

    fn open_new_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh_tracked_window_placement(window, cx);
        let background_test = is_background_test_mode();
        let persist_window_test = is_persist_window_test_mode();
        let resolved_initial_window = if background_test && !persist_window_test {
            ResolvedInitialWindow {
                window_bounds: WindowBounds::Windowed(bounds(
                    point(px(-10_000.0), px(-10_000.0)),
                    size(px(DEFAULT_WINDOW_WIDTH), px(DEFAULT_WINDOW_HEIGHT)),
                )),
                display_id: None,
            }
        } else {
            let cascaded = cascade_window_placement(self.tracked_window_placement.as_ref());
            resolve_initial_window_for_app(cascaded.as_ref(), cx)
        };
        let hub = self.window_hub.clone();
        open_browser_window(
            hub,
            None,
            vec![InternalPage::NewTab.url().to_string()],
            resolved_initial_window,
            background_test,
            persist_window_test,
            false,
            true,
            cx,
        )
        .detach();
    }

    fn exit_all_windows(&mut self, restart: bool, window: &mut Window, cx: &mut Context<Self>) {
        let already_exiting = {
            let mut hub = self.window_hub.borrow_mut();
            if hub.exiting_all {
                true
            } else {
                hub.exiting_all = true;
                false
            }
        };
        if already_exiting {
            return;
        }
        if restart {
            self.restart_requested.store(true, Ordering::Release);
        }
        self.close_close_confirm_dialog(cx);
        self.prepare_for_window_close(window, cx);
        let other_windows: Vec<(EngineHostId, WindowHandle<VetraWindow>)> = {
            let hub = self.window_hub.borrow();
            hub.windows
                .iter()
                .filter(|entry| entry.host_id != self.host_id)
                .map(|entry| (entry.host_id, entry.handle))
                .collect()
        };
        let my_snapshot = self.current_window_session();
        if other_windows.is_empty() {
            {
                let mut hub = self.window_hub.borrow_mut();
                hub.update_window_snapshot(self.host_id, my_snapshot.clone());
                let session = SavedSession::from_windows(vec![my_snapshot]);
                hub.save_session_now(session);
            }
            window.remove_window();
            return;
        }
        let hub_for_exit = self.window_hub.clone();
        let my_host_id = self.host_id;
        let my_handle = Window::window_handle(window).downcast::<VetraWindow>();
        cx.spawn(async move |_, cx| {
            let mut snapshots = Vec::with_capacity(1 + other_windows.len());
            snapshots.push((my_host_id, my_snapshot));
            for (hid, handle) in &other_windows {
                if let Ok(snap) = handle.update(cx, |view, win, cx| {
                    view.prepare_for_window_close(win, cx);
                    view.current_window_session()
                }) {
                    snapshots.push((*hid, snap));
                }
            }
            {
                let mut hub = hub_for_exit.borrow_mut();
                hub.save_updated_snapshots(snapshots);
            }
            for (_, handle) in other_windows {
                let _ = handle.update(cx, |_, win, _| {
                    win.remove_window();
                });
            }
            if let Some(handle) = my_handle {
                let _ = handle.update(cx, |_, win, _| {
                    win.remove_window();
                });
            }
        })
        .detach();
    }

    fn exit_app(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.exit_all_windows(false, window, cx);
    }

    fn restart_app(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(err) = self.settings.save_to_file(&self.config.settings_path) {
            warn!(%err, path = %self.config.settings_path.display(), "Failed to save settings before restart");
        }
        self.exit_all_windows(true, window, cx);
    }

    fn set_restore_previous_tabs(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.settings.restore_previous_tabs == enabled {
            return;
        }
        self.settings.restore_previous_tabs = enabled;
        if let Err(err) = self.settings.save_to_file(&self.config.settings_path) {
            warn!(%err, path = %self.config.settings_path.display(), "Failed to save settings");
        }
        if enabled {
            self.sync_session_persistence(Instant::now(), true);
        }
        cx.notify();
    }

    fn set_auto_load_unloaded_tabs(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.settings.auto_load_unloaded_tabs == enabled {
            return;
        }
        self.settings.auto_load_unloaded_tabs = enabled;
        if let Err(err) = self.settings.save_to_file(&self.config.settings_path) {
            warn!(%err, path = %self.config.settings_path.display(), "Failed to save settings");
        }
        cx.notify();
    }

    fn set_auto_hide_tabs(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.settings.auto_hide_tabs = enabled;
        if let Err(err) = self.settings.save_to_file(&self.config.settings_path) {
            warn!(%err, path = %self.config.settings_path.display(), "Failed to save settings");
        }
        if enabled {
            self.state
                .set_panel_visible("tab-bar", self.pointer_near_top);
        } else {
            self.state.set_panel_visible("tab-bar", true);
        }
        cx.notify();
    }

    fn set_tab_min_width(&mut self, width_px: u16, is_dragging: bool, cx: &mut Context<Self>) {
        let floor_px = resolve_theme_min_tab_width_px(&self.stylesheet);
        let prev = (self.settings.tab_min_width, self.settings.tab_max_width_px);
        self.settings
            .set_tab_min_width_with_floor_px(width_px, floor_px);
        let changed = (self.settings.tab_min_width, self.settings.tab_max_width_px) != prev;
        self.settings_slider_dragging = is_dragging;
        if !is_dragging && let Err(err) = self.settings.save_to_file(&self.config.settings_path) {
            warn!(%err, path = %self.config.settings_path.display(), "Failed to save settings");
        }
        if changed || !is_dragging {
            cx.notify();
        }
    }

    fn set_tab_max_width(&mut self, width_px: u16, is_dragging: bool, cx: &mut Context<Self>) {
        let floor_px = resolve_theme_min_tab_width_px(&self.stylesheet);
        let prev = (self.settings.tab_min_width, self.settings.tab_max_width_px);
        self.settings
            .set_tab_max_width_with_floor_px(width_px, floor_px);
        let changed = (self.settings.tab_min_width, self.settings.tab_max_width_px) != prev;
        self.settings_slider_dragging = is_dragging;
        if !is_dragging && let Err(err) = self.settings.save_to_file(&self.config.settings_path) {
            warn!(%err, path = %self.config.settings_path.display(), "Failed to save settings");
        }
        if changed || !is_dragging {
            cx.notify();
        }
    }

    fn step_tab_bar_scroll(&mut self, delta_px: f32, max_scroll_px: f32, cx: &mut Context<Self>) {
        let max_s = max_scroll_px.max(0.0);
        if max_s <= 0.5 {
            return;
        }
        let actual_left = (-f32::from(self.tab_bar_scroll.offset().x)).clamp(0.0, max_s);
        let base = {
            let s = self.tab_bar_smooth_scroll.borrow();
            if s.active {
                s.target_top_px
            } else {
                actual_left
            }
        };
        let next_target = (base + delta_px).clamp(0.0, max_s);
        let reduce = should_reduce_motion(&self.settings);
        let out = self.tab_bar_smooth_scroll.borrow_mut().animate_to_target(
            next_target,
            actual_left,
            max_s,
            reduce,
        );
        if reduce {
            self.tab_bar_scroll.set_offset(point(px(-out), px(0.0)));
        }
        cx.notify();
    }

    fn start_tab_bar_scroll_hold(
        &mut self,
        direction: f32,
        initial_step_px: f32,
        max_scroll_px: f32,
        cx: &mut Context<Self>,
    ) {
        *self.tab_scroll_hold_task.borrow_mut() = None;
        self.step_tab_bar_scroll(direction * initial_step_px, max_scroll_px, cx);

        let repeat_step = (initial_step_px * 0.55).max(48.0);
        let exec = cx.background_executor().clone();
        *self.tab_scroll_hold_task.borrow_mut() = Some(cx.spawn(async move |weak, cx| {
            exec.timer(TAB_SCROLL_HOLD_INITIAL_DELAY).await;
            loop {
                let keep_holding = weak
                    .update(cx, |this, cx| {
                        let live_max = f32::from(this.tab_bar_scroll.max_offset().x)
                            .max(max_scroll_px)
                            .max(0.0);
                        this.step_tab_bar_scroll(direction * repeat_step, live_max, cx);
                    })
                    .is_ok();
                if !keep_holding {
                    break;
                }
                exec.timer(TAB_SCROLL_HOLD_REPEAT_INTERVAL).await;
            }
        }));
    }

    fn reveal_settings_file(&self, cx: &mut App) {
        let resolved = prepare_settings_file_for_reveal(&self.config.settings_path, &self.settings);
        if resolved.exists() {
            cx.reveal_path(&resolved);
        } else if let Some(parent) = resolved.parent() {
            cx.open_with_system(parent);
        }
    }

    fn open_profile_directory(&self, cx: &mut App) {
        if let Some(dir) =
            resolve_profile_dir_path(&self.config.theme_path, &self.config.settings_path)
        {
            let _ = std::fs::create_dir_all(&dir);
            let _ = vetra_core::ensure_user_theme_file(&self.config.theme_path);
            let _ = vetra_core::ensure_user_script_file(&self.config.script_path);
            cx.open_with_system(&dir);
        }
    }

    fn is_menu_popup_open(&self, cx: &App) -> bool {
        if self.menu_popup_opening {
            return true;
        }
        self.menu_window.is_some_and(|handle| {
            cx.windows()
                .iter()
                .any(|win| win.window_id() == handle.window_id())
        })
    }

    fn is_tab_context_menu_open(&self, cx: &App) -> bool {
        if self.tab_context_menu_opening {
            return true;
        }
        self.tab_context_menu_window.is_some_and(|handle| {
            cx.windows()
                .iter()
                .any(|win| win.window_id() == handle.window_id())
        })
    }

    fn is_nav_history_menu_open(&self, cx: &App) -> bool {
        if self.nav_history_menu_opening {
            return true;
        }
        self.nav_history_menu_window.is_some_and(|handle| {
            cx.windows()
                .iter()
                .any(|win| win.window_id() == handle.window_id())
        })
    }

    fn is_toolbar_context_menu_open(&self, cx: &App) -> bool {
        if self.toolbar_context_menu_opening {
            return true;
        }
        self.toolbar_context_menu_window.is_some_and(|handle| {
            cx.windows()
                .iter()
                .any(|win| win.window_id() == handle.window_id())
        })
    }

    fn is_any_popup_menu_open(&self, cx: &App) -> bool {
        self.is_menu_popup_open(cx)
            || self.is_tab_context_menu_open(cx)
            || self.is_nav_history_menu_open(cx)
            || self.is_toolbar_context_menu_open(cx)
    }

    fn close_menu_popup(&mut self, cx: &mut Context<Self>) {
        self.menu_popup_opening = false;
        if let Some(existing) = self.menu_window.take() {
            let _ = existing.update(cx, |_, win, _| {
                win.remove_window();
            });
        }
    }

    fn close_tab_context_menu(&mut self, cx: &mut Context<Self>) {
        self.tab_context_menu_opening = false;
        if let Some(existing) = self.tab_context_menu_window.take() {
            let _ = existing.update(cx, |_, win, _| {
                win.remove_window();
            });
        }
    }

    fn close_nav_history_menu(&mut self, cx: &mut Context<Self>) {
        self.nav_history_menu_opening = false;
        self.nav_history_menu_context = None;
        if let Some(existing) = self.nav_history_menu_window.take() {
            let _ = existing.update(cx, |_, win, _| {
                win.remove_window();
            });
        }
    }

    fn close_toolbar_context_menu(&mut self, cx: &mut Context<Self>) {
        self.toolbar_context_menu_opening = false;
        if let Some(existing) = self.toolbar_context_menu_window.take() {
            let _ = existing.update(cx, |_, win, _| {
                win.remove_window();
            });
        }
    }

    fn close_all_popup_menus(&mut self, cx: &mut Context<Self>) {
        self.popup_dismiss_watcher_gen = self.popup_dismiss_watcher_gen.wrapping_add(1);
        self.close_menu_popup(cx);
        self.close_tab_context_menu(cx);
        self.close_nav_history_menu(cx);
        self.close_toolbar_context_menu(cx);
    }

    fn dismiss_all_popup_menus_from_outside_click(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        if self.is_menu_popup_open(cx) {
            self.menu_popup_closed_at = Some(now);
        }
        if let Some((_, dir)) = self.nav_history_menu_context
            && self.is_nav_history_menu_open(cx)
        {
            self.nav_history_menu_closed_at = Some((dir, now));
        }
        self.close_all_popup_menus(cx);
        cx.notify();
    }

    fn spawn_popup_dismiss_watcher(&mut self, popup_hwnd: usize, cx: &mut Context<Self>) {
        if popup_hwnd == 0 || !cfg!(target_os = "windows") {
            return;
        }
        self.popup_dismiss_watcher_gen = self.popup_dismiss_watcher_gen.wrapping_add(1);
        let watcher_gen = self.popup_dismiss_watcher_gen;
        let initial_pressed = any_mouse_button_down();
        cx.spawn(async move |this, cx| {
            let mut prev_pressed = initial_pressed;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let pressed = any_mouse_button_down();
                let rising_edge = pressed && !prev_pressed;
                prev_pressed = pressed;
                let cursor = if rising_edge {
                    capture_cursor_screen_pos()
                } else {
                    None
                };
                let keep_going = this
                    .update(cx, |view, cx| {
                        if view.popup_dismiss_watcher_gen != watcher_gen
                            || !view.is_any_popup_menu_open(cx)
                        {
                            return false;
                        }
                        if let Some((cx_px, cy_px)) = cursor
                            && !is_point_inside_hwnd_rect(popup_hwnd, cx_px, cy_px)
                        {
                            view.dismiss_all_popup_menus_from_outside_click(cx);
                            return false;
                        }
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        })
        .detach();
    }

    fn dismiss_open_nav_history_menu(
        &mut self,
        direction: NavHistoryDirection,
        cx: &mut Context<Self>,
    ) -> bool {
        let is_open_for_dir = self
            .nav_history_menu_context
            .is_some_and(|(_, d)| d == direction)
            && self.is_nav_history_menu_open(cx);
        if is_open_for_dir {
            self.close_nav_history_menu(cx);
            self.nav_history_menu_closed_at = Some((direction, Instant::now()));
            cx.notify();
            return true;
        }
        if was_nav_menu_recently_closed(self.nav_history_menu_closed_at, direction, Instant::now())
        {
            self.nav_history_menu_closed_at = None;
            return true;
        }
        false
    }

    fn build_nav_history_menu_entries(
        &self,
        tab_id: TabId,
        direction: NavHistoryDirection,
        cx: &App,
    ) -> Vec<NavHistoryMenuEntry> {
        let Some(tab) = self.state.tabs.iter().find(|t| t.id == tab_id) else {
            return Vec::new();
        };
        let source = match direction {
            NavHistoryDirection::Back => tab.back_nav_entries(),
            NavHistoryDirection::Forward => tab.forward_nav_entries(),
        };
        let language = self.settings.language;
        source
            .into_iter()
            .map(|(delta, entry)| {
                if let Some(page) = InternalPage::parse(&entry.url) {
                    NavHistoryMenuEntry {
                        delta,
                        title: SharedString::from(page.title_in(language)),
                        favicon: None,
                        icon: Some(internal_page_icon(page)),
                    }
                } else {
                    let favicon = self
                        .favicon_cache
                        .get(&entry.url)
                        .and_then(|bytes| decode_favicon_render_image(&bytes, cx));
                    NavHistoryMenuEntry {
                        delta,
                        title: SharedString::from(entry.title.clone()),
                        favicon,
                        icon: None,
                    }
                }
            })
            .collect()
    }

    fn execute_nav_history_action(
        &mut self,
        tab_id: Option<TabId>,
        action: NavHistoryMenuAction,
        cx: &mut Context<Self>,
    ) {
        match action {
            NavHistoryMenuAction::GoToDelta(delta) => {
                if let Some(id) = tab_id {
                    self.step_tab_history(id, delta, cx);
                }
            }
            NavHistoryMenuAction::CustomizeToolbar => {
                self.set_customize_toolbar_active(!self.customize_toolbar_active, cx);
            }
        }
    }

    fn toggle_hide_nav_when_empty(
        &mut self,
        direction: NavHistoryDirection,
        cx: &mut Context<Self>,
    ) {
        match direction {
            NavHistoryDirection::Back => {
                self.settings.hide_back_when_empty = !self.settings.hide_back_when_empty;
            }
            NavHistoryDirection::Forward => {
                self.settings.hide_forward_when_empty = !self.settings.hide_forward_when_empty;
            }
        }
        if let Err(err) = self.settings.save_to_file(&self.config.settings_path) {
            warn!(%err, path = %self.config.settings_path.display(), "Failed to save settings");
        }
        cx.notify();
    }

    fn open_nav_history_menu(
        &mut self,
        direction: NavHistoryDirection,
        cursor_pos: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(self.shortcut_edit, ShortcutEditState::Recording { .. }) {
            self.shortcut_edit = ShortcutEditState::Idle;
        }
        self.select_state.dismiss();
        self.menu_popup_opening = false;
        if let Some(existing) = self.menu_window.take() {
            let _ = existing.update(cx, |_, win, _| {
                win.remove_window();
            });
        }
        self.close_tab_context_menu(cx);
        self.close_nav_history_menu(cx);

        let active_tab = self.state.active_tab();
        let target_tab_id = active_tab.map(|t| t.id);
        let live_web_id = active_tab
            .filter(|t| !t.is_internal() && t.lifecycle != TabLifecycle::Unloaded)
            .map(|t| t.id);
        let can_nav = active_tab.is_some_and(|t| match direction {
            NavHistoryDirection::Back => t.can_go_back,
            NavHistoryDirection::Forward => t.can_go_forward,
        });
        let entries = if can_nav && let Some(tid) = target_tab_id {
            if let Some(live_id) = live_web_id {
                let _ = self.engine.request_history(live_id);
            }
            self.build_nav_history_menu_entries(tid, direction, cx)
        } else {
            Vec::new()
        };
        let popup_h = compute_nav_history_menu_height(entries.len());

        let parent_bounds = window.bounds();
        let area_bounds = window
            .display(cx)
            .map(|d| d.bounds())
            .unwrap_or(parent_bounds);
        let (raw_x, raw_y) = if let Some(pos) = cursor_pos {
            (
                f32::from(parent_bounds.origin.x + pos.x) + NAV_HISTORY_CONTEXT_CURSOR_OFFSET_PX,
                f32::from(parent_bounds.origin.y + pos.y) + NAV_HISTORY_CONTEXT_CURSOR_OFFSET_PX,
            )
        } else {
            let bounds_opt = match direction {
                NavHistoryDirection::Back => *self.nav_back_btn_bounds.borrow(),
                NavHistoryDirection::Forward => *self.nav_fwd_btn_bounds.borrow(),
            };
            if let Some(b) = bounds_opt {
                (
                    f32::from(parent_bounds.origin.x + b.origin.x),
                    f32::from(parent_bounds.origin.y + b.origin.y + b.size.height) + 4.0,
                )
            } else {
                (
                    f32::from(parent_bounds.origin.x) + 8.0,
                    f32::from(parent_bounds.origin.y) + DEFAULT_EXPANDED_CHROME_BOTTOM_Y,
                )
            }
        };
        let (clamped_x, clamped_y) = clamp_context_menu_origin(
            raw_x,
            raw_y,
            NAV_HISTORY_MENU_WIDTH,
            popup_h,
            f32::from(area_bounds.origin.x),
            f32::from(area_bounds.origin.y),
            f32::from(area_bounds.size.width),
            f32::from(area_bounds.size.height),
        );
        let popup_bounds = bounds(
            point(px(clamped_x), px(clamped_y)),
            size(px(NAV_HISTORY_MENU_WIDTH), px(popup_h)),
        );

        let weak_self = cx.entity().downgrade();
        let on_action = Rc::new(move |action: NavHistoryMenuAction, app: &mut App| {
            let weak = weak_self.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.popup_dismiss_watcher_gen = this.popup_dismiss_watcher_gen.wrapping_add(1);
                    this.nav_history_menu_window = None;
                    this.nav_history_menu_context = None;
                    this.nav_history_menu_closed_at = None;
                    this.execute_nav_history_action(target_tab_id, action, cx);
                });
            })
            .detach();
        });

        self.nav_history_menu_opening = true;
        self.nav_history_menu_closed_at = None;
        self.nav_history_menu_context = Some((target_tab_id, direction));
        cx.notify();
        let palette = UiPalette::from_stylesheet(&self.stylesheet);
        let language = self.settings.language;
        let bg_test = is_background_test_mode();
        let open_task = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(popup_bounds)),
                titlebar: None,
                focus: false,
                show: false,
                kind: WindowKind::PopUp,
                is_resizable: false,
                is_minimizable: false,
                window_background: WindowBackgroundAppearance::Transparent,
                app_id: Some("vetra-nav-history-menu".to_string()),
                ..Default::default()
            },
            move |win, cx| {
                cx.new(|cx| {
                    NavHistoryMenuView::new(
                        palette, language, direction, entries, on_action, win, cx,
                    )
                })
            },
        );

        let parent_hwnd_raw = raw_window_hwnd_usize(window);
        let parent_scale = window.scale_factor();
        let cursor_screen_px = if cursor_pos.is_some() {
            capture_cursor_screen_pos()
        } else {
            None
        };
        let btn_anchor_screen_px = if cursor_pos.is_none() {
            let bounds_opt = match direction {
                NavHistoryDirection::Back => *self.nav_back_btn_bounds.borrow(),
                NavHistoryDirection::Forward => *self.nav_fwd_btn_bounds.borrow(),
            };
            bounds_opt.and_then(|b| {
                client_point_to_screen_px(
                    parent_hwnd_raw,
                    f32::from(b.origin.x),
                    f32::from(b.origin.y + b.size.height) + 4.0,
                    parent_scale,
                )
            })
        } else {
            None
        };
        let area_left_px = (f32::from(area_bounds.origin.x) * parent_scale).round() as i32;
        let area_top_px = (f32::from(area_bounds.origin.y) * parent_scale).round() as i32;
        let area_right_px = (f32::from(area_bounds.origin.x + area_bounds.size.width)
            * parent_scale)
            .round() as i32;
        let area_bottom_px = (f32::from(area_bounds.origin.y + area_bounds.size.height)
            * parent_scale)
            .round() as i32;

        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, parent_scale));
                let mut synced_entries: Option<Vec<NavHistoryMenuEntry>> = None;
                let _ = this.update(cx, |view, cx| {
                    view.nav_history_menu_opening = false;
                    view.nav_history_menu_window = Some(handle);
                    if let Some((Some(menu_tid), menu_dir)) = view.nav_history_menu_context {
                        synced_entries =
                            Some(view.build_nav_history_menu_entries(menu_tid, menu_dir, cx));
                    }
                    if !bg_test {
                        view.spawn_popup_dismiss_watcher(popup_hwnd, cx);
                    }
                });
                let final_h = if let Some(latest_entries) = synced_entries {
                    let h = compute_nav_history_menu_height(latest_entries.len());
                    let _ = handle.update(cx, |menu_view, win, cx| {
                        menu_view.set_entries(latest_entries, cx);
                        win.refresh();
                        cx.notify();
                    });
                    h
                } else {
                    let _ = handle.update(cx, |_, win, cx| {
                        win.refresh();
                        cx.notify();
                    });
                    popup_h
                };
                let w_px = (NAV_HISTORY_MENU_WIDTH * sf).round().max(1.0) as i32;
                let h_px = (final_h * sf).round().max(1.0) as i32;
                let (target_x_px, target_y_px) = if let Some((cx_px, cy_px)) = cursor_screen_px {
                    let offset_px =
                        (NAV_HISTORY_CONTEXT_CURSOR_OFFSET_PX * sf).round().max(1.0) as i32;
                    align_popup_hwnd_origin_for_cursor(
                        cx_px,
                        cy_px,
                        w_px,
                        h_px,
                        area_left_px,
                        area_top_px,
                        area_right_px,
                        area_bottom_px,
                        offset_px,
                    )
                } else if let Some((ax_px, ay_px)) = btn_anchor_screen_px {
                    align_popup_hwnd_origin_for_anchor(
                        ax_px,
                        ay_px,
                        w_px,
                        h_px,
                        area_left_px,
                        area_top_px,
                        area_right_px,
                        area_bottom_px,
                    )
                } else {
                    (
                        (clamped_x * sf).round() as i32,
                        (clamped_y * sf).round() as i32,
                    )
                };
                configure_frameless_popup_menu_hwnd(
                    popup_hwnd,
                    target_x_px,
                    target_y_px,
                    NAV_HISTORY_MENU_WIDTH,
                    final_h,
                    sf,
                    bg_test,
                );
            }
            Err(err) => {
                let _ = this.update(cx, |view, cx| {
                    view.nav_history_menu_opening = false;
                    view.nav_history_menu_context = None;
                    cx.notify();
                });
                warn!(%err, "Failed to open navigation history menu popup");
            }
        })
        .detach();
    }

    fn open_tab_context_menu(
        &mut self,
        tab_id: TabId,
        cursor_pos: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(flags) = resolve_tab_context_menu_flags(&self.state, tab_id) else {
            return;
        };
        if matches!(self.shortcut_edit, ShortcutEditState::Recording { .. }) {
            self.shortcut_edit = ShortcutEditState::Idle;
        }
        self.select_state.dismiss();
        self.menu_popup_opening = false;
        if let Some(existing) = self.menu_window.take() {
            let _ = existing.update(cx, |_, win, _| {
                win.remove_window();
            });
        }
        self.close_tab_context_menu(cx);

        let parent_bounds = window.bounds();
        let area_bounds = window
            .display(cx)
            .map(|d| d.bounds())
            .unwrap_or(parent_bounds);
        let raw_x = f32::from(parent_bounds.origin.x + cursor_pos.x);
        let raw_y = f32::from(parent_bounds.origin.y + cursor_pos.y);
        let (clamped_x, clamped_y) = clamp_context_menu_origin(
            raw_x,
            raw_y,
            TAB_CONTEXT_MENU_WIDTH,
            TAB_CONTEXT_MENU_HEIGHT,
            f32::from(area_bounds.origin.x),
            f32::from(area_bounds.origin.y),
            f32::from(area_bounds.size.width),
            f32::from(area_bounds.size.height),
        );
        let popup_bounds = bounds(
            point(px(clamped_x), px(clamped_y)),
            size(px(TAB_CONTEXT_MENU_WIDTH), px(TAB_CONTEXT_MENU_HEIGHT)),
        );

        let weak_self = cx.entity().downgrade();
        let on_action = Rc::new(move |action: TabContextAction, app: &mut App| {
            let weak = weak_self.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.popup_dismiss_watcher_gen = this.popup_dismiss_watcher_gen.wrapping_add(1);
                    this.tab_context_menu_window = None;
                    this.execute_tab_context_action(tab_id, action, cx);
                });
            })
            .detach();
        });

        self.tab_context_menu_opening = true;
        cx.notify();
        let palette = UiPalette::from_stylesheet(&self.stylesheet);
        let language = self.settings.language;
        let hints = resolve_tab_context_menu_hints(&self.settings.shortcuts);
        let customizing_toolbar = self.customize_toolbar_active;
        let bg_test = is_background_test_mode();
        let cursor_screen_px = capture_cursor_screen_pos();
        let parent_scale = window.scale_factor();
        let area_left_px = (f32::from(area_bounds.origin.x) * parent_scale).round() as i32;
        let area_top_px = (f32::from(area_bounds.origin.y) * parent_scale).round() as i32;
        let area_right_px = (f32::from(area_bounds.origin.x + area_bounds.size.width)
            * parent_scale)
            .round() as i32;
        let area_bottom_px = (f32::from(area_bounds.origin.y + area_bounds.size.height)
            * parent_scale)
            .round() as i32;
        let open_task = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(popup_bounds)),
                titlebar: None,
                focus: false,
                show: false,
                kind: WindowKind::PopUp,
                is_resizable: false,
                is_minimizable: false,
                window_background: WindowBackgroundAppearance::Transparent,
                app_id: Some("vetra-tab-menu".to_string()),
                ..Default::default()
            },
            move |win, cx| {
                cx.new(|cx| {
                    TabContextMenuView::new(
                        palette,
                        language,
                        flags,
                        hints,
                        customizing_toolbar,
                        on_action,
                        win,
                        cx,
                    )
                })
            },
        );

        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, parent_scale));
                let w_px = (TAB_CONTEXT_MENU_WIDTH * sf).round().max(1.0) as i32;
                let h_px = (TAB_CONTEXT_MENU_HEIGHT * sf).round().max(1.0) as i32;
                let (target_x_px, target_y_px) = if let Some((cx_px, cy_px)) = cursor_screen_px {
                    let offset_px =
                        (NAV_HISTORY_CONTEXT_CURSOR_OFFSET_PX * sf).round().max(1.0) as i32;
                    align_popup_hwnd_origin_for_cursor(
                        cx_px,
                        cy_px,
                        w_px,
                        h_px,
                        area_left_px,
                        area_top_px,
                        area_right_px,
                        area_bottom_px,
                        offset_px,
                    )
                } else {
                    (
                        (clamped_x * sf).round() as i32,
                        (clamped_y * sf).round() as i32,
                    )
                };
                configure_frameless_popup_menu_hwnd(
                    popup_hwnd,
                    target_x_px,
                    target_y_px,
                    TAB_CONTEXT_MENU_WIDTH,
                    TAB_CONTEXT_MENU_HEIGHT,
                    sf,
                    bg_test,
                );
                let _ = handle.update(cx, |_, win, cx| {
                    win.refresh();
                    cx.notify();
                });
                let _ = this.update(cx, |view, cx| {
                    view.tab_context_menu_opening = false;
                    view.tab_context_menu_window = Some(handle);
                    if !bg_test {
                        view.spawn_popup_dismiss_watcher(popup_hwnd, cx);
                    }
                });
            }
            Err(err) => {
                let _ = this.update(cx, |view, cx| {
                    view.tab_context_menu_opening = false;
                    cx.notify();
                });
                warn!(%err, "Failed to open tab context menu popup");
            }
        })
        .detach();
    }

    fn update_pointer_near_top(&mut self, near_top: bool) -> bool {
        if near_top == self.pointer_near_top {
            return false;
        }
        self.pointer_near_top = near_top;
        let mut changed = false;
        if self.settings.auto_hide_tabs {
            self.state.set_panel_visible("tab-bar", near_top);
            changed = true;
        }
        if let Some(ref mut se) = self.script_engine
            && let Ok(cmds) = se.emit_event(BrowserEvent::PointerTopEdge(near_top))
        {
            self.apply_script_commands(cmds);
            changed = true;
        }
        changed
    }

    fn toggle_menu_popup(
        &mut self,
        fallback_y: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(self.shortcut_edit, ShortcutEditState::Recording { .. }) {
            self.shortcut_edit = ShortcutEditState::Idle;
        }
        self.select_state.dismiss();
        let was_open = self.is_menu_popup_open(cx);
        let recently_closed = was_menu_recently_closed(self.menu_popup_closed_at, Instant::now());
        self.menu_popup_closed_at = None;
        self.close_all_popup_menus(cx);
        if was_open || recently_closed {
            cx.notify();
            return;
        }

        let parent_bounds = window.bounds();
        let area_bounds = window
            .display(cx)
            .map(|d| d.bounds())
            .unwrap_or(parent_bounds);
        let parent_hwnd_raw = raw_window_hwnd_usize(window);
        let parent_scale = window.scale_factor();
        let popup_w = MENU_POPUP_WIDTH;
        let popup_h = MENU_POPUP_HEIGHT;
        let (local_x, local_y) = if let Some(btn_bounds) = *self.menu_btn_bounds.borrow() {
            let right_edge = btn_bounds.origin.x + btn_bounds.size.width;
            let x = (right_edge - px(popup_w)).max(px(4.0));
            let y = btn_bounds.origin.y + btn_bounds.size.height + px(4.0);
            (x, y)
        } else {
            (
                parent_bounds.size.width - px(popup_w + 8.0),
                fallback_y + px(20.0),
            )
        };
        let popup_x = f32::from(parent_bounds.origin.x + local_x);
        let popup_y = f32::from(parent_bounds.origin.y + local_y);
        let (clamped_x, clamped_y) = clamp_context_menu_origin(
            popup_x,
            popup_y,
            popup_w,
            popup_h,
            f32::from(area_bounds.origin.x),
            f32::from(area_bounds.origin.y),
            f32::from(area_bounds.size.width),
            f32::from(area_bounds.size.height),
        );
        let popup_bounds = bounds(
            point(px(clamped_x), px(clamped_y)),
            size(px(popup_w), px(popup_h)),
        );
        let anchor_screen_px = client_point_to_screen_px(
            parent_hwnd_raw,
            f32::from(local_x),
            f32::from(local_y),
            parent_scale,
        );
        let area_left_px = (f32::from(area_bounds.origin.x) * parent_scale).round() as i32;
        let area_top_px = (f32::from(area_bounds.origin.y) * parent_scale).round() as i32;
        let area_right_px = (f32::from(area_bounds.origin.x + area_bounds.size.width)
            * parent_scale)
            .round() as i32;
        let area_bottom_px = (f32::from(area_bounds.origin.y + area_bounds.size.height)
            * parent_scale)
            .round() as i32;

        let weak_for_customize = cx.entity().downgrade();
        let on_toggle_customize = Rc::new(move |app: &mut App| {
            let weak = weak_for_customize.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.popup_dismiss_watcher_gen = this.popup_dismiss_watcher_gen.wrapping_add(1);
                    this.menu_window = None;
                    this.set_customize_toolbar_active(!this.customize_toolbar_active, cx);
                });
            })
            .detach();
        });

        let weak_for_history = cx.entity().downgrade();
        let on_open_history = Rc::new(move |app: &mut App| {
            let weak = weak_for_history.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.popup_dismiss_watcher_gen = this.popup_dismiss_watcher_gen.wrapping_add(1);
                    this.menu_window = None;
                    this.open_internal_tab(InternalPage::History, cx);
                });
            })
            .detach();
        });

        let weak_for_settings = cx.entity().downgrade();
        let on_open_settings = Rc::new(move |app: &mut App| {
            let weak = weak_for_settings.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.popup_dismiss_watcher_gen = this.popup_dismiss_watcher_gen.wrapping_add(1);
                    this.menu_window = None;
                    this.open_internal_tab(InternalPage::Settings, cx);
                });
            })
            .detach();
        });

        let weak_for_about = cx.entity().downgrade();
        let on_open_about = Rc::new(move |app: &mut App| {
            let weak = weak_for_about.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.popup_dismiss_watcher_gen = this.popup_dismiss_watcher_gen.wrapping_add(1);
                    this.menu_window = None;
                    this.open_internal_tab(InternalPage::About, cx);
                });
            })
            .detach();
        });

        let main_window_handle = Window::window_handle(window).downcast::<VetraWindow>();
        let main_handle_for_new_win = main_window_handle;
        let on_new_window = Rc::new(move |app: &mut App| {
            let Some(main_handle) = main_handle_for_new_win else {
                return;
            };
            app.spawn(async move |cx| {
                let _ = main_handle.update(cx, |this, main_win, cx| {
                    this.popup_dismiss_watcher_gen = this.popup_dismiss_watcher_gen.wrapping_add(1);
                    this.menu_window = None;
                    this.open_new_window(main_win, cx);
                });
            })
            .detach();
        });
        let on_exit = Rc::new(move |app: &mut App| {
            let Some(main_handle) = main_window_handle else {
                app.quit();
                return;
            };
            app.spawn(async move |cx| {
                let _ = main_handle.update(cx, |this, main_win, cx| {
                    this.popup_dismiss_watcher_gen = this.popup_dismiss_watcher_gen.wrapping_add(1);
                    this.menu_window = None;
                    this.exit_app(main_win, cx);
                });
            })
            .detach();
        });

        self.menu_popup_opening = true;
        cx.notify();
        let palette = UiPalette::from_stylesheet(&self.stylesheet);
        let language = self.settings.language;
        let customizing_toolbar = self.customize_toolbar_active;
        let bg_test = is_background_test_mode();
        let new_window_hint = self
            .settings
            .shortcuts
            .primary_display(ShortcutAction::NewWindow)
            .map(SharedString::from);
        let history_hint = self
            .settings
            .shortcuts
            .primary_display(ShortcutAction::OpenHistory)
            .map(SharedString::from);
        let settings_hint = self
            .settings
            .shortcuts
            .primary_display(ShortcutAction::OpenSettings)
            .map(SharedString::from);
        let exit_hint = self
            .settings
            .shortcuts
            .primary_display(ShortcutAction::ExitApp)
            .map(SharedString::from);
        let open_task = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(popup_bounds)),
                titlebar: None,
                focus: false,
                show: false,
                kind: WindowKind::PopUp,
                is_resizable: false,
                is_minimizable: false,
                window_background: WindowBackgroundAppearance::Transparent,
                app_id: Some("vetra-menu".to_string()),
                ..Default::default()
            },
            move |win, cx| {
                cx.new(|cx| {
                    MenuPopupView::new(
                        palette,
                        language,
                        new_window_hint,
                        history_hint,
                        settings_hint,
                        exit_hint,
                        customizing_toolbar,
                        on_new_window,
                        on_toggle_customize,
                        on_open_history,
                        on_open_settings,
                        on_open_about,
                        on_exit,
                        win,
                        cx,
                    )
                })
            },
        );

        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, parent_scale));
                let w_px = (popup_w * sf).round().max(1.0) as i32;
                let h_px = (popup_h * sf).round().max(1.0) as i32;
                let (target_x_px, target_y_px) = if let Some((ax_px, ay_px)) = anchor_screen_px {
                    align_popup_hwnd_origin_for_anchor(
                        ax_px,
                        ay_px,
                        w_px,
                        h_px,
                        area_left_px,
                        area_top_px,
                        area_right_px,
                        area_bottom_px,
                    )
                } else {
                    (
                        (f32::from(popup_x) * sf).round() as i32,
                        (f32::from(popup_y) * sf).round() as i32,
                    )
                };
                configure_frameless_popup_menu_hwnd(
                    popup_hwnd,
                    target_x_px,
                    target_y_px,
                    popup_w,
                    popup_h,
                    sf,
                    bg_test,
                );
                let _ = handle.update(cx, |_, win, cx| {
                    win.refresh();
                    cx.notify();
                });
                let _ = this.update(cx, |view, cx| {
                    view.menu_popup_opening = false;
                    view.menu_window = Some(handle);
                    if !bg_test {
                        view.spawn_popup_dismiss_watcher(popup_hwnd, cx);
                    }
                });
            }
            Err(err) => {
                let _ = this.update(cx, |view, cx| {
                    view.menu_popup_opening = false;
                    cx.notify();
                });
                warn!(%err, "Failed to open menu popup");
            }
        })
        .detach();
    }

    fn set_customize_toolbar_active(&mut self, active: bool, cx: &mut Context<Self>) {
        if self.customize_toolbar_active == active {
            return;
        }
        self.customize_toolbar_active = active;
        self.toolbar_drag = None;
        self.toolbar_drag_generation = self.toolbar_drag_generation.wrapping_add(1);
        self.tab_drag = None;
        self.tab_drag_generation = self.tab_drag_generation.wrapping_add(1);
        self.tab_slide_offsets.clear();
        self.tab_slide_last_step = None;
        self.palette_drag = None;
        self.palette_drag_generation = self.palette_drag_generation.wrapping_add(1);
        self.window_controls_drag = None;
        self.chrome_bar_drag = None;
        self.hide_drag_ghost(cx);
        if active {
            self.customize_toolbar_started_at = Some(Instant::now());
            self.address_focused = false;
            self.address_dragging = false;
            self.nav_press_state = None;
            *self.nav_hold_task.borrow_mut() = None;
            let _ = self.engine.focus_host();
        } else {
            self.customize_toolbar_started_at = None;
            self.close_customize_toolbar_bar(cx);
        }
        if let Some(menu) = self.menu_window {
            let _ = menu.update(cx, |view, _win, cx| {
                view.set_customizing_toolbar(active, cx);
            });
        }
        if let Some(tb_menu) = self.toolbar_context_menu_window {
            let _ = tb_menu.update(cx, |view, _win, cx| {
                view.set_customizing_toolbar(active, cx);
            });
        }
        cx.notify();
    }

    fn panel_items(&self, panel: ChromePanel) -> &[ToolbarItem] {
        match panel {
            ChromePanel::TabBar => &self.settings.tab_bar_items,
            ChromePanel::UrlBar => &self.settings.url_bar_items,
        }
    }

    fn panel_items_mut(&mut self, panel: ChromePanel) -> &mut Vec<ToolbarItem> {
        match panel {
            ChromePanel::TabBar => &mut self.settings.tab_bar_items,
            ChromePanel::UrlBar => &mut self.settings.url_bar_items,
        }
    }

    fn global_panel_keys(&self, panel: ChromePanel) -> Vec<ToolbarItemKey> {
        global_panel_keys_for(&self.settings, panel)
    }

    fn key_for_panel_index(&self, panel: ChromePanel, index: usize) -> Option<ToolbarItemKey> {
        self.global_panel_keys(panel).get(index).copied()
    }

    fn set_customize_palette_drop_hover(&self, hover: bool, cx: &mut Context<Self>) {
        if let Some(bar) = self.customize_toolbar_bar_window {
            let _ = bar.update(cx, |view, _win, cx| {
                view.set_drop_hover(hover, cx);
            });
        }
    }

    fn sync_customize_palette_state(&self, cx: &mut Context<Self>) {
        if let Some(bar) = self.customize_toolbar_bar_window {
            let available =
                available_palette_items(&self.settings.tab_bar_items, &self.settings.url_bar_items);
            let is_default = is_toolbar_layout_default(&self.settings);
            let _ = bar.update(cx, |view, _win, cx| {
                view.set_available_items(available, cx);
                view.set_is_default_order(is_default, cx);
                view.set_drop_hover(false, cx);
            });
        }
    }

    fn remove_toolbar_item_at(&mut self, panel: ChromePanel, index: usize, cx: &mut Context<Self>) {
        let items = self.panel_items_mut(panel);
        if index >= items.len() {
            return;
        }
        items.remove(index);
        if let Err(err) = self.settings.save_to_file(&self.config.settings_path) {
            warn!(%err, path = %self.config.settings_path.display(), "Failed to save settings");
        }
        self.sync_customize_palette_state(cx);
        cx.notify();
    }

    fn begin_tab_drag(&mut self, tab_id: TabId, pointer_x: f32, cx: &mut Context<Self>) {
        if self.customize_toolbar_active || self.state.tabs.len() <= 1 {
            return;
        }
        let residual_slide_x = self
            .tab_slide_offsets
            .get(&tab_id)
            .map(|s| s.x)
            .unwrap_or(0.0);
        let item_visual_left = self
            .tab_bounds
            .borrow()
            .get(&tab_id)
            .map(|b| f32::from(b.origin.x) + residual_slide_x)
            .unwrap_or(pointer_x);
        let generation = self.tab_drag_generation.wrapping_add(1);
        self.tab_drag_generation = generation;
        self.tab_drag = Some(TabDragState {
            tab_id,
            start_x: pointer_x,
            grab_offset_x: pointer_x - item_visual_left,
            current_x: pointer_x,
            turn_anchor_left: item_visual_left,
            move_dir: 0,
            dragging: false,
            dirty: false,
        });
        let weak_this = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let still_active = weak_this
                    .update(cx, |this, cx| {
                        if this.tab_drag_generation != generation
                            || this.tab_drag.is_none()
                            || this.customize_toolbar_active
                        {
                            return false;
                        }
                        if !left_mouse_button_down() {
                            this.finish_tab_drag(cx);
                            return false;
                        }
                        if let Some((sx, sy)) = capture_cursor_screen_pos() {
                            this.update_tab_drag_at_screen_pos(sx, sy, cx);
                        }
                        true
                    })
                    .unwrap_or(false);
                if !still_active {
                    break;
                }
            }
        })
        .detach();
    }

    fn update_tab_drag_at_screen_pos(&mut self, sx: i32, sy: i32, cx: &mut Context<Self>) {
        let Some(mut drag) = self.tab_drag else {
            return;
        };
        if !self.state.tabs.iter().any(|t| t.id == drag.tab_id) {
            self.finish_tab_drag(cx);
            return;
        }
        let parent_hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        let scale = sanitize_scale_factor(f32::from_bits(
            self.window_scale_bits.load(Ordering::Relaxed),
        ));
        let Some((cur_x, _cur_y)) = screen_point_to_client_logical(parent_hwnd_raw, sx, sy, scale)
        else {
            return;
        };
        let pointer_moved = (cur_x - drag.current_x).abs() > 0.25;
        drag.current_x = cur_x;

        let mut became_dragging = false;
        if !drag.dragging {
            if (cur_x - drag.start_x).abs() < TAB_DRAG_THRESHOLD_PX {
                self.tab_drag = Some(drag);
                return;
            }
            drag.dragging = true;
            became_dragging = true;
            self.tab_slide_offsets.remove(&drag.tab_id);
            self.close_all_popup_menus(cx);
            tracing::debug!(tab_id = drag.tab_id.0, cur_x, "begin_tab_drag");
        }

        let mut layout_changed = false;
        let vp_opt = *self.tab_strip_viewport_bounds.borrow();
        let (vp_left, vp_right) = vp_opt
            .map(|vp| {
                let l = f32::from(vp.origin.x);
                (l, l + f32::from(vp.size.width))
            })
            .unwrap_or((f32::NEG_INFINITY, f32::INFINITY));
        let max_scroll_px = f32::from(self.tab_bar_scroll.max_offset().x).abs();
        if max_scroll_px > 0.5 && vp_opt.is_some() {
            let delta = compute_tab_drag_autoscroll_delta(cur_x, vp_left, vp_right);
            if delta.abs() > 0.01 {
                let cur_scroll =
                    (-f32::from(self.tab_bar_scroll.offset().x)).clamp(0.0, max_scroll_px);
                let next_scroll = (cur_scroll + delta).clamp(0.0, max_scroll_px);
                let applied = next_scroll - cur_scroll;
                if applied.abs() > 0.01 {
                    self.tab_bar_scroll
                        .set_offset(point(px(-next_scroll), px(0.0)));
                    for b in self.tab_bounds.borrow_mut().values_mut() {
                        b.origin.x -= px(applied);
                    }
                    drag.turn_anchor_left -= applied;
                    layout_changed = true;
                }
            }
        }

        let tab_ids: Vec<TabId> = self.state.tabs.iter().map(|t| t.id).collect();
        let bounds_list: Vec<(TabId, f32, f32)> = {
            let map = self.tab_bounds.borrow();
            tab_ids
                .iter()
                .copied()
                .filter_map(|id| {
                    map.get(&id)
                        .map(|b| (id, f32::from(b.origin.x), f32::from(b.size.width)))
                })
                .collect()
        };
        if let Some(new_idx) =
            step_tab_drag_reorder(&mut drag, &tab_ids, &bounds_list, vp_left, vp_right)
            && let Some((prev_idx, final_idx)) = self.state.move_tab(drag.tab_id, new_idx)
        {
            let next_order: Vec<TabId> = self.state.tabs.iter().map(|t| t.id).collect();
            let raw_gap = self
                .stylesheet
                .resolve(Some("tab-bar"), &[])
                .gap
                .unwrap_or(6.0)
                .max(0.0);
            let gap_px = snap_to_device_px(raw_gap, scale);
            let predicted = predict_tab_slot_lefts(&next_order, &bounds_list, gap_px);
            if !predicted.is_empty() {
                let mut map = self.tab_bounds.borrow_mut();
                for (id, new_left, new_w) in predicted {
                    if id != drag.tab_id
                        && let Some(&(_, old_left, _)) =
                            bounds_list.iter().find(|(b_id, _, _)| *b_id == id)
                    {
                        let slide_delta = old_left - new_left;
                        if slide_delta.abs() > 0.1 {
                            self.tab_slide_offsets
                                .entry(id)
                                .or_default()
                                .add_delta(slide_delta);
                        }
                    }
                    if let Some(b) = map.get_mut(&id) {
                        b.origin.x = px(new_left);
                        b.size.width = px(new_w);
                    }
                }
                self.tab_slide_last_step = None;
            }
            tracing::debug!(
                tab_id = drag.tab_id.0,
                prev_idx,
                final_idx,
                cur_x,
                "tab_drag reorder"
            );
            drag.dirty = true;
            layout_changed = true;
        }

        self.tab_drag = Some(drag);
        if became_dragging || pointer_moved || layout_changed {
            cx.notify();
        }
    }

    fn finish_tab_drag(&mut self, cx: &mut Context<Self>) {
        self.tab_drag_generation = self.tab_drag_generation.wrapping_add(1);
        let Some(drag) = self.tab_drag.take() else {
            return;
        };
        if !drag.dragging {
            return;
        }
        tracing::debug!(
            tab_id = drag.tab_id.0,
            dirty = drag.dirty,
            "finish_tab_drag"
        );
        if let Some(b) = self.tab_bounds.borrow().get(&drag.tab_id) {
            let slot_left = f32::from(b.origin.x);
            let dragged_w = f32::from(b.size.width);
            let (vp_left, vp_right) = (*self.tab_strip_viewport_bounds.borrow())
                .map(|vp| {
                    let l = f32::from(vp.origin.x);
                    (l, l + f32::from(vp.size.width))
                })
                .unwrap_or((f32::NEG_INFINITY, f32::INFINITY));
            let remaining_dx =
                compute_tab_drag_visual_dx(drag, slot_left, dragged_w, vp_left, vp_right);
            if remaining_dx.abs() > 0.1 {
                self.tab_slide_offsets
                    .entry(drag.tab_id)
                    .or_default()
                    .set_exact(remaining_dx);
                self.tab_slide_last_step = None;
            }
        }
        if drag.dirty {
            self.sync_session_persistence(Instant::now(), false);
        }
        cx.notify();
    }

    fn finish_toolbar_drag(&mut self, cx: &mut Context<Self>) {
        self.toolbar_drag_generation = self.toolbar_drag_generation.wrapping_add(1);
        let Some(drag) = self.toolbar_drag.take() else {
            return;
        };
        tracing::debug!(
            panel = ?drag.panel,
            index = drag.index,
            dirty = drag.dirty,
            over_palette = drag.over_palette,
            "finish_toolbar_drag"
        );
        self.hide_drag_ghost(cx);
        if drag.over_palette {
            self.remove_toolbar_item_at(drag.panel, drag.index, cx);
        } else {
            if drag.dirty {
                if let Err(err) = self.settings.save_to_file(&self.config.settings_path) {
                    warn!(%err, path = %self.config.settings_path.display(), "Failed to save settings");
                }
                self.sync_customize_palette_state(cx);
            }
            cx.notify();
        }
    }

    fn update_toolbar_drag_at_screen_pos(&mut self, sx: i32, sy: i32, cx: &mut Context<Self>) {
        let Some(mut drag) = self.toolbar_drag else {
            return;
        };
        let palette_hwnd = self.customize_toolbar_bar_hwnd;
        let parent_hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        let scale = self
            .customize_toolbar_bar_last_anchor
            .map(|(_, _, _, _, sf)| sf)
            .unwrap_or(1.0);
        self.move_drag_ghost(sx, sy, scale, cx);
        let Some((cur_x, cur_y)) = screen_point_to_client_logical(parent_hwnd_raw, sx, sy, scale)
        else {
            return;
        };
        drag.current_x = cur_x;

        let over_palette = palette_hwnd != 0 && is_point_inside_hwnd_rect(palette_hwnd, sx, sy);
        let over_palette_changed = over_palette != drag.over_palette;
        if over_palette_changed {
            drag.over_palette = over_palette;
            self.set_customize_palette_drop_hover(over_palette, cx);
        }

        let mut layout_changed = false;
        if !over_palette {
            let tab_h = self.measured_tab_bar_height.get();
            let url_h = self.measured_url_bar_height.get();
            let (top_panel, bottom_panel, split_y) = if self.settings.tab_bar_above_url_bar {
                (ChromePanel::TabBar, ChromePanel::UrlBar, tab_h.max(24.0))
            } else {
                (ChromePanel::UrlBar, ChromePanel::TabBar, url_h.max(24.0))
            };
            // Hysteresis around the seam between bars prevents jittering transfers.
            let hysteresis = 4.0;
            let target_panel = if drag.panel == top_panel {
                if cur_y > split_y + hysteresis {
                    bottom_panel
                } else {
                    top_panel
                }
            } else if cur_y < split_y - hysteresis {
                top_panel
            } else {
                bottom_panel
            };

            if target_panel != drag.panel {
                let source_panel = drag.panel;
                let target_keys = self.global_panel_keys(target_panel);
                let target_bounds: Vec<(ToolbarItemKey, f32, f32)> = target_keys
                    .iter()
                    .copied()
                    .filter_map(|k| {
                        self.toolbar_item_bounds
                            .get(&k)
                            .and_then(|slot| *slot.borrow())
                            .map(|b| (k, f32::from(b.origin.x), f32::from(b.size.width)))
                    })
                    .collect();
                let insert_idx =
                    compute_toolbar_insert_index_by_key(&target_keys, cur_x, &target_bounds);
                let controls_on_target_left = self.settings.window_controls_side
                    == WindowControlsSide::Left
                    && target_panel == top_panel;
                let prev_idx = drag.index;
                let new_idx = self.apply_toolbar_panel_transfer(
                    source_panel,
                    prev_idx,
                    target_panel,
                    insert_idx,
                    controls_on_target_left,
                );
                tracing::debug!(
                    ?source_panel,
                    prev_idx,
                    ?target_panel,
                    insert_idx,
                    new_idx,
                    cur_x,
                    cur_y,
                    split_y,
                    ?target_bounds,
                    "toolbar_drag transfer"
                );
                drag.panel = target_panel;
                drag.index = new_idx;
                drag.dirty = true;
                layout_changed = true;
            } else {
                let keys = self.global_panel_keys(drag.panel);
                let bounds_list: Vec<(ToolbarItemKey, f32, f32)> = keys
                    .iter()
                    .copied()
                    .filter_map(|k| {
                        self.toolbar_item_bounds
                            .get(&k)
                            .and_then(|slot| *slot.borrow())
                            .map(|b| (k, f32::from(b.origin.x), f32::from(b.size.width)))
                    })
                    .collect();
                if let Some((next_keys, new_idx)) =
                    compute_toolbar_reorder_by_key(&keys, drag.index, cur_x, &bounds_list)
                {
                    tracing::debug!(
                        panel = ?drag.panel,
                        prev_idx = drag.index,
                        new_idx,
                        cur_x,
                        cur_y,
                        ?next_keys,
                        ?bounds_list,
                        "toolbar_drag reorder"
                    );
                    self.apply_toolbar_reorder_in_panel(drag.panel, next_keys, Some(new_idx));
                    drag.index = new_idx;
                    drag.dirty = true;
                    layout_changed = true;
                }
            }
        }
        self.toolbar_drag = Some(drag);
        if over_palette_changed || layout_changed {
            cx.notify();
        }
    }

    fn begin_toolbar_drag(
        &mut self,
        panel: ChromePanel,
        index: usize,
        pointer_x: f32,
        cx: &mut Context<Self>,
    ) {
        self.close_all_popup_menus(cx);
        let _ = self.engine.focus_host();
        let Some(&dragged_item) = self.panel_items(panel).get(index) else {
            return;
        };
        let key = self.key_for_panel_index(panel, index);
        let item_left = key
            .and_then(|k| self.toolbar_item_bounds.get(&k))
            .and_then(|slot| *slot.borrow())
            .map(|b| f32::from(b.origin.x))
            .unwrap_or(pointer_x);
        tracing::debug!(
            ?panel,
            index,
            ?dragged_item,
            pointer_x,
            item_left,
            "begin_toolbar_drag"
        );
        let generation = self.toolbar_drag_generation.wrapping_add(1);
        self.toolbar_drag_generation = generation;
        self.toolbar_drag = Some(ToolbarDragState {
            panel,
            index,
            grab_offset_x: pointer_x - item_left,
            current_x: pointer_x,
            dirty: false,
            over_palette: false,
        });
        let scale = self
            .customize_toolbar_bar_last_anchor
            .map(|(_, _, _, _, sf)| sf)
            .unwrap_or(1.0);
        if let Some((sx, sy)) = capture_cursor_screen_pos() {
            self.show_drag_ghost(dragged_item, sx, sy, scale, cx);
        }
        let weak_this = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let still_active = weak_this
                    .update(cx, |this, cx| {
                        if this.toolbar_drag_generation != generation
                            || this.toolbar_drag.is_none()
                            || !this.customize_toolbar_active
                        {
                            return false;
                        }
                        if !left_mouse_button_down() {
                            this.finish_toolbar_drag(cx);
                            return false;
                        }
                        if let Some((sx, sy)) = capture_cursor_screen_pos() {
                            this.update_toolbar_drag_at_screen_pos(sx, sy, cx);
                        }
                        true
                    })
                    .unwrap_or(false);
                if !still_active {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn begin_palette_item_drag(&mut self, item: ToolbarItem, cx: &mut Context<Self>) {
        self.close_all_popup_menus(cx);
        self.toolbar_drag = None;
        self.toolbar_drag_generation = self.toolbar_drag_generation.wrapping_add(1);
        let generation = self.palette_drag_generation.wrapping_add(1);
        self.palette_drag_generation = generation;
        self.palette_drag = Some(PaletteDragState {
            generation,
            placed: None,
        });
        let initial_scale = self
            .customize_toolbar_bar_last_anchor
            .map(|(_, _, _, _, sf)| sf)
            .unwrap_or(1.0);
        if let Some((sx, sy)) = capture_cursor_screen_pos() {
            self.show_drag_ghost(item, sx, sy, initial_scale, cx);
        }
        let parent_hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        let weak_this = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let still_active = weak_this
                    .update(cx, |this, cx| {
                        let Some(mut drag) = this.palette_drag else {
                            this.hide_drag_ghost(cx);
                            return false;
                        };
                        if drag.generation != generation || !this.customize_toolbar_active {
                            this.hide_drag_ghost(cx);
                            return false;
                        }
                        if !left_mouse_button_down() {
                            this.palette_drag = None;
                            this.hide_drag_ghost(cx);
                            if drag.placed.is_some() {
                                if let Err(err) =
                                    this.settings.save_to_file(&this.config.settings_path)
                                {
                                    warn!(%err, path = %this.config.settings_path.display(), "Failed to save settings");
                                }
                            }
                            this.sync_customize_palette_state(cx);
                            cx.notify();
                            return false;
                        }
                        let Some((sx, sy)) = capture_cursor_screen_pos() else {
                            return true;
                        };
                        let palette_hwnd = this.customize_toolbar_bar_hwnd;
                        let over_palette = is_point_inside_hwnd_rect(palette_hwnd, sx, sy);
                        let scale = this
                            .customize_toolbar_bar_last_anchor
                            .map(|(_, _, _, _, sf)| sf)
                            .unwrap_or(1.0);
                        this.move_drag_ghost(sx, sy, scale, cx);
                        let Some((lx, ly)) =
                            screen_point_to_client_logical(parent_hwnd_raw, sx, sy, scale)
                        else {
                            return true;
                        };
                        let tab_h = this.measured_tab_bar_height.get();
                        let url_h = this.measured_url_bar_height.get();
                        let chrome_bottom = {
                            let measured = *this.expanded_chrome_bottom_y.borrow();
                            if measured > 1.0 {
                                measured
                            } else {
                                tab_h + url_h
                            }
                        };
                        let (top_panel, bottom_panel, split_y) =
                            if this.settings.tab_bar_above_url_bar {
                                (ChromePanel::TabBar, ChromePanel::UrlBar, tab_h.max(24.0))
                            } else {
                                (ChromePanel::UrlBar, ChromePanel::TabBar, url_h.max(24.0))
                            };
                        if !over_palette && ly >= 0.0 && ly <= chrome_bottom + 8.0 {
                            let target_panel = if ly < split_y {
                                top_panel
                            } else {
                                bottom_panel
                            };
                            let target_keys = this.global_panel_keys(target_panel);
                            let target_bounds: Vec<(ToolbarItemKey, f32, f32)> = target_keys
                                .iter()
                                .copied()
                                .filter_map(|k| {
                                    this.toolbar_item_bounds
                                        .get(&k)
                                        .and_then(|slot| *slot.borrow())
                                        .map(|b| (k, f32::from(b.origin.x), f32::from(b.size.width)))
                                })
                                .collect();
                            match drag.placed {
                                None => {
                                    let insert_idx = compute_toolbar_insert_index_by_key(
                                        &target_keys,
                                        lx,
                                        &target_bounds,
                                    );
                                    let items = this.panel_items_mut(target_panel);
                                    let clamped = insert_idx.min(items.len());
                                    items.insert(clamped, item);
                                    drag.placed = Some((target_panel, clamped));
                                    this.sync_customize_palette_state(cx);
                                }
                                Some((prev_panel, prev_idx)) => {
                                    if prev_panel != target_panel {
                                        let insert_idx = compute_toolbar_insert_index_by_key(
                                            &target_keys,
                                            lx,
                                            &target_bounds,
                                        );
                                        let controls_on_target_left =
                                            this.settings.window_controls_side
                                                == WindowControlsSide::Left
                                                && target_panel == top_panel;
                                        let new_idx = this.apply_toolbar_panel_transfer(
                                            prev_panel,
                                            prev_idx,
                                            target_panel,
                                            insert_idx,
                                            controls_on_target_left,
                                        );
                                        drag.placed = Some((target_panel, new_idx));
                                    } else if let Some((next_keys, new_idx)) =
                                        compute_toolbar_reorder_by_key(
                                            &target_keys,
                                            prev_idx,
                                            lx,
                                            &target_bounds,
                                        )
                                    {
                                        this.apply_toolbar_reorder_in_panel(
                                            target_panel,
                                            next_keys,
                                            Some(new_idx),
                                        );
                                        drag.placed = Some((target_panel, new_idx));
                                    }
                                }
                            }
                            this.palette_drag = Some(drag);
                            cx.notify();
                        } else if let Some((prev_panel, prev_idx)) = drag.placed {
                            let items = this.panel_items_mut(prev_panel);
                            if prev_idx < items.len() {
                                items.remove(prev_idx);
                            }
                            drag.placed = None;
                            this.palette_drag = Some(drag);
                            this.sync_customize_palette_state(cx);
                            cx.notify();
                        }
                        true
                    })
                    .unwrap_or(false);
                if !still_active {
                    break;
                }
            }
        })
        .detach();
    }

    fn apply_toolbar_reorder_in_panel(
        &mut self,
        panel: ChromePanel,
        next_keys: Vec<ToolbarItemKey>,
        dragged_new_index: Option<usize>,
    ) {
        let selector = match panel {
            ChromePanel::TabBar => "tab-bar",
            ChromePanel::UrlBar => "url-bar",
        };
        let gap_px = self
            .stylesheet
            .resolve(Some(selector), &[])
            .gap
            .unwrap_or(6.0)
            .max(0.0);
        let old_keys = self.global_panel_keys(panel);
        let old_bounds: Vec<(ToolbarItemKey, f32, f32)> = old_keys
            .iter()
            .copied()
            .filter_map(|key| {
                self.toolbar_item_bounds
                    .get(&key)
                    .and_then(|slot| *slot.borrow())
                    .map(|b| (key, f32::from(b.origin.x), f32::from(b.size.width)))
            })
            .collect();
        let dragged_key = dragged_new_index.and_then(|idx| next_keys.get(idx).copied());
        let predicted = predict_toolbar_slot_lefts_by_key(&next_keys, &old_bounds, gap_px);
        if !predicted.is_empty() {
            for (key, new_left, new_width) in predicted {
                if let Some(&(_, old_left, _)) =
                    old_bounds.iter().find(|(b_key, _, _)| *b_key == key)
                    && dragged_key != Some(key)
                {
                    let delta = old_left - new_left;
                    if delta.abs() > 0.1 {
                        self.toolbar_slide_offsets
                            .entry(key)
                            .or_default()
                            .add_delta(delta);
                    }
                }
                if let Some(slot) = self.toolbar_item_bounds.get(&key) {
                    let prev_y = slot.borrow().map(|b| b.origin.y).unwrap_or_else(|| px(0.0));
                    let prev_h = slot
                        .borrow()
                        .map(|b| b.size.height)
                        .unwrap_or_else(|| px(0.0));
                    *slot.borrow_mut() = Some(Bounds::new(
                        point(px(new_left), prev_y),
                        size(px(new_width), prev_h),
                    ));
                }
            }
            self.toolbar_slide_last_step = None;
        }
        *self.panel_items_mut(panel) = next_keys.into_iter().map(|k| k.item).collect();
    }

    fn apply_toolbar_panel_transfer(
        &mut self,
        source_panel: ChromePanel,
        source_index: usize,
        target_panel: ChromePanel,
        insert_idx: usize,
        controls_on_target_left: bool,
    ) -> usize {
        let panel_selector = |panel: ChromePanel| match panel {
            ChromePanel::TabBar => "tab-bar",
            ChromePanel::UrlBar => "url-bar",
        };
        let panel_gap_and_pl = |panel: ChromePanel| {
            let st = self.stylesheet.resolve(Some(panel_selector(panel)), &[]);
            let gap = st.gap.unwrap_or(6.0).max(0.0);
            let pl = st.padding.map(|p| p.left.max(0.0)).unwrap_or(8.0);
            (gap, pl)
        };
        let (source_gap, _) = panel_gap_and_pl(source_panel);
        let (target_gap, target_pl) = panel_gap_and_pl(target_panel);

        let old_source_keys = self.global_panel_keys(source_panel);
        let old_target_keys = self.global_panel_keys(target_panel);
        let Some(&dragged_key) = old_source_keys.get(source_index) else {
            return insert_idx;
        };

        let old_source_bounds: Vec<(ToolbarItemKey, f32, f32)> = old_source_keys
            .iter()
            .copied()
            .filter_map(|k| {
                self.toolbar_item_bounds
                    .get(&k)
                    .and_then(|slot| *slot.borrow())
                    .map(|b| (k, f32::from(b.origin.x), f32::from(b.size.width)))
            })
            .collect();
        let old_target_bounds: Vec<(ToolbarItemKey, f32, f32)> = old_target_keys
            .iter()
            .copied()
            .filter_map(|k| {
                self.toolbar_item_bounds
                    .get(&k)
                    .and_then(|slot| *slot.borrow())
                    .map(|b| (k, f32::from(b.origin.x), f32::from(b.size.width)))
            })
            .collect();
        let dragged_width = self
            .toolbar_item_bounds
            .get(&dragged_key)
            .and_then(|slot| *slot.borrow())
            .map(|b| f32::from(b.size.width))
            .unwrap_or(32.0);

        let mut next_source_keys = old_source_keys;
        let removed = next_source_keys.remove(source_index);
        let mut next_target_keys = old_target_keys;
        let clamped_idx = insert_idx.min(next_target_keys.len());
        next_target_keys.insert(clamped_idx, removed);

        let update_panel_bounds_and_slides =
            |this: &mut Self,
             order: &[ToolbarItemKey],
             old_bounds: &[(ToolbarItemKey, f32, f32)],
             lookup_bounds: &[(ToolbarItemKey, f32, f32)],
             gap_px: f32,
             skip_slide: Option<ToolbarItemKey>| {
                let predicted = predict_toolbar_slot_lefts_by_key(order, lookup_bounds, gap_px);
                for (key, new_left, new_width) in predicted {
                    if let Some(&(_, old_left, _)) =
                        old_bounds.iter().find(|(b_key, _, _)| *b_key == key)
                        && skip_slide != Some(key)
                    {
                        let delta = old_left - new_left;
                        if delta.abs() > 0.1 {
                            this.toolbar_slide_offsets
                                .entry(key)
                                .or_default()
                                .add_delta(delta);
                        }
                    }
                    if let Some(slot) = this.toolbar_item_bounds.get(&key) {
                        let prev_y = slot.borrow().map(|b| b.origin.y).unwrap_or_else(|| px(0.0));
                        let prev_h = slot
                            .borrow()
                            .map(|b| b.size.height)
                            .unwrap_or_else(|| px(0.0));
                        *slot.borrow_mut() = Some(Bounds::new(
                            point(px(new_left), prev_y),
                            size(px(new_width), prev_h),
                        ));
                    }
                }
            };

        update_panel_bounds_and_slides(
            self,
            &next_source_keys,
            &old_source_bounds,
            &old_source_bounds,
            source_gap,
            Some(dragged_key),
        );

        let fallback_start_x = if controls_on_target_left {
            WINDOW_CONTROLS_TOTAL_WIDTH_PX + target_pl
        } else {
            target_pl
        };
        let mut target_lookup_bounds = old_target_bounds.clone();
        if !target_lookup_bounds
            .iter()
            .any(|(k, _, _)| *k == dragged_key)
        {
            let seed_left = old_target_bounds
                .iter()
                .map(|(_, left, _)| *left)
                .fold(f32::INFINITY, f32::min);
            let seed_x = if seed_left.is_finite() {
                seed_left
            } else {
                fallback_start_x
            };
            target_lookup_bounds.push((dragged_key, seed_x, dragged_width));
        }
        update_panel_bounds_and_slides(
            self,
            &next_target_keys,
            &old_target_bounds,
            &target_lookup_bounds,
            target_gap,
            Some(dragged_key),
        );

        self.toolbar_slide_last_step = None;
        *self.panel_items_mut(source_panel) =
            next_source_keys.into_iter().map(|k| k.item).collect();
        *self.panel_items_mut(target_panel) =
            next_target_keys.into_iter().map(|k| k.item).collect();
        clamped_idx
    }

    fn hide_drag_ghost(&mut self, cx: &mut Context<Self>) {
        self.drag_ghost_item = None;
        self.drag_ghost_last_screen_pos = None;
        let hwnd = self.drag_ghost_hwnd;
        if hwnd != 0 {
            cx.foreground_executor()
                .spawn(async move {
                    hide_drag_ghost_hwnd(hwnd);
                })
                .detach();
        }
    }

    fn close_drag_ghost(&mut self, cx: &mut Context<Self>) {
        self.drag_ghost_opening = false;
        self.drag_ghost_hwnd = 0;
        self.drag_ghost_item = None;
        self.drag_ghost_last_screen_pos = None;
        if let Some(existing) = self.drag_ghost_window.take() {
            let _ = existing.update(cx, |_, win, _| {
                win.remove_window();
            });
        }
    }

    fn move_drag_ghost(
        &mut self,
        screen_x_px: i32,
        screen_y_px: i32,
        scale_factor: f32,
        cx: &mut Context<Self>,
    ) {
        let pos = (screen_x_px, screen_y_px, scale_factor);
        if self.drag_ghost_last_screen_pos == Some(pos) {
            return;
        }
        self.drag_ghost_last_screen_pos = Some(pos);
        let hwnd = self.drag_ghost_hwnd;
        let Some(item) = self.drag_ghost_item else {
            return;
        };
        if hwnd == 0 {
            return;
        }
        let (ghost_w, ghost_h) = toolbar_drag_ghost_size(item);
        let bg_test = is_background_test_mode();
        cx.foreground_executor()
            .spawn(async move {
                move_drag_ghost_hwnd(
                    hwnd,
                    screen_x_px,
                    screen_y_px,
                    ghost_w,
                    ghost_h,
                    scale_factor,
                    bg_test,
                );
            })
            .detach();
    }

    fn show_drag_ghost(
        &mut self,
        item: ToolbarItem,
        screen_x_px: i32,
        screen_y_px: i32,
        scale_factor: f32,
        cx: &mut Context<Self>,
    ) {
        self.drag_ghost_item = Some(item);
        self.drag_ghost_last_screen_pos = Some((screen_x_px, screen_y_px, scale_factor));
        let owner_hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        let palette = UiPalette::from_stylesheet(&self.stylesheet);
        let language = self.settings.language;
        let bg_test = is_background_test_mode();

        let (ghost_w, ghost_h) = toolbar_drag_ghost_size(item);
        if let Some(existing) = self.drag_ghost_window {
            let _ = existing.update(cx, |view, win, cx| {
                view.set_state(palette, language, item, cx);
                win.refresh();
                cx.notify();
            });
            let hwnd = self.drag_ghost_hwnd;
            cx.foreground_executor()
                .spawn(async move {
                    configure_drag_ghost_hwnd(
                        hwnd,
                        owner_hwnd_raw,
                        screen_x_px,
                        screen_y_px,
                        ghost_w,
                        ghost_h,
                        scale_factor,
                        bg_test,
                    );
                })
                .detach();
            return;
        }
        if self.drag_ghost_opening {
            return;
        }
        self.drag_ghost_opening = true;
        let s = if scale_factor.is_finite() && scale_factor > 0.01 {
            scale_factor
        } else {
            1.0
        };
        let ghost_bounds = bounds(
            point(
                px((screen_x_px as f32) / s - ghost_w * 0.5),
                px((screen_y_px as f32) / s - ghost_h * 0.5),
            ),
            size(px(ghost_w), px(ghost_h)),
        );
        let weak_this = cx.entity().downgrade();
        let open_task_cx = cx.to_async();
        cx.spawn(async move |_, _| {
            let opened = open_task_cx.update(|app| {
                app.open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(ghost_bounds)),
                        titlebar: None,
                        focus: false,
                        show: false,
                        kind: WindowKind::PopUp,
                        is_resizable: false,
                        is_minimizable: false,
                        window_background: WindowBackgroundAppearance::Transparent,
                        app_id: Some("vetra-toolbar-drag-ghost".to_string()),
                        ..Default::default()
                    },
                    move |_win, cx| cx.new(|_| ToolbarDragGhostView::new(palette, language, item)),
                )
            });
            match opened.await {
                Ok(handle) => {
                    let (ghost_hwnd, sf) = open_task_cx.update(|app| {
                        handle
                            .update(app, |_, win, _| {
                                (raw_window_hwnd_usize(win), win.scale_factor())
                            })
                            .unwrap_or((0, scale_factor))
                    });
                    let show_target = weak_this
                        .update(&mut open_task_cx.clone(), |view, cx| {
                            view.drag_ghost_opening = false;
                            view.drag_ghost_hwnd = ghost_hwnd;
                            view.drag_ghost_window = Some(handle);
                            if let Some(active_item) = view.drag_ghost_item {
                                let (cx_px, cy_px, cur_sf) = view
                                    .drag_ghost_last_screen_pos
                                    .unwrap_or((screen_x_px, screen_y_px, sf));
                                let _ = handle.update(cx, |ghost, win, cx| {
                                    ghost.set_state(
                                        UiPalette::from_stylesheet(&view.stylesheet),
                                        view.settings.language,
                                        active_item,
                                        cx,
                                    );
                                    win.refresh();
                                });
                                Some((cx_px, cy_px, cur_sf, active_item))
                            } else {
                                None
                            }
                        })
                        .ok()
                        .flatten();
                    if let Some((cx_px, cy_px, cur_sf, active_item)) = show_target {
                        let (gw, gh) = toolbar_drag_ghost_size(active_item);
                        configure_drag_ghost_hwnd(
                            ghost_hwnd,
                            owner_hwnd_raw,
                            cx_px,
                            cy_px,
                            gw,
                            gh,
                            cur_sf,
                            bg_test,
                        );
                        open_task_cx.update(|app| {
                            let _ = handle.update(app, |_, win, cx| {
                                win.refresh();
                                cx.notify();
                            });
                        });
                    } else {
                        hide_drag_ghost_hwnd(ghost_hwnd);
                    }
                }
                Err(err) => {
                    let _ = weak_this.update(&mut open_task_cx.clone(), |view, _| {
                        view.drag_ghost_opening = false;
                        view.drag_ghost_hwnd = 0;
                    });
                    warn!(%err, "Failed to open toolbar drag ghost window");
                }
            }
        })
        .detach();
    }

    fn close_customize_toolbar_bar(&mut self, cx: &mut Context<Self>) {
        self.customize_toolbar_bar_opening = false;
        self.customize_toolbar_bar_hwnd = 0;
        self.customize_toolbar_bar_last_anchor = None;
        self.customize_toolbar_scrim_last_rect = None;
        self.close_drag_ghost(cx);
        let scrim = std::mem::take(&mut self.customize_toolbar_scrim_hwnd);
        destroy_dimming_scrim_hwnd(scrim);
        if let Some(existing) = self.customize_toolbar_bar_window.take() {
            let _ = existing.update(cx, |_, win, _| {
                win.remove_window();
            });
        }
    }

    fn sync_customize_toolbar_bar_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.customize_toolbar_active {
            if self.customize_toolbar_bar_window.is_some()
                || self.customize_toolbar_bar_opening
                || self.customize_toolbar_scrim_hwnd != 0
            {
                self.close_customize_toolbar_bar(cx);
            }
            return;
        }

        let parent_bounds = window.bounds();
        let parent_scale = window.scale_factor();
        let parent_hwnd_raw = {
            let cached = self.window_hwnd.load(Ordering::Relaxed);
            if cached != 0 {
                cached
            } else {
                raw_window_hwnd_usize(window)
            }
        };
        let chrome_bottom = {
            let measured = *self.expanded_chrome_bottom_y.borrow();
            if measured > 1.0 {
                measured
            } else {
                self.measured_tab_bar_height.get() + self.measured_url_bar_height.get()
            }
        };
        let available_items =
            available_palette_items(&self.settings.tab_bar_items, &self.settings.url_bar_items);
        let bar_width = CUSTOMIZE_TOOLBAR_PALETTE_WIDTH;
        let bar_height = compute_customize_palette_height(available_items.len());
        let parent_vp = window.viewport_size();
        let vp_w = f32::from(parent_vp.width);
        let vp_h = f32::from(parent_vp.height);
        let bg_test = is_background_test_mode();

        let (client_x_px, client_y_px) =
            client_point_to_screen_px(parent_hwnd_raw, 0.0, 0.0, parent_scale).unwrap_or_else(
                || {
                    (
                        (f32::from(parent_bounds.origin.x) * parent_scale).round() as i32,
                        (f32::from(parent_bounds.origin.y) * parent_scale).round() as i32,
                    )
                },
            );
        let (_, scrim_y_px) =
            client_point_to_screen_px(parent_hwnd_raw, 0.0, chrome_bottom, parent_scale)
                .unwrap_or_else(|| {
                    (
                        client_x_px,
                        (f32::from(parent_bounds.origin.y + px(chrome_bottom)) * parent_scale)
                            .round() as i32,
                    )
                });
        let fallback_full_rect = fullscreen_anim::PhysicalRect {
            left: client_x_px,
            top: client_y_px,
            width: (vp_w * parent_scale).round().max(1.0) as i32,
            height: (vp_h * parent_scale).round().max(1.0) as i32,
        };
        let full_scrim_geom = query_modal_scrim_geometry(
            parent_hwnd_raw,
            fallback_full_rect,
            parent_scale,
            self.startup_system_window_frame,
            self.is_fullscreen() || window.is_fullscreen(),
        );
        let scrim_geom = compute_customize_scrim_geometry(full_scrim_geom, scrim_y_px);
        let scrim_created = self.customize_toolbar_scrim_hwnd == 0;
        let scrim_hwnd = ensure_dimming_scrim_hwnd(
            self.customize_toolbar_scrim_hwnd,
            parent_hwnd_raw,
            DimmingScrimInput::PassThrough,
        );
        self.customize_toolbar_scrim_hwnd = scrim_hwnd;
        let scrim_moved =
            scrim_created || self.customize_toolbar_scrim_last_rect != Some(scrim_geom);
        if scrim_moved {
            self.customize_toolbar_scrim_last_rect = Some(scrim_geom);
            present_dimming_scrim_hwnd(scrim_hwnd, scrim_geom, CUSTOMIZE_SCRIM_ALPHA, bg_test);
        }

        let local_x = ((vp_w - bar_width) * 0.5).max(8.0);
        let avail_h = (vp_h - chrome_bottom).max(bar_height);
        let local_y = (chrome_bottom + (avail_h - bar_height) * 0.5).max(chrome_bottom + 8.0);
        let (target_x_px, target_y_px) =
            client_point_to_screen_px(parent_hwnd_raw, local_x, local_y, parent_scale)
                .unwrap_or_else(|| {
                    (
                        (f32::from(parent_bounds.origin.x + px(local_x)) * parent_scale).round()
                            as i32,
                        (f32::from(parent_bounds.origin.y + px(local_y)) * parent_scale).round()
                            as i32,
                    )
                });
        let anchor = (
            target_x_px,
            target_y_px,
            bar_width.round() as i32,
            bar_height.round() as i32,
            parent_scale,
        );

        if let Some(existing) = self.customize_toolbar_bar_window {
            if scrim_moved || self.customize_toolbar_bar_last_anchor != Some(anchor) {
                self.customize_toolbar_bar_last_anchor = Some(anchor);
                let handle = existing;
                cx.spawn(async move |_this, cx| {
                    let (popup_hwnd, sf) = handle
                        .update(cx, |_, win, _| {
                            (raw_window_hwnd_usize(win), win.scale_factor())
                        })
                        .unwrap_or((0, parent_scale));
                    configure_owned_floating_panel_hwnd(
                        popup_hwnd,
                        parent_hwnd_raw,
                        target_x_px,
                        target_y_px,
                        bar_width,
                        bar_height,
                        sf,
                        bg_test,
                    );
                })
                .detach();
            }
            return;
        }

        if self.customize_toolbar_bar_opening {
            return;
        }
        self.focus_handle.focus(window, cx);
        self.customize_toolbar_bar_opening = true;
        self.customize_toolbar_bar_last_anchor = Some(anchor);

        let popup_x = parent_bounds.origin.x + px(local_x);
        let popup_y = parent_bounds.origin.y + px(local_y);
        let popup_bounds = bounds(point(popup_x, popup_y), size(px(bar_width), px(bar_height)));
        let palette = UiPalette::from_stylesheet(&self.stylesheet);
        let language = self.settings.language;
        let is_default_order = is_toolbar_layout_default(&self.settings);

        let weak_drag = cx.entity().downgrade();
        let on_start_drag = Rc::new(move |item: ToolbarItem, app: &mut App| {
            let weak = weak_drag.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.begin_palette_item_drag(item, cx);
                });
            })
            .detach();
        });
        let weak_reset = cx.entity().downgrade();
        let on_reset = Rc::new(move |app: &mut App| {
            let weak = weak_reset.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.reset_toolbar_items(cx);
                });
            })
            .detach();
        });
        let weak_done = cx.entity().downgrade();
        let on_done = Rc::new(move |app: &mut App| {
            let weak = weak_done.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.customize_toolbar_bar_opening = false;
                    this.customize_toolbar_bar_window = None;
                    this.customize_toolbar_bar_hwnd = 0;
                    this.customize_toolbar_bar_last_anchor = None;
                    this.set_customize_toolbar_active(false, cx);
                });
            })
            .detach();
        });

        let weak_this = cx.entity().downgrade();
        let open_task_cx = cx.to_async();
        cx.spawn(async move |_, _| {
            let opened = open_task_cx.update(|app| {
                app.open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(popup_bounds)),
                        titlebar: None,
                        focus: false,
                        show: false,
                        kind: WindowKind::PopUp,
                        is_resizable: false,
                        is_minimizable: false,
                        window_background: WindowBackgroundAppearance::Transparent,
                        app_id: Some("vetra-customize-toolbar-bar".to_string()),
                        ..Default::default()
                    },
                    move |win, cx| {
                        cx.new(|cx| {
                            CustomizeToolbarBarView::new(
                                palette,
                                language,
                                is_default_order,
                                available_items,
                                on_start_drag,
                                on_reset,
                                on_done,
                                win,
                                cx,
                            )
                        })
                    },
                )
            });
            match opened.await {
                Ok(handle) => {
                    let (popup_hwnd, sf) = open_task_cx.update(|app| {
                        handle
                            .update(app, |_, win, _| {
                                (raw_window_hwnd_usize(win), win.scale_factor())
                            })
                            .unwrap_or((0, parent_scale))
                    });
                    configure_owned_floating_panel_hwnd(
                        popup_hwnd,
                        parent_hwnd_raw,
                        target_x_px,
                        target_y_px,
                        bar_width,
                        bar_height,
                        sf,
                        bg_test,
                    );
                    let _ = weak_this.update(&mut open_task_cx.clone(), |view, cx| {
                        view.customize_toolbar_bar_opening = false;
                        if view.customize_toolbar_active {
                            view.customize_toolbar_bar_hwnd = popup_hwnd;
                            view.customize_toolbar_bar_window = Some(handle);
                            let _ = handle.update(cx, |_, win, cx| {
                                win.refresh();
                                cx.notify();
                            });
                        } else {
                            let _ = handle.update(cx, |_, win, _| win.remove_window());
                        }
                    });
                }
                Err(err) => {
                    let _ = weak_this.update(&mut open_task_cx.clone(), |view, _| {
                        view.customize_toolbar_bar_opening = false;
                        view.customize_toolbar_bar_hwnd = 0;
                        view.customize_toolbar_bar_last_anchor = None;
                    });
                    warn!(%err, "Failed to open customize toolbar palette");
                }
            }
        })
        .detach();
    }

    fn reset_toolbar_items(&mut self, cx: &mut Context<Self>) {
        self.settings.tab_bar_items = ToolbarItem::default_tab_bar_order();
        self.settings.url_bar_items = ToolbarItem::default_order();
        self.settings.tab_bar_above_url_bar = true;
        self.settings.window_controls_side = WindowControlsSide::Right;
        self.toolbar_slide_offsets.clear();
        self.toolbar_slide_last_step = None;
        if let Err(err) = self.settings.save_to_file(&self.config.settings_path) {
            warn!(%err, path = %self.config.settings_path.display(), "Failed to save settings");
        }
        self.sync_customize_palette_state(cx);
        cx.notify();
    }

    fn open_toolbar_context_menu(
        &mut self,
        cursor_local: Point<Pixels>,
        target_item: Option<(ChromePanel, usize)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_all_popup_menus(cx);

        let customizing = self.customize_toolbar_active;
        let remove_target = if customizing { target_item } else { None };
        let hide_when_empty_dir = remove_target.and_then(|(panel, index)| {
            let item = self.panel_items(panel).get(index).copied()?;
            match item {
                ToolbarItem::Back => Some((
                    NavHistoryDirection::Back,
                    self.settings.hide_back_when_empty,
                )),
                ToolbarItem::Forward => Some((
                    NavHistoryDirection::Forward,
                    self.settings.hide_forward_when_empty,
                )),
                _ => None,
            }
        });
        let parent_bounds = window.bounds();
        let area_bounds = window
            .display(cx)
            .map(|d| d.bounds())
            .unwrap_or(parent_bounds);
        let parent_hwnd_raw = raw_window_hwnd_usize(window);
        let parent_scale = window.scale_factor();
        let popup_w = TOOLBAR_CONTEXT_MENU_WIDTH;
        let popup_h =
            toolbar_context_menu_height(remove_target.is_some(), hide_when_empty_dir.is_some());
        let (local_x, local_y) = clamp_context_menu_origin(
            f32::from(cursor_local.x),
            f32::from(cursor_local.y),
            popup_w,
            popup_h,
            0.0,
            0.0,
            f32::from(parent_bounds.size.width),
            f32::from(parent_bounds.size.height),
        );
        let popup_x = parent_bounds.origin.x + px(local_x);
        let popup_y = parent_bounds.origin.y + px(local_y);
        let popup_bounds = bounds(point(popup_x, popup_y), size(px(popup_w), px(popup_h)));
        let anchor_screen_px =
            client_point_to_screen_px(parent_hwnd_raw, local_x, local_y, parent_scale);
        let area_left_px = (f32::from(area_bounds.origin.x) * parent_scale).round() as i32;
        let area_top_px = (f32::from(area_bounds.origin.y) * parent_scale).round() as i32;
        let area_right_px = (f32::from(area_bounds.origin.x + area_bounds.size.width)
            * parent_scale)
            .round() as i32;
        let area_bottom_px = (f32::from(area_bounds.origin.y + area_bounds.size.height)
            * parent_scale)
            .round() as i32;

        let weak_toggle = cx.entity().downgrade();
        let on_toggle = Rc::new(move |app: &mut App| {
            let weak = weak_toggle.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.popup_dismiss_watcher_gen = this.popup_dismiss_watcher_gen.wrapping_add(1);
                    this.toolbar_context_menu_window = None;
                    this.set_customize_toolbar_active(!this.customize_toolbar_active, cx);
                });
            })
            .detach();
        });

        let on_remove_item = remove_target.map(|(panel, index)| {
            let weak_remove = cx.entity().downgrade();
            Rc::new(move |app: &mut App| {
                let weak = weak_remove.clone();
                app.spawn(async move |cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.popup_dismiss_watcher_gen =
                            this.popup_dismiss_watcher_gen.wrapping_add(1);
                        this.toolbar_context_menu_window = None;
                        this.remove_toolbar_item_at(panel, index, cx);
                    });
                })
                .detach();
            }) as Rc<dyn Fn(&mut App)>
        });

        let hide_when_empty = hide_when_empty_dir.map(|(dir, checked)| {
            let weak_hide = cx.entity().downgrade();
            let cb = Rc::new(move |app: &mut App| {
                let weak = weak_hide.clone();
                app.spawn(async move |cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.popup_dismiss_watcher_gen =
                            this.popup_dismiss_watcher_gen.wrapping_add(1);
                        this.toolbar_context_menu_window = None;
                        this.toggle_hide_nav_when_empty(dir, cx);
                    });
                })
                .detach();
            }) as Rc<dyn Fn(&mut App)>;
            (checked, cb)
        });

        self.toolbar_context_menu_opening = true;
        cx.notify();
        let palette = UiPalette::from_stylesheet(&self.stylesheet);
        let language = self.settings.language;
        let bg_test = is_background_test_mode();

        let open_task = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(popup_bounds)),
                titlebar: None,
                focus: false,
                show: false,
                kind: WindowKind::PopUp,
                is_resizable: false,
                is_minimizable: false,
                window_background: WindowBackgroundAppearance::Transparent,
                app_id: Some("vetra-toolbar-menu".to_string()),
                ..Default::default()
            },
            move |win, cx| {
                cx.new(|cx| {
                    ToolbarContextMenuView::new(
                        palette,
                        language,
                        customizing,
                        on_toggle,
                        on_remove_item,
                        hide_when_empty,
                        win,
                        cx,
                    )
                })
            },
        );

        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, parent_scale));
                let w_px = (popup_w * sf).round().max(1.0) as i32;
                let h_px = (popup_h * sf).round().max(1.0) as i32;
                let (target_x_px, target_y_px) = if let Some((ax_px, ay_px)) = anchor_screen_px {
                    align_popup_hwnd_origin_for_anchor(
                        ax_px,
                        ay_px,
                        w_px,
                        h_px,
                        area_left_px,
                        area_top_px,
                        area_right_px,
                        area_bottom_px,
                    )
                } else {
                    (
                        (f32::from(popup_x) * sf).round() as i32,
                        (f32::from(popup_y) * sf).round() as i32,
                    )
                };
                configure_frameless_popup_menu_hwnd(
                    popup_hwnd,
                    target_x_px,
                    target_y_px,
                    popup_w,
                    popup_h,
                    sf,
                    bg_test,
                );
                let _ = handle.update(cx, |_, win, cx| {
                    win.refresh();
                    cx.notify();
                });
                let _ = this.update(cx, |view, cx| {
                    view.toolbar_context_menu_opening = false;
                    view.toolbar_context_menu_window = Some(handle);
                    if !bg_test {
                        view.spawn_popup_dismiss_watcher(popup_hwnd, cx);
                    }
                });
            }
            Err(err) => {
                let _ = this.update(cx, |view, cx| {
                    view.toolbar_context_menu_opening = false;
                    cx.notify();
                });
                warn!(%err, "Failed to open toolbar context menu");
            }
        })
        .detach();
    }

    fn sync_dialog_palettes(&self, cx: &mut Context<Self>) {
        let palette = UiPalette::from_stylesheet(&self.stylesheet);
        if let Some(menu) = self.menu_window {
            let _ = menu.update(cx, |view, _win, cx| view.set_palette(palette, cx));
        }
        if let Some(tab_menu) = self.tab_context_menu_window {
            let _ = tab_menu.update(cx, |view, _win, cx| view.set_palette(palette, cx));
        }
        if let Some(nav_menu) = self.nav_history_menu_window {
            let _ = nav_menu.update(cx, |view, _win, cx| view.set_palette(palette, cx));
        }
        if let Some(tb_menu) = self.toolbar_context_menu_window {
            let _ = tb_menu.update(cx, |view, _win, cx| view.set_palette(palette, cx));
        }
        if let Some(bar) = self.customize_toolbar_bar_window {
            let _ = bar.update(cx, |view, _win, cx| view.set_palette(palette, cx));
        }
        if let Some(toast) = self.fullscreen_toast_window {
            let _ = toast.update(cx, |view, _win, cx| view.set_palette(palette, cx));
        }
    }

    fn sync_dialog_shortcut_hints(&mut self, cx: &mut Context<Self>) {
        let new_window_hint = self
            .settings
            .shortcuts
            .primary_display(ShortcutAction::NewWindow)
            .map(SharedString::from);
        let history_hint = self
            .settings
            .shortcuts
            .primary_display(ShortcutAction::OpenHistory)
            .map(SharedString::from);
        let settings_hint = self
            .settings
            .shortcuts
            .primary_display(ShortcutAction::OpenSettings)
            .map(SharedString::from);
        let exit_hint = self
            .settings
            .shortcuts
            .primary_display(ShortcutAction::ExitApp)
            .map(SharedString::from);
        if let Some(menu) = self.menu_window {
            let _ = menu.update(cx, |view, _win, cx| {
                view.set_new_window_hint(new_window_hint, cx);
                view.set_history_hint(history_hint, cx);
                view.set_settings_hint(settings_hint, cx);
                view.set_exit_hint(exit_hint, cx);
            });
        }
        let tab_hints = resolve_tab_context_menu_hints(&self.settings.shortcuts);
        if let Some(tab_menu) = self.tab_context_menu_window {
            let _ = tab_menu.update(cx, |view, _win, cx| view.set_hints(tab_hints, cx));
        }
        if let Some(toast) = self.fullscreen_toast_window {
            let fs_shortcuts = self
                .settings
                .shortcuts
                .shortcuts_for(ShortcutAction::ToggleFullscreen)
                .to_vec();
            let fs_display = self
                .settings
                .shortcuts
                .primary_display(ShortcutAction::ToggleFullscreen);
            let mut new_w = None;
            let _ = toast.update(cx, |view, win, cx| {
                new_w = Some(view.set_fullscreen_shortcuts(fs_shortcuts, fs_display, win, cx));
            });
            if let Some(w) = new_w {
                self.fullscreen_toast_width_px = w;
            }
        }
    }

    fn persist_and_sync_shortcuts(&mut self, cx: &mut Context<Self>) {
        if let Err(err) = self.settings.save_to_file(&self.config.settings_path) {
            warn!(%err, path = %self.config.settings_path.display(), "Failed to save settings");
        }
        self.sync_intercepted_shortcuts();
        self.sync_dialog_shortcut_hints(cx);
        cx.notify();
    }

    fn close_fullscreen_toast(&mut self, cx: &mut Context<Self>) {
        self.fullscreen_toast_opening = false;
        self.fullscreen_toast_dismissed_in_trigger = false;
        if let Some(existing) = self.fullscreen_toast_window.take() {
            let _ = existing.update(cx, |_, win, _| {
                win.remove_window();
            });
        }
    }

    fn exit_all_fullscreen(&mut self, cx: &mut Context<Self>) {
        self.close_fullscreen_toast(cx);
        let active_web = self.active_web_tab_id();
        self.fullscreen.browser_fullscreen = false;
        if let Some(tab_id) = active_web
            && self.fullscreen.is_tab_content_fullscreen(Some(tab_id))
        {
            let (exit_tab, will_resize) = self.fullscreen.request_exit_content_fullscreen(
                tab_id,
                Some(tab_id),
                Instant::now(),
            );
            let _ = self.engine.exit_fullscreen(exit_tab, will_resize);
        }
        cx.notify();
    }

    fn open_fullscreen_toast(
        &mut self,
        is_content_fullscreen: bool,
        opened_by_cursor: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_fullscreen_toast(cx);

        let language = self.settings.language;
        let fullscreen_shortcuts = self
            .settings
            .shortcuts
            .shortcuts_for(ShortcutAction::ToggleFullscreen)
            .to_vec();
        let fullscreen_key_display = self
            .settings
            .shortcuts
            .primary_display(ShortcutAction::ToggleFullscreen);
        let copy = fullscreen_toast_copy(
            language,
            is_content_fullscreen,
            fullscreen_key_display.as_deref(),
        );
        let toast_width = measure_fullscreen_toast_width(&copy, window);
        self.fullscreen_toast_width_px = toast_width;

        let parent_scale_factor = window.scale_factor();
        let display = window.display(cx);
        let display_id = display.as_ref().map(|d| d.id());
        let monitor_bounds = display
            .map(|d| d.bounds())
            .unwrap_or_else(|| window.bounds());
        let popup_x = monitor_bounds.origin.x
            + ((monitor_bounds.size.width - px(toast_width)) * 0.5).max(px(0.0));
        let popup_y = monitor_bounds.origin.y + px(FULLSCREEN_TOAST_TOP_OFFSET_PX);
        let popup_bounds = bounds(
            point(popup_x, popup_y),
            size(px(toast_width), px(FULLSCREEN_TOAST_HEIGHT)),
        );

        let parent_hwnd_raw = {
            let cached = self.window_hwnd.load(Ordering::Relaxed);
            if cached != 0 {
                cached
            } else {
                raw_window_hwnd_usize(window)
            }
        };

        let weak_exit = cx.entity().downgrade();
        let on_exit = Rc::new(move |app: &mut App| {
            let weak = weak_exit.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.fullscreen_toast_opening = false;
                    this.fullscreen_toast_window = None;
                    this.exit_all_fullscreen(cx);
                });
            })
            .detach();
        });
        let weak_dismiss = cx.entity().downgrade();
        let on_dismiss = Rc::new(move |app: &mut App| {
            let weak = weak_dismiss.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, _| {
                    this.fullscreen_toast_dismissed_in_trigger = true;
                });
            })
            .detach();
        });

        self.fullscreen_toast_opening = true;
        let palette = UiPalette::from_stylesheet(&self.stylesheet);
        let open_task = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(popup_bounds)),
                titlebar: None,
                focus: false,
                show: false,
                kind: WindowKind::PopUp,
                is_resizable: false,
                is_minimizable: false,
                display_id,
                window_background: WindowBackgroundAppearance::Transparent,
                app_id: Some("vetra-fs-toast".to_string()),
                ..Default::default()
            },
            move |win, cx| {
                cx.new(|cx| {
                    FullscreenToastView::new(
                        palette,
                        language,
                        is_content_fullscreen,
                        fullscreen_shortcuts,
                        fullscreen_key_display,
                        opened_by_cursor,
                        toast_width,
                        parent_scale_factor,
                        parent_hwnd_raw,
                        on_exit,
                        on_dismiss,
                        win,
                        cx,
                    )
                })
            },
        );

        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let _ = this.update(cx, |view, cx| {
                    view.fullscreen_toast_opening = false;
                    if view.applied_window_fullscreen {
                        view.fullscreen_toast_window = Some(handle);
                        let _ = handle.update(cx, |_, win, cx| {
                            win.refresh();
                            cx.notify();
                        });
                    } else {
                        let _ = handle.update(cx, |_, win, _| win.remove_window());
                    }
                });
            }
            Err(err) => {
                let _ = this.update(cx, |view, _| {
                    view.fullscreen_toast_opening = false;
                });
                warn!(%err, "Failed to open fullscreen toast popup");
            }
        })
        .detach();
    }

    fn apply_script_commands(&mut self, commands: Vec<BrowserCommand>) {
        for cmd in commands {
            match cmd {
                BrowserCommand::SetPanelVisible { panel, visible } => {
                    self.state.set_panel_visible(&panel, visible);
                }
                BrowserCommand::UnloadInactiveTabs => {
                    let unloaded = self.state.unload_all_inactive();
                    for id in &unloaded {
                        let _ = self.engine.unload_tab(*id);
                    }
                }
                BrowserCommand::OpenTab { url } => {
                    self.select_state.dismiss();
                    let id = self.state.open_tab(normalize_url(&url), false);
                    if self.settings.animations {
                        self.opening_tabs.insert(id, None);
                    }
                    let unloaded = self.state.activate_tab(id);
                    debug!(tab_id = ?id, "Activated tab");
                    self.pending_reveal_tab.set(self.state.active_tab);
                    for dead_id in unloaded {
                        let _ = self.engine.unload_tab(dead_id);
                    }
                    if let Some(tab) = self.state.active_tab() {
                        self.address_input.set_text(address_bar_text_for_tab(tab));
                    }
                    self.sync_active_tab_with_engine();
                }
                BrowserCommand::CloseActiveTab => {
                    if let Some(active) = self.state.active_tab {
                        self.select_state.dismiss();
                        if self.state.tabs.len() <= 1 {
                            let _ = self.engine.unload_tab(active);
                            self.pending_close_window = true;
                            continue;
                        }
                        self.record_closing_tab(active);
                        self.tab_favicons.remove(&active);
                        self.tab_favicon_opacity.borrow_mut().remove(&active);
                        self.fullscreen.forget_tab(active);
                        let _ = self.engine.unload_tab(active);
                        if let Some(next_id) = self
                            .state
                            .close_tab_with_policy(active, self.settings.auto_load_unloaded_tabs)
                        {
                            let unloaded = self.state.activate_tab_with_policy(
                                next_id,
                                self.settings.auto_load_unloaded_tabs,
                            );
                            for dead_id in unloaded {
                                let _ = self.engine.unload_tab(dead_id);
                            }
                            debug!(tab_id = ?next_id, "Activated tab");
                        }
                        self.pending_reveal_tab.set(self.state.active_tab);
                        if let Some(tab) = self.state.active_tab() {
                            self.address_input.set_text(address_bar_text_for_tab(tab));
                        }
                        self.sync_active_tab_with_engine();
                    }
                }
                BrowserCommand::Navigate { url } => {
                    let normalized = normalize_url(&url);
                    if let Some(active_id) = self.state.active_tab {
                        self.navigate_tab_normalized(active_id, normalized, None);
                    }
                    if let Some(tab) = self.state.active_tab() {
                        self.address_input.set_text(address_bar_text_for_tab(tab));
                    }
                }
                BrowserCommand::ActivateTab { index } => {
                    if let Some(target_id) = self.state.tabs.get(index).map(|t| t.id)
                        && !is_tab_already_active(&self.state, target_id)
                    {
                        self.select_state.dismiss();
                        let unloaded = self.state.activate_tab_with_policy(
                            target_id,
                            self.settings.auto_load_unloaded_tabs,
                        );
                        debug!(tab_id = ?target_id, "Activated tab");
                        self.pending_reveal_tab.set(self.state.active_tab);
                        for dead_id in unloaded {
                            let _ = self.engine.unload_tab(dead_id);
                        }
                        if let Some(tab) = self.state.active_tab() {
                            self.address_input.set_text(address_bar_text_for_tab(tab));
                            self.address_focused = false;
                            self.address_dragging = false;
                        }
                        self.sync_active_tab_with_engine();
                    }
                }
                BrowserCommand::Log { level, message } => {
                    emit_script_log(level, &message);
                }
            }
        }
        self.reconcile_content_fullscreen_with_active_tab();
        self.sync_session_persistence(Instant::now(), false);
    }

    fn sync_intercepted_shortcuts(&self) {
        let shortcuts =
            collect_intercepted_shortcuts(&self.settings.shortcuts, self.script_engine.as_ref());
        let _ = self.engine.set_intercepted_shortcuts(&shortcuts);
    }

    fn focus_address_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_fullscreen() {
            for (tab_id, will_resize) in self.fullscreen.exit_all_for_ui_reveal() {
                let _ = self.engine.exit_fullscreen(tab_id, will_resize);
            }
            self.sync_window_fullscreen(window, cx);
        }
        self.shortcut_edit = ShortcutEditState::Idle;
        self.select_state.dismiss();
        self.address_focused = true;
        self.address_dragging = false;
        self.address_caret_active_at = Instant::now();
        self.address_input.select_all();
        self.focus_handle.focus(window, cx);
        let _ = self.engine.focus_host();
    }

    fn dispatch_shortcut(&mut self, shortcut: &str) -> bool {
        if let Some(ref mut se) = self.script_engine
            && let Ok((true, cmds)) = se.trigger_hotkey(shortcut)
        {
            self.apply_script_commands(cmds);
            return true;
        }
        false
    }

    fn execute_shortcut_action(
        &mut self,
        action: ShortcutAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            ShortcutAction::NewTab => {
                self.open_new_tab(InternalPage::NewTab.url().to_string(), cx);
                self.focus_address_bar(window, cx);
            }
            ShortcutAction::CloseTab => {
                if let Some(active) = self.state.active_tab {
                    self.close_tab(active, cx);
                }
            }
            ShortcutAction::NextTab => {
                if let Some(next_id) = self.state.adjacent_tab_id(1) {
                    self.activate_tab(next_id, cx);
                }
            }
            ShortcutAction::PreviousTab => {
                if let Some(prev_id) = self.state.adjacent_tab_id(-1) {
                    self.activate_tab(prev_id, cx);
                }
            }
            ShortcutAction::ReloadTab => {
                if let Some(active) = self.state.active_tab {
                    self.reload_or_load_tab(active, cx);
                }
            }
            ShortcutAction::GoBack => {
                if let Some(active_id) = self.state.active_tab {
                    self.step_tab_history(active_id, -1, cx);
                }
            }
            ShortcutAction::GoForward => {
                if let Some(active_id) = self.state.active_tab {
                    self.step_tab_history(active_id, 1, cx);
                }
            }
            ShortcutAction::FocusAddressBar => {
                self.focus_address_bar(window, cx);
            }
            ShortcutAction::ToggleFullscreen => {
                let active_web = self.active_web_tab_id();
                for (tab_id, will_resize) in self.fullscreen.toggle_f11(active_web, Instant::now())
                {
                    let _ = self.engine.exit_fullscreen(tab_id, will_resize);
                }
            }
            ShortcutAction::OpenHistory => {
                self.open_internal_tab(InternalPage::History, cx);
            }
            ShortcutAction::OpenSettings => {
                self.open_internal_tab(InternalPage::Settings, cx);
            }
            ShortcutAction::NewWindow => {
                self.open_new_window(window, cx);
            }
            ShortcutAction::ExitApp => {
                self.exit_app(window, cx);
            }
            ShortcutAction::DuplicateTab => {
                if let Some(active) = self.state.active_tab {
                    self.duplicate_tab_ui(active, cx);
                }
            }
            ShortcutAction::UnloadTab => {
                if let Some(active) = self.state.active_tab {
                    self.unload_single_tab(active, cx);
                }
            }
            ShortcutAction::UnloadOtherTabs => {
                if let Some(active) = self.state.active_tab {
                    self.unload_other_tabs_ui(active, cx);
                }
            }
            ShortcutAction::CloseOtherTabs => {
                if let Some(active) = self.state.active_tab {
                    self.close_other_tabs_ui(active, cx);
                }
            }
            ShortcutAction::CloseTabsToRight => {
                if let Some(active) = self.state.active_tab {
                    self.close_tabs_to_right_ui(active, cx);
                }
            }
            ShortcutAction::SelectTab1 => {
                if let Some(id) = self.state.tab_id_for_position(Some(0)) {
                    self.activate_tab(id, cx);
                }
            }
            ShortcutAction::SelectTab2 => {
                if let Some(id) = self.state.tab_id_for_position(Some(1)) {
                    self.activate_tab(id, cx);
                }
            }
            ShortcutAction::SelectTab3 => {
                if let Some(id) = self.state.tab_id_for_position(Some(2)) {
                    self.activate_tab(id, cx);
                }
            }
            ShortcutAction::SelectTab4 => {
                if let Some(id) = self.state.tab_id_for_position(Some(3)) {
                    self.activate_tab(id, cx);
                }
            }
            ShortcutAction::SelectTab5 => {
                if let Some(id) = self.state.tab_id_for_position(Some(4)) {
                    self.activate_tab(id, cx);
                }
            }
            ShortcutAction::SelectTab6 => {
                if let Some(id) = self.state.tab_id_for_position(Some(5)) {
                    self.activate_tab(id, cx);
                }
            }
            ShortcutAction::SelectTab7 => {
                if let Some(id) = self.state.tab_id_for_position(Some(6)) {
                    self.activate_tab(id, cx);
                }
            }
            ShortcutAction::SelectTab8 => {
                if let Some(id) = self.state.tab_id_for_position(Some(7)) {
                    self.activate_tab(id, cx);
                }
            }
            ShortcutAction::SelectLastTab => {
                if let Some(id) = self.state.tab_id_for_position(None) {
                    self.activate_tab(id, cx);
                }
            }
        }
    }

    fn handle_browser_shortcut(
        &mut self,
        shortcut: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.dispatch_shortcut(shortcut) {
            self.sync_window_fullscreen(window, cx);
            return true;
        }
        let Some(action) = self.settings.shortcuts.action_for_shortcut(shortcut) else {
            return false;
        };
        self.execute_shortcut_action(action, window, cx);
        self.reconcile_content_fullscreen_with_active_tab();
        self.sync_window_fullscreen(window, cx);
        true
    }

    fn address_index_for_x(&self, window_x: f32) -> usize {
        let origin_x = *self.address_text_origin_x.borrow();
        let rel_x = (window_x - origin_x).max(0.0);
        if let Some(ref line) = *self.address_line.borrow() {
            line.closest_index_for_x(px(rel_x))
        } else {
            self.address_input.text().len()
        }
    }

    fn settings_search_index_for_x(&self, window_x: f32) -> usize {
        let origin_x = *self.settings_search_text_origin_x.borrow();
        let rel_x = (window_x - origin_x).max(0.0);
        if let Some(ref line) = *self.settings_search_line.borrow() {
            line.closest_index_for_x(px(rel_x))
        } else {
            self.settings_search_input.text().len()
        }
    }

    fn history_search_index_for_x(&self, window_x: f32) -> usize {
        let origin_x = *self.history_search_text_origin_x.borrow();
        let rel_x = (window_x - origin_x).max(0.0);
        if let Some(ref line) = *self.history_search_line.borrow() {
            line.closest_index_for_x(px(rel_x))
        } else {
            self.history_search_input.text().len()
        }
    }

    fn reset_settings_scroll(&self) {
        self.settings_smooth_scroll.borrow_mut().sync_direct(0.0);
        self.settings_scroll.set_offset(point(px(0.0), px(0.0)));
    }

    fn reset_history_scroll(&self) {
        self.history_smooth_scroll.borrow_mut().sync_direct(0.0);
        self.history_scroll.set_offset(point(px(0.0), px(0.0)));
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ks = &event.keystroke;
        let ctrl = ks.modifiers.control || ks.modifiers.platform;
        let shift = ks.modifiers.shift;
        let alt = ks.modifiers.alt;

        if self.shortcut_edit != ShortcutEditState::Idle {
            if event.is_held {
                return;
            }
            match record_key_during_capture(
                &mut self.shortcut_edit,
                &mut self.settings.shortcuts,
                ctrl,
                shift,
                alt,
                &ks.key,
            ) {
                CaptureKeyOutcome::SavedAndChanged => {
                    self.persist_and_sync_shortcuts(cx);
                    return;
                }
                CaptureKeyOutcome::ConsumedNoSave => {
                    cx.notify();
                    return;
                }
                CaptureKeyOutcome::NotCapturing => {}
            }
        }

        let key_canonical = map_key_to_us_qwerty(&ks.key).unwrap_or_else(|| ks.key.to_lowercase());

        if key_canonical == "escape" && self.is_any_popup_menu_open(cx) {
            self.close_all_popup_menus(cx);
            cx.notify();
            return;
        }
        if key_canonical == "escape" && self.customize_toolbar_active {
            self.set_customize_toolbar_active(false, cx);
            return;
        }
        if key_canonical == "escape" && self.tab_drag.is_some() {
            self.finish_tab_drag(cx);
            return;
        }

        // Address bar editing takes priority for text/selection/clipboard shortcuts.
        if self.address_focused {
            self.address_caret_active_at = Instant::now();
            if ctrl && !alt {
                match key_canonical.as_str() {
                    "a" => {
                        self.address_input.select_all();
                        cx.notify();
                        return;
                    }
                    "c" => {
                        if self.address_input.has_selection() {
                            cx.write_to_clipboard(ClipboardItem::new_string(
                                self.address_input.selected_text().to_string(),
                            ));
                        }
                        return;
                    }
                    "x" => {
                        if let Some(cut) = self.address_input.cut_selected() {
                            cx.write_to_clipboard(ClipboardItem::new_string(cut));
                            cx.notify();
                        }
                        return;
                    }
                    "v" => {
                        if let Some(item) = cx.read_from_clipboard()
                            && let Some(text) = item.text()
                        {
                            self.address_input.insert_str(&text);
                            cx.notify();
                        }
                        return;
                    }
                    "left" => {
                        self.address_input.move_left(shift, true);
                        cx.notify();
                        return;
                    }
                    "right" => {
                        self.address_input.move_right(shift, true);
                        cx.notify();
                        return;
                    }
                    "backspace" => {
                        self.address_input.backspace(true);
                        cx.notify();
                        return;
                    }
                    "delete" => {
                        self.address_input.delete(true);
                        cx.notify();
                        return;
                    }
                    _ => {}
                }
            } else if !ctrl && !alt {
                match key_canonical.as_str() {
                    "enter" => {
                        let target = self.address_input.text().to_string();
                        self.navigate_active(&target, cx);
                        return;
                    }
                    "escape" => {
                        self.address_focused = false;
                        self.address_dragging = false;
                        if let Some(tab) = self.state.active_tab() {
                            self.address_input.set_text(address_bar_text_for_tab(tab));
                        }
                        cx.notify();
                        return;
                    }
                    "left" => {
                        self.address_input.move_left(shift, false);
                        cx.notify();
                        return;
                    }
                    "right" => {
                        self.address_input.move_right(shift, false);
                        cx.notify();
                        return;
                    }
                    "home" => {
                        self.address_input.move_home(shift);
                        cx.notify();
                        return;
                    }
                    "end" => {
                        self.address_input.move_end(shift);
                        cx.notify();
                        return;
                    }
                    "backspace" => {
                        self.address_input.backspace(false);
                        cx.notify();
                        return;
                    }
                    "delete" => {
                        self.address_input.delete(false);
                        cx.notify();
                        return;
                    }
                    _ => {
                        if let Some(ref ch) = ks.key_char
                            && !ch.chars().any(char::is_control)
                        {
                            self.address_input.insert_str(ch);
                            cx.notify();
                            return;
                        }
                    }
                }
            }
        }

        if self.settings_search_focused {
            self.settings_search_caret_active_at = Instant::now();
            if ctrl && !alt {
                match key_canonical.as_str() {
                    "a" => {
                        self.settings_search_input.select_all();
                        cx.notify();
                        return;
                    }
                    "c" => {
                        if self.settings_search_input.has_selection() {
                            cx.write_to_clipboard(ClipboardItem::new_string(
                                self.settings_search_input.selected_text().to_string(),
                            ));
                        }
                        return;
                    }
                    "x" => {
                        if let Some(cut) = self.settings_search_input.cut_selected() {
                            cx.write_to_clipboard(ClipboardItem::new_string(cut));
                            self.select_state.dismiss();
                            self.shortcut_edit = ShortcutEditState::Idle;
                            self.reset_settings_scroll();
                            cx.notify();
                        }
                        return;
                    }
                    "v" => {
                        if let Some(item) = cx.read_from_clipboard()
                            && let Some(text) = item.text()
                        {
                            self.settings_search_input.insert_str(&text);
                            self.select_state.dismiss();
                            self.shortcut_edit = ShortcutEditState::Idle;
                            self.reset_settings_scroll();
                            cx.notify();
                        }
                        return;
                    }
                    "left" => {
                        self.settings_search_input.move_left(shift, true);
                        cx.notify();
                        return;
                    }
                    "right" => {
                        self.settings_search_input.move_right(shift, true);
                        cx.notify();
                        return;
                    }
                    "backspace" => {
                        self.settings_search_input.backspace(true);
                        self.select_state.dismiss();
                        self.shortcut_edit = ShortcutEditState::Idle;
                        self.reset_settings_scroll();
                        cx.notify();
                        return;
                    }
                    "delete" => {
                        self.settings_search_input.delete(true);
                        self.select_state.dismiss();
                        self.shortcut_edit = ShortcutEditState::Idle;
                        self.reset_settings_scroll();
                        cx.notify();
                        return;
                    }
                    _ => {}
                }
            } else if !ctrl && !alt {
                match key_canonical.as_str() {
                    "escape" => {
                        if !self.settings_search_input.is_empty() {
                            self.settings_search_input.set_text("");
                            self.select_state.dismiss();
                            self.shortcut_edit = ShortcutEditState::Idle;
                            self.reset_settings_scroll();
                        } else {
                            self.settings_search_focused = false;
                            self.settings_search_dragging = false;
                        }
                        cx.notify();
                        return;
                    }
                    "left" => {
                        self.settings_search_input.move_left(shift, false);
                        cx.notify();
                        return;
                    }
                    "right" => {
                        self.settings_search_input.move_right(shift, false);
                        cx.notify();
                        return;
                    }
                    "home" => {
                        self.settings_search_input.move_home(shift);
                        cx.notify();
                        return;
                    }
                    "end" => {
                        self.settings_search_input.move_end(shift);
                        cx.notify();
                        return;
                    }
                    "backspace" => {
                        self.settings_search_input.backspace(false);
                        self.select_state.dismiss();
                        self.shortcut_edit = ShortcutEditState::Idle;
                        self.reset_settings_scroll();
                        cx.notify();
                        return;
                    }
                    "delete" => {
                        self.settings_search_input.delete(false);
                        self.select_state.dismiss();
                        self.shortcut_edit = ShortcutEditState::Idle;
                        self.reset_settings_scroll();
                        cx.notify();
                        return;
                    }
                    _ => {
                        if let Some(ref ch) = ks.key_char
                            && !ch.chars().any(char::is_control)
                        {
                            self.settings_search_input.insert_str(ch);
                            self.select_state.dismiss();
                            self.shortcut_edit = ShortcutEditState::Idle;
                            self.reset_settings_scroll();
                            cx.notify();
                            return;
                        }
                    }
                }
            }
        }

        if self.history_search_focused {
            self.history_search_caret_active_at = Instant::now();
            if ctrl && !alt {
                match key_canonical.as_str() {
                    "a" => {
                        self.history_search_input.select_all();
                        cx.notify();
                        return;
                    }
                    "c" => {
                        if self.history_search_input.has_selection() {
                            cx.write_to_clipboard(ClipboardItem::new_string(
                                self.history_search_input.selected_text().to_string(),
                            ));
                        }
                        return;
                    }
                    "x" => {
                        if let Some(cut) = self.history_search_input.cut_selected() {
                            cx.write_to_clipboard(ClipboardItem::new_string(cut));
                            self.select_state.dismiss();
                            self.history_visible_limit = HISTORY_PAGE_INITIAL_LIMIT;
                            self.reset_history_scroll();
                            cx.notify();
                        }
                        return;
                    }
                    "v" => {
                        if let Some(item) = cx.read_from_clipboard()
                            && let Some(text) = item.text()
                        {
                            self.history_search_input.insert_str(&text);
                            self.select_state.dismiss();
                            self.history_visible_limit = HISTORY_PAGE_INITIAL_LIMIT;
                            self.reset_history_scroll();
                            cx.notify();
                        }
                        return;
                    }
                    "left" => {
                        self.history_search_input.move_left(shift, true);
                        cx.notify();
                        return;
                    }
                    "right" => {
                        self.history_search_input.move_right(shift, true);
                        cx.notify();
                        return;
                    }
                    "backspace" => {
                        self.history_search_input.backspace(true);
                        self.select_state.dismiss();
                        self.history_visible_limit = HISTORY_PAGE_INITIAL_LIMIT;
                        self.reset_history_scroll();
                        cx.notify();
                        return;
                    }
                    "delete" => {
                        self.history_search_input.delete(true);
                        self.select_state.dismiss();
                        self.history_visible_limit = HISTORY_PAGE_INITIAL_LIMIT;
                        self.reset_history_scroll();
                        cx.notify();
                        return;
                    }
                    _ => {}
                }
            } else if !ctrl && !alt {
                match key_canonical.as_str() {
                    "escape" => {
                        if !self.history_search_input.is_empty() {
                            self.history_search_input.set_text("");
                            self.select_state.dismiss();
                            self.history_visible_limit = HISTORY_PAGE_INITIAL_LIMIT;
                            self.reset_history_scroll();
                        } else {
                            self.history_search_focused = false;
                            self.history_search_dragging = false;
                        }
                        cx.notify();
                        return;
                    }
                    "left" => {
                        self.history_search_input.move_left(shift, false);
                        cx.notify();
                        return;
                    }
                    "right" => {
                        self.history_search_input.move_right(shift, false);
                        cx.notify();
                        return;
                    }
                    "home" => {
                        self.history_search_input.move_home(shift);
                        cx.notify();
                        return;
                    }
                    "end" => {
                        self.history_search_input.move_end(shift);
                        cx.notify();
                        return;
                    }
                    "backspace" => {
                        self.history_search_input.backspace(false);
                        self.select_state.dismiss();
                        self.history_visible_limit = HISTORY_PAGE_INITIAL_LIMIT;
                        self.reset_history_scroll();
                        cx.notify();
                        return;
                    }
                    "delete" => {
                        self.history_search_input.delete(false);
                        self.select_state.dismiss();
                        self.history_visible_limit = HISTORY_PAGE_INITIAL_LIMIT;
                        self.reset_history_scroll();
                        cx.notify();
                        return;
                    }
                    _ => {
                        if let Some(ref ch) = ks.key_char
                            && !ch.chars().any(char::is_control)
                        {
                            self.history_search_input.insert_str(ch);
                            self.select_state.dismiss();
                            self.history_visible_limit = HISTORY_PAGE_INITIAL_LIMIT;
                            self.reset_history_scroll();
                            cx.notify();
                            return;
                        }
                    }
                }
            }
        }

        if ctrl
            && !alt
            && !shift
            && key_canonical == "f"
            && let Some(page) = self.state.active_tab().and_then(|t| t.internal_page())
            && matches!(page, InternalPage::Settings | InternalPage::History)
        {
            self.address_focused = false;
            self.address_dragging = false;
            self.select_state.dismiss();
            self.shortcut_edit = ShortcutEditState::Idle;
            if page == InternalPage::Settings {
                self.history_search_focused = false;
                self.history_search_dragging = false;
                self.settings_search_focused = true;
                self.settings_search_dragging = false;
                self.settings_search_caret_active_at = Instant::now();
                self.settings_search_input.select_all();
            } else {
                self.settings_search_focused = false;
                self.settings_search_dragging = false;
                self.history_search_focused = true;
                self.history_search_dragging = false;
                self.history_search_caret_active_at = Instant::now();
                self.history_search_input.select_all();
            }
            self.focus_handle.focus(window, cx);
            cx.notify();
            return;
        }

        if !ctrl && !alt && key_canonical == "escape" && self.select_state.dismiss() {
            cx.notify();
            return;
        }

        if !ctrl
            && !alt
            && !shift
            && key_canonical == "escape"
            && let Some(active_web) = self.active_web_tab_id()
            && self.fullscreen.is_tab_content_fullscreen(Some(active_web))
        {
            if !event.is_held {
                let (exit_tab, will_resize) = self.fullscreen.request_exit_content_fullscreen(
                    active_web,
                    Some(active_web),
                    Instant::now(),
                );
                let _ = self.engine.exit_fullscreen(exit_tab, will_resize);
                self.sync_window_fullscreen(window, cx);
                cx.notify();
            }
            return;
        }

        if !ctrl
            && !alt
            && !self.select_state.has_open()
            && let Some(internal_page) = self.state.active_tab().and_then(|t| t.internal_page())
        {
            let (scroll_handle, smooth_scroll) = match internal_page {
                InternalPage::NewTab => return,
                InternalPage::History => (&self.history_scroll, &self.history_smooth_scroll),
                InternalPage::Settings => (&self.settings_scroll, &self.settings_smooth_scroll),
                InternalPage::About => (&self.about_scroll, &self.about_smooth_scroll),
                InternalPage::Credits => (&self.credits_scroll, &self.credits_smooth_scroll),
            };
            let max_scroll_px = f32::from(scroll_handle.max_offset().y).max(0.0);
            let actual_top = (-f32::from(scroll_handle.offset().y)).clamp(0.0, max_scroll_px);
            let base_top = {
                let s = smooth_scroll.borrow();
                if s.active {
                    s.target_top_px
                } else {
                    actual_top
                }
            };
            let chrome_bottom = (*self.expanded_chrome_bottom_y.borrow()).max(0.0);
            let page_viewport_h =
                (f32::from(window.viewport_size().height) - chrome_bottom).max(120.0);
            if let Some(next_target) = keyboard_scroll_target_top(
                &key_canonical,
                shift,
                base_top,
                page_viewport_h,
                max_scroll_px,
            ) {
                let reduce = should_reduce_motion(&self.settings);
                let out = smooth_scroll.borrow_mut().animate_to_target(
                    next_target,
                    actual_top,
                    max_scroll_px,
                    reduce,
                );
                if reduce {
                    scroll_handle.set_offset(point(px(0.0), px(-out)));
                }
                cx.notify();
                return;
            }
        }

        if let Some(shortcut) = format_shortcut(ctrl, shift, alt, &ks.key) {
            if event.is_held {
                return;
            }
            if self.handle_browser_shortcut(&shortcut, window, cx) {
                cx.notify();
            }
        }
    }

    fn handle_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(mut drag) = self.window_controls_drag {
            let cur_x = f32::from(event.position.x);
            drag.current_x = cur_x;
            let vp_w = f32::from(window.viewport_size().width);
            let target_side = if cur_x < vp_w * 0.5 {
                WindowControlsSide::Left
            } else {
                WindowControlsSide::Right
            };
            if self.settings.window_controls_side != target_side {
                self.settings.window_controls_side = target_side;
            }
            self.window_controls_drag = Some(drag);
            cx.notify();
            return;
        }

        if let Some(mut drag) = self.chrome_bar_drag {
            let cur_y = f32::from(event.position.y);
            drag.current_y = cur_y;
            let tab_h = self.measured_tab_bar_height.get();
            let url_h = self.measured_url_bar_height.get();
            let mid_y = ((tab_h + url_h) * 0.5).max(16.0);
            let want_tab_above = if drag.bar_is_tab_bar {
                cur_y < mid_y
            } else {
                cur_y >= mid_y
            };
            if self.settings.tab_bar_above_url_bar != want_tab_above {
                self.settings.tab_bar_above_url_bar = want_tab_above;
                drag.start_y = cur_y;
                drag.dirty = true;
            }
            self.chrome_bar_drag = Some(drag);
            cx.notify();
            return;
        }

        if self.toolbar_drag.is_some() {
            if let Some((sx, sy)) = capture_cursor_screen_pos() {
                self.update_toolbar_drag_at_screen_pos(sx, sy, cx);
            }
            return;
        }

        if self.address_dragging && self.address_focused {
            let idx = self.address_index_for_x(f32::from(event.position.x));
            self.address_input.set_cursor(idx, true);
            self.address_caret_active_at = Instant::now();
            cx.notify();
        }
        if self.settings_search_dragging && self.settings_search_focused {
            let idx = self.settings_search_index_for_x(f32::from(event.position.x));
            self.settings_search_input.set_cursor(idx, true);
            self.settings_search_caret_active_at = Instant::now();
            cx.notify();
        }
        if self.history_search_dragging && self.history_search_focused {
            let idx = self.history_search_index_for_x(f32::from(event.position.x));
            self.history_search_input.set_cursor(idx, true);
            self.history_search_caret_active_at = Instant::now();
            cx.notify();
        }

        if let Some(mut press) = self.nav_press_state
            && !press.menu_opened
            && should_trigger_nav_drag_menu(
                f32::from(press.start_pos.y),
                f32::from(event.position.y),
            )
        {
            press.menu_opened = true;
            self.nav_press_state = Some(press);
            *self.nav_hold_task.borrow_mut() = None;
            self.open_nav_history_menu(press.direction, None, window, cx);
            return;
        }

        if self.is_fullscreen() {
            return;
        }

        let near_top = next_top_edge_state(
            self.pointer_near_top,
            TopEdgePointerSample::WindowMove {
                x: f32::from(event.position.x),
                y: f32::from(event.position.y),
                client_width: f32::from(window.viewport_size().width),
            },
            *self.expanded_chrome_bottom_y.borrow(),
            self.is_any_popup_menu_open(cx),
        );
        if self.update_pointer_near_top(near_top) {
            cx.notify();
        }
    }

    fn render_tab_strip_widget(
        &self,
        viewport_width_px: f32,
        scale_factor: f32,
        now: Instant,
        reduce_motion: bool,
        controls_side: Option<WindowControlsSide>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let bar_style = self.stylesheet.resolve(Some("tab-bar"), &[]);
        let chrome_style = self.stylesheet.resolve(Some("chrome"), &[]);
        let root_style = self.stylesheet.resolve(Some("root"), &[]);
        let gap_px = bar_style.gap.unwrap_or(6.0);
        let reserve_window_controls = controls_side.is_some();
        let controls_reserve_px = if reserve_window_controls {
            WINDOW_CONTROLS_TOTAL_WIDTH_PX
        } else {
            0.0
        };
        let drag_reserve_px = 0.0;
        let bar_pad_border_x = style_horizontal_pad_and_border(&bar_style) + controls_reserve_px;
        let bar_pad = bar_style.padding;

        let (sampled_vp_w, sampled_inner_w) = self.tab_bar_width_sample.get();
        let bar_inner_width_px = if sampled_vp_w > 4.0 && sampled_inner_w > 4.0 {
            (sampled_inner_w + (viewport_width_px - sampled_vp_w) - drag_reserve_px).max(0.0)
        } else {
            let outer_insets = style_horizontal_outer_insets(&root_style)
                + style_horizontal_outer_insets(&chrome_style)
                + style_horizontal_margin(&bar_style)
                + bar_pad_border_x;
            (viewport_width_px - outer_insets - drag_reserve_px).max(0.0)
        };

        let width_sample_slot = self.tab_bar_width_sample.clone();
        let strip_width_probe = canvas(
            move |bounds, window, _cx| {
                let measured_w = f32::from(bounds.size.width);
                if measured_w > 4.0 {
                    width_sample_slot.set((f32::from(window.viewport_size().width), measured_w));
                }
            },
            |_bounds, (), _window, _cx| {},
        )
        .absolute()
        .inset_0();

        let new_tab_style = resolve_new_tab_btn_style(&self.stylesheet);
        let new_tab_margin_x = new_tab_style
            .base
            .margin
            .map(|m| {
                snap_to_device_px(m.left, scale_factor) + snap_to_device_px(m.right, scale_factor)
            })
            .unwrap_or(0.0);
        let measured_nt_w = self.measured_new_tab_btn_width.get();
        let new_tab_btn_width_px = if measured_nt_w > 4.0 {
            (measured_nt_w + new_tab_margin_x).max(0.0)
        } else {
            estimate_snapped_control_outer_width(
                &new_tab_style.base,
                TAB_CONTROL_INNER_HEIGHT_PX,
                scale_factor,
            )
        };

        let live_tab_factors: Vec<f32> = self
            .state
            .tabs
            .iter()
            .map(|tab| {
                if reduce_motion {
                    1.0
                } else if let Some(&opened_at) = self.opening_tabs.get(&tab.id) {
                    let elapsed = opened_at
                        .map(|t| now.saturating_duration_since(t).as_secs_f32())
                        .unwrap_or(0.0);
                    let raw = (elapsed / TAB_OPEN_ANIM_DURATION.as_secs_f32()).clamp(0.0, 1.0);
                    if raw >= 0.999 {
                        1.0
                    } else {
                        m3_standard(raw).clamp(0.02, 1.0)
                    }
                } else {
                    1.0
                }
            })
            .collect();

        let snapped_gap_dp = gpui_round_to_device_px(gap_px.max(0.0), scale_factor).max(0.0);
        let mut active_ghosts: Vec<(&ClosingTabVisual, f32, f32, f32)> = Vec::new();
        let mut closing_ghosts_dp = 0.0_f32;
        for ghost_vis in &self.closing_tabs {
            let (raw_width_px, raw_margin_right_px, opacity) =
                ghost_vis.ghost.metrics(now, reduce_motion);
            if raw_width_px <= 0.5 && opacity <= 0.01 {
                continue;
            }
            let width_dp = gpui_round_half_toward_zero(raw_width_px.max(0.0) * scale_factor);
            let mr_dp = gpui_round_half_toward_zero(raw_margin_right_px * scale_factor)
                .clamp(-snapped_gap_dp, 0.0);
            closing_ghosts_dp += (width_dp + snapped_gap_dp + mr_dp).max(0.0);
            active_ghosts.push((
                ghost_vis,
                width_dp / scale_factor,
                mr_dp / scale_factor,
                opacity,
            ));
        }
        let closing_ghosts_width_px = closing_ghosts_dp / scale_factor;

        let theme_min_u16 = resolve_theme_min_tab_width_px(&self.stylesheet);
        let theme_min_tab_width_px = theme_min_u16 as f32;
        let base_tab_decl = self.stylesheet.resolve(None, &["tab"]);
        let explicit_css_tab_w = base_tab_decl.width.and_then(|len| match len {
            vetra_core::style::Length::Px(v) if v > 0.0 => Some(v.max(theme_min_tab_width_px)),
            _ => None,
        });
        let css_max_tab_w = base_tab_decl.max_width.and_then(|len| match len {
            vetra_core::style::Length::Px(v) if v > 0.0 => Some(v),
            _ => None,
        });
        let min_tab_width_px = explicit_css_tab_w
            .unwrap_or(self.settings.tab_min_width.resolve_px(theme_min_u16) as f32);
        let mut max_tab_width_px = explicit_css_tab_w
            .unwrap_or(self.settings.tab_max_width_px as f32)
            .max(min_tab_width_px);
        if let Some(css_max) = css_max_tab_w
            && explicit_css_tab_w.is_none()
        {
            max_tab_width_px = max_tab_width_px.min(css_max.max(min_tab_width_px));
        }

        // Probe settled overflow demand first (independent of arrow animation phase -> no feedback),
        // advance the scroll-button entrance/exit spring, then resolve exact device-pixel layout.
        let probe_layout = compute_tab_bar_layout(TabBarLayoutInput {
            bar_inner_width_px,
            scale_factor,
            live_tab_factors: &live_tab_factors,
            closing_ghosts_width_px,
            min_tab_width_px,
            max_tab_width_px,
            gap_px,
            new_tab_btn_width_px,
            scroll_btn_width_px: TAB_SCROLL_BTN_WIDTH_PX,
            arrows_phase: None,
        });
        let arrows_phase = self.tab_scroll_buttons.borrow_mut().step_reveal(
            probe_layout.wants_scroll_buttons,
            now,
            reduce_motion,
        );
        let layout = compute_tab_bar_layout(TabBarLayoutInput {
            bar_inner_width_px,
            scale_factor,
            live_tab_factors: &live_tab_factors,
            closing_ghosts_width_px,
            min_tab_width_px,
            max_tab_width_px,
            gap_px,
            new_tab_btn_width_px,
            scroll_btn_width_px: TAB_SCROLL_BTN_WIDTH_PX,
            arrows_phase: Some(arrows_phase),
        });
        let gap_px = layout.snapped_gap_px;

        if !layout.is_overflowing {
            *self.tab_scroll_hold_task.borrow_mut() = None;
            self.pending_reveal_tab.set(None);
            if !layout.is_scrollable {
                if f32::from(self.tab_bar_scroll.offset().x).abs() > 0.25
                    || self.tab_bar_smooth_scroll.borrow().active
                {
                    self.tab_bar_smooth_scroll.borrow_mut().sync_direct(0.0);
                    self.tab_bar_scroll.set_offset(point(px(0.0), px(0.0)));
                }
            } else {
                let actual_left =
                    (-f32::from(self.tab_bar_scroll.offset().x)).clamp(0.0, layout.max_scroll_px);
                if actual_left > 0.25 {
                    let out = self.tab_bar_smooth_scroll.borrow_mut().animate_to_target(
                        0.0,
                        actual_left,
                        layout.max_scroll_px,
                        reduce_motion,
                    );
                    if reduce_motion {
                        self.tab_bar_scroll.set_offset(point(px(-out), px(0.0)));
                    }
                }
            }
        } else if let Some(reveal_id) = self.pending_reveal_tab.take()
            && let Some(tab_idx) = self.state.tabs.iter().position(|t| t.id == reveal_id)
        {
            let actual_left = (-f32::from(self.tab_bar_scroll.offset().x))
                .clamp(0.0, layout.settled_max_scroll_px);
            let base_left = {
                let s = self.tab_bar_smooth_scroll.borrow();
                if s.active {
                    s.target_top_px
                } else {
                    actual_left
                }
            };
            let next_target = compute_reveal_tab_scroll_target(
                tab_idx,
                self.state.tabs.len(),
                layout.base_tab_width_px,
                gap_px,
                layout.settled_strip_viewport_width_px,
                base_left,
            );
            let out = self.tab_bar_smooth_scroll.borrow_mut().animate_to_target(
                next_target,
                actual_left,
                layout.settled_max_scroll_px,
                reduce_motion,
            );
            if reduce_motion {
                self.tab_bar_scroll
                    .set_offset(point(px(-out.min(layout.max_scroll_px)), px(0.0)));
            }
        }

        let mut bar = div()
            .id("tab-strip")
            .relative()
            .w_full()
            .flex()
            .flex_row()
            .gap(px(gap_px))
            .overflow_hidden()
            .items_center()
            .child(strip_width_probe);

        let total_tab_count = self.state.tabs.len();
        let mut tab_items: Vec<AnyElement> =
            Vec::with_capacity(total_tab_count + active_ghosts.len());

        let mut any_favicon_animating = false;
        let mut remaining_extra_dp_tabs = layout.extra_device_px_tabs;
        let active_tab_drag = self.tab_drag.filter(|d| d.dragging);
        let strip_vp_bounds = *self.tab_strip_viewport_bounds.borrow();
        let tab_bounds_snapshot = self.tab_bounds.borrow().clone();

        for (idx, tab) in self.state.tabs.iter().enumerate() {
            let is_active = self.state.active_tab == Some(tab.id);
            let is_unloaded = tab.lifecycle == TabLifecycle::Unloaded;
            let inactive_classes = tab_css_classes(tab, false);
            let active_classes = tab_css_classes(tab, true);

            let inactive_style =
                resolve_interactive_style(&self.stylesheet, None, &inactive_classes);
            let active_style = resolve_interactive_style(&self.stylesheet, None, &active_classes);
            let (hover_spring, active_spring) = resolve_css_motion_springs(&inactive_style.base);

            let tab_id = tab.id;
            let open_factor = live_tab_factors[idx];
            let target_tab_w = if open_factor >= 0.999 {
                if remaining_extra_dp_tabs > 0 {
                    remaining_extra_dp_tabs -= 1;
                    layout.tab_width_plus_one_dp()
                } else {
                    layout.base_tab_width_px
                }
            } else {
                layout.base_tab_width_px
            };
            let rendered_tab_w = if open_factor >= 0.999 {
                target_tab_w
            } else {
                snap_to_device_px((target_tab_w * open_factor).max(0.0), scale_factor)
            };
            let tab_pad_border_x = style_horizontal_pad_and_max_border(&inactive_style)
                .max(style_horizontal_pad_and_max_border(&active_style));
            let tab_gap_px = if is_active {
                active_style.base.gap.or(inactive_style.base.gap)
            } else {
                inactive_style.base.gap
            }
            .unwrap_or(DEFAULT_TAB_INNER_GAP_PX)
            .max(0.0);
            let tab_font_size_px = if is_active {
                active_style
                    .base
                    .font_size
                    .or(inactive_style.base.font_size)
            } else {
                inactive_style.base.font_size
            }
            .unwrap_or(DEFAULT_TAB_FONT_SIZE_PX);
            let compact = resolve_tab_compact_chrome(
                layout.base_tab_width_px,
                tab_pad_border_x,
                tab_gap_px,
                tab_font_size_px,
            );
            let full_title = SharedString::from(tab.title.clone());
            let (favicon_opacity, fav_animating) = if self.tab_favicons.contains_key(&tab_id) {
                let mut map = self.tab_favicon_opacity.borrow_mut();
                let entry = map
                    .entry(tab_id)
                    .or_insert_with(|| TabFaviconOpacityState::new_settled(is_unloaded, now));
                let (op, settled) = entry.step(is_unloaded, active_spring, now, reduce_motion);
                (op, !settled)
            } else {
                (1.0, false)
            };
            if fav_animating {
                any_favicon_animating = true;
            }
            let leading_el = self.render_tab_favicon(tab, favicon_opacity);
            let widths_slot = self.tab_widths.clone();
            let bounds_slot = self.tab_bounds.clone();
            let is_dragged = active_tab_drag.is_some_and(|d| d.tab_id == tab_id);
            let visual_dx = if let Some(drag) = active_tab_drag.filter(|d| d.tab_id == tab_id) {
                let slot_left = tab_bounds_snapshot
                    .get(&tab_id)
                    .map(|b| f32::from(b.origin.x))
                    .unwrap_or(drag.current_x - drag.grab_offset_x);
                let (vp_left, vp_right) = strip_vp_bounds
                    .map(|vp| {
                        let l = f32::from(vp.origin.x);
                        (l, l + f32::from(vp.size.width))
                    })
                    .unwrap_or((f32::NEG_INFINITY, f32::INFINITY));
                compute_tab_drag_visual_dx(drag, slot_left, rendered_tab_w, vp_left, vp_right)
            } else {
                self.tab_slide_offsets
                    .get(&tab_id)
                    .map(|s| s.x)
                    .unwrap_or(0.0)
            };

            let on_close = cx.listener(move |this, _, _, cx| {
                this.close_tab(tab_id, cx);
            });
            let close_btn = InteractiveMotion::new(("tab-close", tab_id.0), move |cframe| {
                let close_bg =
                    lerp_optional_hsla(None, Some(rgba(0xffffff24).into()), cframe.hover)
                        .map(|c| apply_press_tint(c, cframe.press));

                let mut btn = div()
                    .id(("tab-close", tab_id.0))
                    .w(px(TAB_CONTROL_INNER_HEIGHT_PX))
                    .h(px(TAB_CONTROL_INNER_HEIGHT_PX))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.0))
                    .on_click(on_close)
                    .child(VectorIcon::new(IconGlyph::Close).size(12.0));
                if let Some(bg_c) = close_bg {
                    btn = btn.bg(bg_c);
                }
                btn
            });
            let close_wrapper = div()
                .flex_shrink_0()
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .child(close_btn);

            let on_activate = cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                this.activate_tab(tab_id, cx);
                if !this.customize_toolbar_active {
                    this.begin_tab_drag(tab_id, f32::from(event.position.x), cx);
                }
                cx.stop_propagation();
            });
            let on_middle_down = cx.listener(move |this, _, _, _| {
                this.middle_pressed_tab = Some(tab_id);
            });
            let on_middle_up = cx.listener(move |this, _, _, cx| {
                if this.middle_pressed_tab.take() == Some(tab_id) {
                    this.close_tab(tab_id, cx);
                }
            });
            let on_right_down = cx.listener(move |this, _, _, cx| {
                this.right_pressed_tab = Some(tab_id);
                cx.stop_propagation();
            });
            let on_right_up = cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
                if this.right_pressed_tab.take() == Some(tab_id) {
                    this.open_tab_context_menu(tab_id, event.position, window, cx);
                    cx.stop_propagation();
                }
            });
            let tab_motion = configure_tab_motion(
                InteractiveMotion::new(("tab", tab_id.0), move |frame| {
                    let mut tab_el = apply_animated_interactive_style(
                        div().id(("tab", tab_id.0)).flex().flex_row(),
                        &inactive_style,
                        Some(&active_style),
                        frame,
                    )
                    .w(px(rendered_tab_w))
                    .min_w(px(0.0))
                    .max_w(px(rendered_tab_w))
                    .flex_shrink_0()
                    .overflow_hidden()
                    .items_center()
                    .gap(px(tab_gap_px))
                    .line_height(px(TAB_CONTROL_INNER_HEIGHT_PX))
                    .on_mouse_down(gpui::MouseButton::Left, on_activate)
                    .on_mouse_down(gpui::MouseButton::Middle, on_middle_down)
                    .on_mouse_up(gpui::MouseButton::Middle, on_middle_up)
                    .on_mouse_down(gpui::MouseButton::Right, on_right_down)
                    .on_mouse_up(gpui::MouseButton::Right, on_right_up);

                    if !compact.show_title {
                        tab_el = tab_el.justify_between();
                    }

                    tab_el = tab_el.child(leading_el);

                    if compact.show_title {
                        tab_el = tab_el.child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .truncate()
                                .child(UiLabel::new(full_title)),
                        );
                    }

                    tab_el.child(close_wrapper)
                }),
                is_active,
                hover_spring,
                active_spring,
            )
            .on_bounds(move |bounds| {
                let w = f32::from(bounds.size.width);
                if w > 12.0 {
                    widths_slot.borrow_mut().insert(tab_id, w);
                    let resting_x =
                        resolve_toolbar_item_resting_x(f32::from(bounds.origin.x), visual_dx);
                    bounds_slot.borrow_mut().insert(
                        tab_id,
                        Bounds::new(point(px(resting_x), bounds.origin.y), bounds.size),
                    );
                }
            });

            let item: AnyElement = if open_factor < 0.999 {
                let mr_comp = if total_tab_count > 1 {
                    -gap_px * (1.0 - open_factor)
                } else {
                    0.0
                };
                div()
                    .flex_shrink_0()
                    .mr(px(mr_comp))
                    .opacity(open_factor)
                    .overflow_hidden()
                    .child(tab_motion)
                    .into_any_element()
            } else if is_dragged {
                let dragged_wrap = div()
                    .flex_shrink_0()
                    .relative()
                    .left(px(visual_dx))
                    .cursor_grabbing()
                    .child(tab_motion);
                deferred(dragged_wrap).with_priority(10).into_any_element()
            } else if visual_dx.abs() > 0.05 {
                div()
                    .flex_shrink_0()
                    .relative()
                    .left(px(visual_dx))
                    .child(tab_motion)
                    .into_any_element()
            } else {
                tab_motion.into_any_element()
            };

            tab_items.push(item);
        }

        if any_favicon_animating {
            window.request_animation_frame();
        }

        // Splice collapsing ghost chips for tabs currently animating closed.
        for (ghost_vis, width_px, margin_right_px, opacity) in active_ghosts {
            let ghost_style = resolve_interactive_style(&self.stylesheet, None, &ghost_vis.classes);
            let ghost_pad_border_x = style_horizontal_pad_and_max_border(&ghost_style);
            let ghost_gap_px = ghost_style
                .base
                .gap
                .unwrap_or(DEFAULT_TAB_INNER_GAP_PX)
                .max(0.0);
            let ghost_font_size_px = ghost_style
                .base
                .font_size
                .unwrap_or(DEFAULT_TAB_FONT_SIZE_PX);
            let compact = resolve_tab_compact_chrome(
                ghost_vis.ghost.initial_width_px,
                ghost_pad_border_x,
                ghost_gap_px,
                ghost_font_size_px,
            );
            let leading = render_static_tab_leading_visual(
                ghost_vis.ghost.id,
                ghost_vis.leading,
                ghost_vis.favicon.clone(),
                ghost_vis.favicon_opacity,
                false,
            );
            let mut ghost_el = apply_style(div().flex().flex_row(), &ghost_style.base)
                .w(px(width_px))
                .min_w(px(0.0))
                .max_w(px(width_px))
                .mr(px(margin_right_px))
                .opacity(opacity)
                .flex_shrink_0()
                .overflow_hidden()
                .items_center()
                .gap(px(ghost_gap_px))
                .line_height(px(TAB_CONTROL_INNER_HEIGHT_PX));
            if !compact.show_title {
                ghost_el = ghost_el.justify_between();
            }
            ghost_el = ghost_el.child(leading);
            if compact.show_title {
                ghost_el = ghost_el.child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .truncate()
                        .child(UiLabel::new(SharedString::from(ghost_vis.title.clone()))),
                );
            }
            ghost_el = ghost_el.child(
                div()
                    .flex_shrink_0()
                    .w(px(TAB_CONTROL_INNER_HEIGHT_PX))
                    .h(px(TAB_CONTROL_INNER_HEIGHT_PX))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(VectorIcon::new(IconGlyph::Close).size(12.0)),
            );

            let insert_ix = ghost_vis.ghost.visual_index.min(tab_items.len());
            tab_items.insert(insert_ix, ghost_el.into_any_element());
        }

        let (nt_hover_spring, _) = resolve_css_motion_springs(&new_tab_style.base);
        let scroll_step_px = (layout.base_tab_width_px * 2.5)
            .max(layout.settled_strip_viewport_width_px * 0.4)
            .clamp(120.0, 360.0);

        let scroll_max_bound = layout.settled_max_scroll_px.max(layout.max_scroll_px);
        let live_left = (-f32::from(self.tab_bar_scroll.offset().x)).clamp(0.0, scroll_max_bound);
        let effective_left = {
            let s = self.tab_bar_smooth_scroll.borrow();
            if s.active { s.target_top_px } else { live_left }
        };
        let can_scroll_left = layout.wants_scroll_buttons && effective_left > 0.5;
        let can_scroll_right =
            layout.wants_scroll_buttons && effective_left + 0.5 < layout.settled_max_scroll_px;
        let (left_enabled_opacity, right_enabled_opacity) = if layout.show_scroll_buttons {
            self.tab_scroll_buttons.borrow_mut().step_enabled(
                can_scroll_left,
                can_scroll_right,
                now,
                reduce_motion,
            )
        } else {
            (0.38, 0.38)
        };
        let arrow_btn_w = snap_to_device_px(TAB_SCROLL_BTN_WIDTH_PX, scale_factor);

        if layout.show_scroll_buttons {
            let left_style = new_tab_style.clone();
            let max_s = layout.settled_max_scroll_px;
            let on_left_down = cx.listener(move |this, _, _, cx| {
                this.start_tab_bar_scroll_hold(-1.0, scroll_step_px, max_s, cx);
                cx.stop_propagation();
            });
            let scroll_left_btn = InteractiveMotion::new("tab-scroll-left", move |frame| {
                let mut btn = apply_animated_interactive_style(
                    div()
                        .id("tab-scroll-left")
                        .w(px(arrow_btn_w))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center(),
                    &left_style,
                    None,
                    frame,
                )
                .opacity(left_enabled_opacity)
                .child(
                    div()
                        .h(px(TAB_CONTROL_INNER_HEIGHT_PX))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(VectorIcon::new(IconGlyph::ChevronLeft).size(14.0)),
                );
                if can_scroll_left {
                    btn = btn.on_mouse_down(gpui::MouseButton::Left, on_left_down);
                }
                btn
            })
            .disabled(!can_scroll_left)
            .hover_spring(nt_hover_spring);
            let left_slot = div()
                .w(px(layout.arrow_button_clip_width_px))
                .mr(px(layout.arrow_button_neg_margin_px))
                .flex_shrink_0()
                .overflow_hidden()
                .flex()
                .justify_end()
                .opacity(arrows_phase)
                .child(scroll_left_btn);
            bar = bar.child(left_slot);
        }

        let fade_color = resolve_tab_bar_fade_color(&bar_style, &chrome_style, &self.stylesheet);
        let strip_scroll = div()
            .id("tab-strip-scroll")
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(gap_px))
            .overflow_x_scroll()
            .track_scroll(&self.tab_bar_scroll)
            .children(tab_items);

        let strip_vp_slot = self.tab_strip_viewport_bounds.clone();
        let strip_viewport_probe = canvas(
            move |bounds, _window, _cx| {
                if f32::from(bounds.size.width) > 4.0 {
                    *strip_vp_slot.borrow_mut() = Some(bounds);
                }
            },
            |_bounds, (), _window, _cx| {},
        )
        .absolute()
        .inset_0();
        let strip_host = div()
            .relative()
            .w(px(layout.strip_viewport_width_px))
            .flex_shrink_0()
            .overflow_hidden()
            .child(strip_viewport_probe)
            .child(strip_scroll)
            .child(
                TabStripScrollOverlay::new(
                    "tab-strip-scroll-overlay",
                    self.tab_bar_scroll.clone(),
                    self.tab_bar_smooth_scroll.clone(),
                )
                .scrollable(layout.is_scrollable)
                .max_scroll(layout.max_scroll_px, layout.settled_max_scroll_px)
                .fade_color(fade_color),
            );
        bar = bar.child(strip_host);

        if layout.show_scroll_buttons {
            let right_style = new_tab_style.clone();
            let max_s = layout.settled_max_scroll_px;
            let on_right_down = cx.listener(move |this, _, _, cx| {
                this.start_tab_bar_scroll_hold(1.0, scroll_step_px, max_s, cx);
                cx.stop_propagation();
            });
            let scroll_right_btn = InteractiveMotion::new("tab-scroll-right", move |frame| {
                let mut btn = apply_animated_interactive_style(
                    div()
                        .id("tab-scroll-right")
                        .w(px(arrow_btn_w))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center(),
                    &right_style,
                    None,
                    frame,
                )
                .opacity(right_enabled_opacity)
                .child(
                    div()
                        .h(px(TAB_CONTROL_INNER_HEIGHT_PX))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(VectorIcon::new(IconGlyph::ChevronRight).size(14.0)),
                );
                if can_scroll_right {
                    btn = btn.on_mouse_down(gpui::MouseButton::Left, on_right_down);
                }
                btn
            })
            .disabled(!can_scroll_right)
            .hover_spring(nt_hover_spring);
            let right_slot = div()
                .w(px(layout.arrow_button_clip_width_px))
                .ml(px(layout.arrow_button_neg_margin_px))
                .flex_shrink_0()
                .overflow_hidden()
                .flex()
                .justify_start()
                .opacity(arrows_phase)
                .child(scroll_right_btn);
            bar = bar.child(right_slot);
        }

        let on_new_tab = cx.listener(|this, _, window, cx| {
            this.open_new_tab(InternalPage::NewTab.url().to_string(), cx);
            this.focus_address_bar(window, cx);
        });
        let nt_width_slot = self.measured_new_tab_btn_width.clone();
        let new_tab_btn = InteractiveMotion::new("new-tab-btn", move |frame| {
            apply_animated_interactive_style(
                div()
                    .id("new-tab-btn")
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center(),
                &new_tab_style,
                None,
                frame,
            )
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            .on_click(on_new_tab)
            .child(tab_icon_slot(IconGlyph::Plus))
        })
        .hover_spring(nt_hover_spring)
        .on_bounds(move |bounds| {
            let w = f32::from(bounds.size.width);
            if w > 4.0 {
                nt_width_slot.set(w);
            }
        });

        let _ = bar_pad;
        bar.child(new_tab_btn).into_any_element()
    }

    fn render_tab_favicon(&self, tab: &vetra_core::Tab, favicon_opacity: f32) -> gpui::Div {
        let leading = resolve_tab_leading_visual(tab, self.tab_favicons.contains_key(&tab.id));
        render_static_tab_leading_visual(
            tab.id,
            leading,
            self.tab_favicons.get(&tab.id).cloned(),
            favicon_opacity,
            true,
        )
    }

    fn render_chrome_panel(
        &self,
        panel: ChromePanel,
        mut tab_strip_el: Option<AnyElement>,
        controls_side: Option<WindowControlsSide>,
        tab_bar_settled: bool,
        now: Instant,
        reduce_motion: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let is_tab_bar = panel == ChromePanel::TabBar;
        let selector = if is_tab_bar { "tab-bar" } else { "url-bar" };
        let bar_style = self.stylesheet.resolve(Some(selector), &[]);
        let panel_items = self.panel_items(panel);
        let nav_btn_style = resolve_interactive_style(&self.stylesheet, None, &["nav-btn"]);
        let (btn_hover_spring, btn_active_spring) = resolve_css_motion_springs(&nav_btn_style.base);
        let input_style = resolve_interactive_style(&self.stylesheet, Some("address-input"), &[]);
        let (input_hover_spring, input_active_spring) =
            resolve_css_motion_springs(&input_style.base);

        let customizing = self.customize_toolbar_active;
        let elapsed_secs = self
            .customize_toolbar_started_at
            .map(|start| now.saturating_duration_since(start).as_secs_f32())
            .unwrap_or(0.0);
        let active_drag = self.toolbar_drag;
        let customize_border: Hsla = rgba(0x60a5faff).into();
        let customize_drag_border: Hsla = rgba(0x93c5fdff).into();

        let active_tab = self.state.active_tab();
        let active_tab_id = active_tab.map(|t| t.id);
        let active_web_tab_id = active_tab
            .filter(|t| !t.is_internal() && t.lifecycle != TabLifecycle::Unloaded)
            .map(|t| t.id);
        let can_go_back = active_tab.is_some_and(|t| t.can_go_back);
        let can_go_forward = active_tab.is_some_and(|t| t.can_go_forward);
        let show_back =
            customizing || should_show_nav_button(can_go_back, self.settings.hide_back_when_empty);
        let show_forward = customizing
            || should_show_nav_button(can_go_forward, self.settings.hide_forward_when_empty);
        let bar_gap_px = bar_style.gap.unwrap_or(6.0).max(0.0);

        let is_stop = active_tab_shows_stop_button(self.state.active_tab());
        if self.reload_btn_was_stop.replace(is_stop) != is_stop {
            let next_nonce = self.reload_btn_swap_nonce.get().wrapping_add(1);
            self.reload_btn_swap_nonce.set(next_nonce);
            self.reload_last_anim.set(if self.settings.animations {
                ReloadIconAnim::Swap {
                    nonce: next_nonce,
                    to_stop: is_stop,
                }
            } else {
                ReloadIconAnim::None
            });
        }
        let reload_anim = if self.settings.animations {
            self.reload_last_anim.get()
        } else {
            ReloadIconAnim::None
        };
        let reload_glyph = if is_stop {
            IconGlyph::Close
        } else {
            IconGlyph::RotateCw
        };
        let strings = self.settings.language.strings();
        let menu_open = !customizing && self.is_menu_popup_open(cx);
        let menu_inactive_style =
            resolve_interactive_style(&self.stylesheet, Some("nav-menu"), &["nav-btn"]);
        let menu_active_style =
            resolve_interactive_style(&self.stylesheet, Some("nav-menu"), &["nav-btn", "active"]);

        let mut bar_items: Vec<AnyElement> = Vec::with_capacity(panel_items.len());
        let mut any_visible_before = false;

        let current_panel = if is_tab_bar {
            ChromePanel::TabBar
        } else {
            ChromePanel::UrlBar
        };
        let panel_keys = self.global_panel_keys(current_panel);
        let toolbar_item_bounds = &self.toolbar_item_bounds;
        let make_bounds_probe =
            |key: ToolbarItemKey,
             applied_offset_x: f32,
             extra_slot: Option<Rc<RefCell<Option<Bounds<Pixels>>>>>| {
                let item_slot = toolbar_item_bounds.get(&key).cloned();
                canvas(
                    move |bounds, _window, _cx| {
                        // Bounds of an element inside the visually-shifted wrapper include the
                        // temporary drag/slide offset. Subtract the exact offset applied on this
                        // frame so `toolbar_item_bounds` always stores the element's true resting
                        // layout slot coordinate — even after transferring across panels or when
                        // flex siblings resize.
                        let resting_x = px(resolve_toolbar_item_resting_x(
                            f32::from(bounds.origin.x),
                            applied_offset_x,
                        ));
                        let resting = Bounds::new(point(resting_x, bounds.origin.y), bounds.size);
                        if let Some(ref slot) = item_slot {
                            *slot.borrow_mut() = Some(resting);
                        }
                        if let Some(ref extra) = extra_slot {
                            *extra.borrow_mut() = Some(bounds);
                        }
                    },
                    |_bounds, (), _window, _cx| {},
                )
                .absolute()
                .inset_0()
            };

        for (item_idx, &key) in panel_keys.iter().enumerate() {
            let item = key.item;
            let is_dragged = active_drag
                .is_some_and(|d| d.panel == current_panel && d.index == item_idx)
                || self
                    .palette_drag
                    .and_then(|d| d.placed)
                    .is_some_and(|(p, idx)| p == current_panel && idx == item_idx);
            let visual_dx = if is_dragged {
                0.0
            } else {
                self.toolbar_slide_offsets
                    .get(&key)
                    .map(|s| s.x)
                    .unwrap_or(0.0)
            };
            let visual_opacity = if is_dragged {
                1.0
            } else {
                self.toolbar_item_fade_in
                    .get(&key)
                    .map(|&started| toolbar_crossfade_progress(started, now, reduce_motion))
                    .unwrap_or(1.0)
            };
            let customize_pulse = if customizing && !is_dragged {
                toolbar_customize_pulse(elapsed_secs, reduce_motion)
            } else {
                1.0
            };
            let item_customize_border = if is_dragged {
                customize_drag_border.opacity(0.65)
            } else {
                customize_border.opacity(0.42 + 0.44 * customize_pulse)
            };

            let item_visible = match item {
                ToolbarItem::Back => show_back,
                ToolbarItem::Forward => show_forward,
                ToolbarItem::TabStrip
                | ToolbarItem::Reload
                | ToolbarItem::AddressBar
                | ToolbarItem::History
                | ToolbarItem::Menu
                | ToolbarItem::Spacer => true,
            };
            let leading_gap = if any_visible_before { bar_gap_px } else { 0.0 };

            let wrap_item = |el: AnyElement, is_flex_grow: bool| -> AnyElement {
                let mut inner = div().relative().left(px(visual_dx));
                if is_flex_grow {
                    inner = inner.w_full();
                }
                if is_dragged {
                    inner = inner.opacity(0.22).cursor_grabbing();
                } else {
                    if visual_opacity < 0.999 {
                        inner = inner.opacity(visual_opacity);
                    }
                    if customizing {
                        inner = inner.cursor_grab();
                    }
                }
                let mut slot = div();
                if is_flex_grow {
                    slot = slot.flex_1().min_w_0();
                } else {
                    slot = slot.flex_shrink_0();
                }
                slot.child(inner.child(el)).into_any_element()
            };

            match item {
                ToolbarItem::TabStrip => {
                    let Some(strip) = tab_strip_el.take() else {
                        continue;
                    };
                    let bounds_probe = make_bounds_probe(key, visual_dx, None);
                    let drag_start =
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                            this.begin_toolbar_drag(
                                current_panel,
                                item_idx,
                                f32::from(event.position.x),
                                cx,
                            );
                            cx.stop_propagation();
                        });
                    let strip_wrap = div()
                        .id("chrome-tab-strip-slot")
                        .relative()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .flex_row()
                        .items_center()
                        .rounded(px(6.0))
                        .child(bounds_probe)
                        .child(strip)
                        .when(customizing, |el| {
                            el.child(customize_outline_overlay(
                                (0.0, 0.0, 0.0, 0.0),
                                6.0,
                                item_customize_border,
                                !is_dragged,
                                None,
                            ))
                            .child(
                                div()
                                    .id("chrome-tab-strip-drag-shield")
                                    .absolute()
                                    .inset_0()
                                    .occlude()
                                    .cursor_grab()
                                    .when(is_dragged, |s| s.cursor_grabbing())
                                    .on_mouse_down(gpui::MouseButton::Left, drag_start),
                            )
                        });
                    let strip_slot = div()
                        .w_full()
                        .min_w_0()
                        .pl(px(leading_gap))
                        .child(strip_wrap);
                    bar_items.push(wrap_item(strip_slot.into_any_element(), true));
                }
                ToolbarItem::Back | ToolbarItem::Forward => {
                    let (id, glyph, direction, can_nav, extra_slot) = if item == ToolbarItem::Back {
                        (
                            "nav-back",
                            IconGlyph::ArrowLeft,
                            NavHistoryDirection::Back,
                            can_go_back,
                            self.nav_back_btn_bounds.clone(),
                        )
                    } else {
                        (
                            "nav-forward",
                            IconGlyph::ArrowRight,
                            NavHistoryDirection::Forward,
                            can_go_forward,
                            self.nav_fwd_btn_bounds.clone(),
                        )
                    };
                    let reveal_id = if item == ToolbarItem::Back {
                        "nav-back-reveal"
                    } else {
                        "nav-forward-reveal"
                    };
                    let st = nav_btn_style.clone();
                    let bounds_probe = make_bounds_probe(key, visual_dx, Some(extra_slot));
                    let drag_start =
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                            this.begin_toolbar_drag(
                                current_panel,
                                item_idx,
                                f32::from(event.position.x),
                                cx,
                            );
                            cx.stop_propagation();
                        });
                    let tb_right_down =
                        cx.listener(|this, _event: &gpui::MouseDownEvent, _window, cx| {
                            this.right_pressed_toolbar = true;
                            cx.stop_propagation();
                        });
                    let tb_right_up =
                        cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
                            if this.right_pressed_toolbar {
                                this.right_pressed_toolbar = false;
                                this.open_toolbar_context_menu(
                                    event.position,
                                    Some((current_panel, item_idx)),
                                    window,
                                    cx,
                                );
                                cx.stop_propagation();
                            }
                        });
                    let on_left_down =
                        cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            if this.dismiss_open_nav_history_menu(direction, cx) {
                                this.nav_press_state = None;
                                *this.nav_hold_task.borrow_mut() = None;
                                return;
                            }
                            let generation = this.nav_press_generation.wrapping_add(1);
                            this.nav_press_generation = generation;
                            this.nav_press_state = Some(NavButtonPressState {
                                direction,
                                start_pos: event.position,
                                tab_id: active_tab_id,
                                can_nav,
                                menu_opened: false,
                                generation,
                            });
                            if can_nav && let Some(tid) = active_web_tab_id {
                                let _ = this.engine.request_history(tid);
                            }
                            let task = cx.spawn_in(window, async move |this, cx| {
                                cx.background_executor().timer(NAV_HISTORY_HOLD_DELAY).await;
                                let _ = this.update_in(cx, |this, win, cx| {
                                    if let Some(mut press) = this.nav_press_state
                                        && press.generation == generation
                                        && !press.menu_opened
                                    {
                                        press.menu_opened = true;
                                        this.nav_press_state = Some(press);
                                        this.open_nav_history_menu(direction, None, win, cx);
                                    }
                                });
                            });
                            *this.nav_hold_task.borrow_mut() = Some(task);
                        });
                    let on_left_up =
                        cx.listener(move |this, _event: &gpui::MouseUpEvent, _window, cx| {
                            *this.nav_hold_task.borrow_mut() = None;
                            if let Some(press) = this.nav_press_state.take()
                                && press.direction == direction
                                && !press.menu_opened
                                && press.can_nav
                                && let Some(tid) = press.tab_id
                            {
                                let delta = match direction {
                                    NavHistoryDirection::Back => -1,
                                    NavHistoryDirection::Forward => 1,
                                };
                                this.step_tab_history(tid, delta, cx);
                            }
                        });
                    let on_right_down =
                        cx.listener(move |this, _event: &gpui::MouseDownEvent, _window, cx| {
                            if this.dismiss_open_nav_history_menu(direction, cx) {
                                this.right_pressed_nav = None;
                                cx.stop_propagation();
                                return;
                            }
                            this.right_pressed_nav = Some(direction);
                            cx.stop_propagation();
                        });
                    let on_right_up =
                        cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
                            if this.right_pressed_nav.take() == Some(direction) {
                                this.open_nav_history_menu(
                                    direction,
                                    Some(event.position),
                                    window,
                                    cx,
                                );
                                cx.stop_propagation();
                            }
                        });

                    let btn_border_insets = style_border_widths(&st.base);
                    let btn_radius = st.base.border_radius.unwrap_or(6.0);
                    let btn = InteractiveMotion::new(id, move |frame| {
                        let mut el = apply_animated_interactive_style(
                            div()
                                .id(id)
                                .relative()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center(),
                            &st,
                            None,
                            frame,
                        );
                        if customizing {
                            el = el.border_color(gpui::transparent_black());
                            if is_dragged {
                                el = el.bg(customize_border.opacity(0.12));
                            }
                            el = el
                                .cursor_grab()
                                .on_mouse_down(gpui::MouseButton::Left, drag_start)
                                .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                .on_mouse_up(gpui::MouseButton::Right, tb_right_up);
                        } else {
                            el = el
                                .on_mouse_down(gpui::MouseButton::Left, on_left_down)
                                .on_mouse_up(gpui::MouseButton::Left, on_left_up)
                                .on_mouse_down(gpui::MouseButton::Right, on_right_down)
                                .on_mouse_up(gpui::MouseButton::Right, on_right_up);
                            if !can_nav {
                                el = el.opacity(0.38);
                            }
                        }
                        el.child(bounds_probe)
                            .child(nav_icon_slot(glyph))
                            .when(customizing, |el| {
                                el.child(customize_outline_overlay(
                                    btn_border_insets,
                                    btn_radius,
                                    item_customize_border,
                                    !is_dragged,
                                    None,
                                ))
                            })
                    })
                    .disabled(!customizing && !can_nav)
                    .hover_spring(btn_hover_spring);

                    let revealed =
                        AnimatedHorizontalReveal::new(reveal_id, item_visible, move || btn)
                            .leading_gap_px(leading_gap);
                    bar_items.push(wrap_item(revealed.into_any_element(), false));
                }
                ToolbarItem::Reload => {
                    let st = nav_btn_style.clone();
                    let bounds_probe = make_bounds_probe(key, visual_dx, None);
                    let drag_start =
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                            this.begin_toolbar_drag(
                                current_panel,
                                item_idx,
                                f32::from(event.position.x),
                                cx,
                            );
                            cx.stop_propagation();
                        });
                    let tb_right_down =
                        cx.listener(|this, _event: &gpui::MouseDownEvent, _window, cx| {
                            this.right_pressed_toolbar = true;
                            cx.stop_propagation();
                        });
                    let tb_right_up =
                        cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
                            if this.right_pressed_toolbar {
                                this.right_pressed_toolbar = false;
                                this.open_toolbar_context_menu(
                                    event.position,
                                    Some((current_panel, item_idx)),
                                    window,
                                    cx,
                                );
                                cx.stop_propagation();
                            }
                        });
                    let on_click = Box::new(cx.listener(move |this, _, _, cx| {
                        if let Some(active_id) = this.state.active_tab {
                            if active_tab_shows_stop_button(this.state.active_tab()) {
                                this.stop_tab_loading(active_id, cx);
                            } else {
                                this.reload_or_load_tab(active_id, cx);
                            }
                        }
                    }));
                    let btn = InteractiveMotion::new("nav-reload", move |frame| {
                        let icon_slot = if customizing {
                            nav_icon_slot(IconGlyph::RotateCw)
                        } else {
                            match reload_anim {
                                ReloadIconAnim::Spin(nonce) if !is_stop => div()
                                    .w(px(14.0))
                                    .h(px(NAV_CONTROL_INNER_HEIGHT_PX))
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        VectorIcon::new(reload_glyph).size(14.0).with_animation(
                                            ("nav-reload", nonce),
                                            Animation::new(ICON_SPIN_DURATION)
                                                .with_easing(m3_emphasized_decelerate),
                                            |icon, t| icon.rotate(t * std::f32::consts::TAU),
                                        ),
                                    ),
                                ReloadIconAnim::Swap { nonce, to_stop } => {
                                    let (out_glyph, in_glyph) = if to_stop {
                                        (IconGlyph::RotateCw, IconGlyph::Close)
                                    } else {
                                        (IconGlyph::Close, IconGlyph::RotateCw)
                                    };
                                    div()
                                        .w(px(14.0))
                                        .h(px(NAV_CONTROL_INNER_HEIGHT_PX))
                                        .flex_shrink_0()
                                        .relative()
                                        .child(
                                            div()
                                                .absolute()
                                                .inset_0()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(
                                                    VectorIcon::new(out_glyph)
                                                        .size(14.0)
                                                        .with_animation(
                                                            ("nav-reload-out", nonce),
                                                            Animation::new(ICON_SWAP_DURATION),
                                                            move |icon, t| {
                                                                let s =
                                                                    sample_icon_swap(t, to_stop);
                                                                icon.opacity(s.out_opacity)
                                                                    .scale(s.out_scale)
                                                                    .rotate(s.out_rotation_rad)
                                                            },
                                                        ),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .absolute()
                                                .inset_0()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(
                                                    VectorIcon::new(in_glyph)
                                                        .size(14.0)
                                                        .with_animation(
                                                            ("nav-reload-in", nonce),
                                                            Animation::new(ICON_SWAP_DURATION),
                                                            move |icon, t| {
                                                                let s =
                                                                    sample_icon_swap(t, to_stop);
                                                                icon.opacity(s.in_opacity)
                                                                    .scale(s.in_scale)
                                                                    .rotate(s.in_rotation_rad)
                                                            },
                                                        ),
                                                ),
                                        )
                                }
                                _ => nav_icon_slot(reload_glyph),
                            }
                        };

                        let btn_border_insets = style_border_widths(&st.base);
                        let btn_radius = st.base.border_radius.unwrap_or(6.0);
                        let mut el = apply_animated_interactive_style(
                            div()
                                .id("nav-reload")
                                .relative()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center(),
                            &st,
                            None,
                            frame,
                        );
                        if customizing {
                            el = el.border_color(gpui::transparent_black());
                            if is_dragged {
                                el = el.bg(customize_border.opacity(0.12));
                            }
                            el = el
                                .cursor_grab()
                                .on_mouse_down(gpui::MouseButton::Left, drag_start)
                                .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                .on_mouse_up(gpui::MouseButton::Right, tb_right_up);
                        } else {
                            el = el
                                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_click(on_click)
                                .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                .on_mouse_up(gpui::MouseButton::Right, tb_right_up);
                        }
                        el.child(bounds_probe)
                            .child(icon_slot)
                            .when(customizing, |el| {
                                el.child(customize_outline_overlay(
                                    btn_border_insets,
                                    btn_radius,
                                    item_customize_border,
                                    !is_dragged,
                                    None,
                                ))
                            })
                    })
                    .hover_spring(btn_hover_spring);

                    let slot = div().flex_shrink_0().pl(px(leading_gap)).child(btn);
                    bar_items.push(wrap_item(slot.into_any_element(), false));
                }
                ToolbarItem::History => {
                    let inactive_st = menu_inactive_style.clone();
                    let active_st = menu_active_style.clone();
                    let is_history_active = !customizing
                        && self.state.active_tab().and_then(|t| t.internal_page())
                            == Some(InternalPage::History);
                    let bounds_probe = make_bounds_probe(key, visual_dx, None);
                    let drag_start =
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                            this.begin_toolbar_drag(
                                current_panel,
                                item_idx,
                                f32::from(event.position.x),
                                cx,
                            );
                            cx.stop_propagation();
                        });
                    let tb_right_down =
                        cx.listener(|this, _event: &gpui::MouseDownEvent, _window, cx| {
                            this.right_pressed_toolbar = true;
                            cx.stop_propagation();
                        });
                    let tb_right_up =
                        cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
                            if this.right_pressed_toolbar {
                                this.right_pressed_toolbar = false;
                                this.open_toolbar_context_menu(
                                    event.position,
                                    Some((current_panel, item_idx)),
                                    window,
                                    cx,
                                );
                                cx.stop_propagation();
                            }
                        });
                    let on_click = Rc::new(cx.listener(|this, _, _, cx| {
                        this.open_internal_tab(InternalPage::History, cx);
                    }));
                    let hist_border_insets = style_border_widths(&inactive_st.base);
                    let hist_radius = inactive_st.base.border_radius.unwrap_or(6.0);
                    let btn = InteractiveMotion::new("nav-history", move |frame| {
                        let on_click_cb = on_click.clone();
                        let mut el = apply_animated_interactive_style(
                            div()
                                .id("nav-history")
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center(),
                            &inactive_st,
                            Some(&active_st),
                            frame,
                        )
                        .relative();
                        if customizing {
                            el = el.border_color(gpui::transparent_black());
                            if is_dragged {
                                el = el.bg(customize_border.opacity(0.12));
                            }
                            el = el
                                .cursor_grab()
                                .on_mouse_down(gpui::MouseButton::Left, drag_start)
                                .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                .on_mouse_up(gpui::MouseButton::Right, tb_right_up);
                        } else {
                            el = el
                                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation()
                                })
                                .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                .on_mouse_up(gpui::MouseButton::Right, tb_right_up)
                                .on_click(move |ev, win, cx| on_click_cb(ev, win, cx));
                        }
                        el.child(bounds_probe)
                            .child(nav_icon_slot(IconGlyph::History))
                            .when(customizing, |el| {
                                el.child(customize_outline_overlay(
                                    hist_border_insets,
                                    hist_radius,
                                    item_customize_border,
                                    !is_dragged,
                                    None,
                                ))
                            })
                    })
                    .active(is_history_active)
                    .hover_spring(btn_hover_spring)
                    .active_spring(btn_active_spring);

                    let slot = div().flex_shrink_0().pl(px(leading_gap)).child(btn);
                    bar_items.push(wrap_item(slot.into_any_element(), false));
                }
                ToolbarItem::Menu => {
                    let inactive_st = menu_inactive_style.clone();
                    let active_st = menu_active_style.clone();
                    let bounds_probe =
                        make_bounds_probe(key, visual_dx, Some(self.menu_btn_bounds.clone()));
                    let drag_start =
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                            this.begin_toolbar_drag(
                                current_panel,
                                item_idx,
                                f32::from(event.position.x),
                                cx,
                            );
                            cx.stop_propagation();
                        });
                    let tb_right_down =
                        cx.listener(|this, _event: &gpui::MouseDownEvent, _window, cx| {
                            this.right_pressed_toolbar = true;
                            cx.stop_propagation();
                        });
                    let tb_right_up =
                        cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
                            if this.right_pressed_toolbar {
                                this.right_pressed_toolbar = false;
                                this.open_toolbar_context_menu(
                                    event.position,
                                    Some((current_panel, item_idx)),
                                    window,
                                    cx,
                                );
                                cx.stop_propagation();
                            }
                        });
                    let on_menu_down =
                        cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                            this.toggle_menu_popup(event.position.y, window, cx);
                            cx.stop_propagation();
                        });
                    let menu_border_insets = style_border_widths(&inactive_st.base);
                    let menu_radius = inactive_st.base.border_radius.unwrap_or(6.0);
                    let btn = InteractiveMotion::new("nav-menu", move |frame| {
                        let mut el = apply_animated_interactive_style(
                            div()
                                .id("nav-menu")
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center(),
                            &inactive_st,
                            Some(&active_st),
                            frame,
                        )
                        .relative();
                        if customizing {
                            el = el.border_color(gpui::transparent_black());
                            if is_dragged {
                                el = el.bg(customize_border.opacity(0.12));
                            }
                            el = el
                                .cursor_grab()
                                .on_mouse_down(gpui::MouseButton::Left, drag_start)
                                .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                .on_mouse_up(gpui::MouseButton::Right, tb_right_up);
                        } else {
                            el = el
                                .on_mouse_down(gpui::MouseButton::Left, on_menu_down)
                                .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                .on_mouse_up(gpui::MouseButton::Right, tb_right_up);
                        }
                        el.child(bounds_probe)
                            .child(nav_icon_slot(IconGlyph::Menu))
                            .when(customizing, |el| {
                                el.child(customize_outline_overlay(
                                    menu_border_insets,
                                    menu_radius,
                                    item_customize_border,
                                    !is_dragged,
                                    None,
                                ))
                            })
                    })
                    .active(menu_open)
                    .hover_spring(btn_hover_spring)
                    .active_spring(btn_active_spring);

                    let slot = div().flex_shrink_0().pl(px(leading_gap)).child(btn);
                    bar_items.push(wrap_item(slot.into_any_element(), false));
                }
                ToolbarItem::AddressBar => {
                    let focused = !customizing && self.address_focused;
                    let caret_active_at = self.address_caret_active_at;
                    let text_value = self.address_input.text().to_string();
                    let is_placeholder = !focused && text_value.is_empty();
                    let display_text: SharedString = if is_placeholder {
                        SharedString::from(strings.address_placeholder)
                    } else {
                        SharedString::from(text_value)
                    };
                    let sel_range = self.address_input.selected_range();
                    let cursor_idx = self.address_input.cursor();
                    let address_line = self.address_line.clone();
                    let address_origin_x = self.address_text_origin_x.clone();
                    let bounds_probe = make_bounds_probe(key, visual_dx, None);
                    let drag_start =
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                            this.begin_toolbar_drag(
                                current_panel,
                                item_idx,
                                f32::from(event.position.x),
                                cx,
                            );
                            cx.stop_propagation();
                        });
                    let tb_right_down =
                        cx.listener(|this, _event: &gpui::MouseDownEvent, _window, cx| {
                            this.right_pressed_toolbar = true;
                            cx.stop_propagation();
                        });
                    let tb_right_up =
                        cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
                            if this.right_pressed_toolbar {
                                this.right_pressed_toolbar = false;
                                this.open_toolbar_context_menu(
                                    event.position,
                                    Some((current_panel, item_idx)),
                                    window,
                                    cx,
                                );
                                cx.stop_propagation();
                            }
                        });
                    let st = input_style.clone();

                    let text_canvas = canvas(
                        |_bounds, _window, _cx| {},
                        move |bounds, (), window, cx| {
                            let text_style = window.text_style();
                            let font_size = text_style.font_size.to_pixels(window.rem_size());
                            let line_height = (font_size * 1.35).max(px(18.0));
                            let text_color = if is_placeholder {
                                rgba(0x9ca3afaa).into()
                            } else {
                                text_style.color
                            };
                            let run = TextRun {
                                len: display_text.len(),
                                font: text_style.font(),
                                color: text_color,
                                background_color: None,
                                underline: None,
                                strikethrough: None,
                            };
                            let line = window.text_system().shape_line(
                                display_text.clone(),
                                font_size,
                                &[run],
                                None,
                            );

                            let delta_y = resolve_optical_baseline_delta(
                                line.ascent,
                                line.descent,
                                font_size,
                                line.runs.first().map(|r| r.font_id),
                                window,
                            );
                            let (box_y, glyph_paint_y) = address_text_vertical_positions(
                                bounds.origin.y,
                                bounds.size.height,
                                line_height,
                                delta_y,
                            );
                            let text_origin = point(bounds.origin.x, glyph_paint_y);

                            *address_origin_x.borrow_mut() = f32::from(bounds.origin.x);

                            if focused && sel_range.start != sel_range.end {
                                let start_x = line.x_for_index(sel_range.start);
                                let end_x = line.x_for_index(sel_range.end);
                                let sel_bounds = Bounds::new(
                                    point(bounds.origin.x + start_x, box_y),
                                    size((end_x - start_x).max(px(2.0)), line_height),
                                );
                                window.paint_quad(fill(sel_bounds, rgba(0x3b82f666)));
                            }

                            let _ = line.paint(
                                text_origin,
                                line_height,
                                TextAlign::Left,
                                None,
                                window,
                                cx,
                            );

                            if focused {
                                let reduce_motion = cx.reduce_motion();
                                let alpha = caret_blink_alpha(
                                    Instant::now().saturating_duration_since(caret_active_at),
                                    reduce_motion,
                                );
                                let caret_x = line.x_for_index(cursor_idx);
                                let caret_bounds = Bounds::new(
                                    point(bounds.origin.x + caret_x, box_y),
                                    size(px(2.0), line_height),
                                );
                                let caret_color = Hsla::from(rgba(0x93c5fdff)).opacity(alpha);
                                window.paint_quad(fill(caret_bounds, caret_color));
                                if !reduce_motion {
                                    window.request_animation_frame();
                                }
                            }

                            if !is_placeholder {
                                *address_line.borrow_mut() = Some(line);
                            } else {
                                *address_line.borrow_mut() = None;
                            }
                        },
                    )
                    .w_full()
                    .h(px(NAV_CONTROL_INNER_HEIGHT_PX));

                    let focus_border_target: Hsla = rgba(0x60a5faff).into();
                    let on_addr_down =
                        cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            if matches!(this.shortcut_edit, ShortcutEditState::Recording { .. }) {
                                this.shortcut_edit = ShortcutEditState::Idle;
                            }
                            this.select_state.dismiss();
                            this.settings_search_focused = false;
                            this.settings_search_dragging = false;
                            this.history_search_focused = false;
                            this.history_search_dragging = false;
                            this.focus_handle.focus(window, cx);
                            let _ = this.engine.focus_host();
                            this.address_caret_active_at = Instant::now();
                            if !this.address_focused {
                                this.address_focused = true;
                                this.address_dragging = false;
                                this.address_input.select_all();
                            } else {
                                let idx = this.address_index_for_x(f32::from(event.position.x));
                                if event.click_count >= 3 {
                                    this.address_input.select_all();
                                    this.address_dragging = false;
                                } else if event.click_count == 2 {
                                    this.address_input.select_word_at(idx);
                                    this.address_dragging = false;
                                } else {
                                    this.address_input.set_cursor(idx, event.modifiers.shift);
                                    this.address_dragging = true;
                                }
                            }
                            cx.notify();
                        });

                    let input_border_insets = style_border_widths(&st.base);
                    let input_radius = st.base.border_radius.unwrap_or(7.0);
                    let addr_box = div().flex_1().min_w_0().pl(px(leading_gap)).child(
                        InteractiveMotion::new("address-input", move |frame| {
                            let mut box_el = apply_animated_interactive_style(
                                div().id("address-input").relative(),
                                &st,
                                None,
                                frame,
                            )
                            .w_full();

                            if customizing {
                                box_el = box_el.border_color(gpui::transparent_black());
                                if is_dragged {
                                    box_el = box_el.bg(customize_border.opacity(0.12));
                                }
                                box_el = box_el
                                    .cursor_grab()
                                    .on_mouse_down(gpui::MouseButton::Left, drag_start)
                                    .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                    .on_mouse_up(gpui::MouseButton::Right, tb_right_up);
                            } else {
                                box_el = box_el
                                    .cursor_text()
                                    .on_mouse_down(gpui::MouseButton::Left, on_addr_down)
                                    .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                    .on_mouse_up(gpui::MouseButton::Right, tb_right_up);
                                if frame.active > 1e-3 {
                                    let rest_bc = st
                                        .base
                                        .border_color
                                        .or_else(|| st.base.border.map(|b| b.color))
                                        .map(crate::style_bridge::to_hsla)
                                        .unwrap_or(focus_border_target);
                                    let hov_bc = st
                                        .hover
                                        .border_color
                                        .or_else(|| st.hover.border.map(|b| b.color))
                                        .map(crate::style_bridge::to_hsla)
                                        .unwrap_or(rest_bc);
                                    let base_bc = lerp_hsla(rest_bc, hov_bc, frame.hover);
                                    box_el = box_el.border_color(lerp_hsla(
                                        base_bc,
                                        focus_border_target,
                                        frame.active,
                                    ));
                                }
                            }
                            box_el
                                .child(bounds_probe)
                                .child(div().w_full().overflow_hidden().child(text_canvas))
                                .when(customizing, |el| {
                                    el.child(customize_outline_overlay(
                                        input_border_insets,
                                        input_radius,
                                        item_customize_border,
                                        !is_dragged,
                                        None,
                                    ))
                                })
                        })
                        .active(focused)
                        .hover_spring(input_hover_spring)
                        .active_spring(input_active_spring),
                    );
                    bar_items.push(wrap_item(addr_box.into_any_element(), true));
                }
                ToolbarItem::Spacer => {
                    let bounds_probe = make_bounds_probe(key, visual_dx, None);
                    let drag_start =
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                            this.begin_toolbar_drag(
                                current_panel,
                                item_idx,
                                f32::from(event.position.x),
                                cx,
                            );
                            cx.stop_propagation();
                        });
                    let tb_right_down =
                        cx.listener(|this, _event: &gpui::MouseDownEvent, _window, cx| {
                            this.right_pressed_toolbar = true;
                            cx.stop_propagation();
                        });
                    let tb_right_up =
                        cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
                            if this.right_pressed_toolbar {
                                this.right_pressed_toolbar = false;
                                this.open_toolbar_context_menu(
                                    event.position,
                                    Some((current_panel, item_idx)),
                                    window,
                                    cx,
                                );
                                cx.stop_propagation();
                            }
                        });
                    let spacer = div()
                        .id(("nav-spacer", key.occurrence))
                        .relative()
                        .w(px(WINDOW_DRAG_HANDLE_MIN_WIDTH_PX))
                        .h(px(NAV_CONTROL_INNER_HEIGHT_PX + 10.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                        .on_mouse_up(gpui::MouseButton::Right, tb_right_up)
                        .when(customizing, |el| {
                            el.on_mouse_down(gpui::MouseButton::Left, drag_start).child(
                                customize_outline_overlay(
                                    (0.0, 0.0, 0.0, 0.0),
                                    6.0,
                                    item_customize_border,
                                    !is_dragged,
                                    Some(customize_border.opacity(if is_dragged {
                                        0.14
                                    } else {
                                        0.06
                                    })),
                                ),
                            )
                        })
                        .child(bounds_probe);
                    let slot = div().flex_shrink_0().pl(px(leading_gap)).child(spacer);
                    bar_items.push(wrap_item(slot.into_any_element(), false));
                }
            }

            if item_visible {
                any_visible_before = true;
            }
        }

        let bar_height_slot = if is_tab_bar {
            self.measured_tab_bar_height.clone()
        } else {
            self.measured_url_bar_height.clone()
        };
        let should_measure_height = !is_tab_bar || tab_bar_settled;
        let bar_height_probe = canvas(
            move |bounds, _window, _cx| {
                if should_measure_height {
                    let h = f32::from(bounds.size.height);
                    if h > 4.0 {
                        bar_height_slot.set(h);
                    }
                }
            },
            |_bounds, (), _window, _cx| {},
        )
        .absolute()
        .inset_0();

        let bar_right_down = cx.listener(|this, _event: &gpui::MouseDownEvent, _window, cx| {
            this.right_pressed_toolbar = true;
            cx.stop_propagation();
        });
        let bar_right_up = cx.listener(|this, event: &gpui::MouseUpEvent, window, cx| {
            if this.right_pressed_toolbar {
                this.right_pressed_toolbar = false;
                this.open_toolbar_context_menu(event.position, None, window, cx);
                cx.stop_propagation();
            }
        });

        let bar_id = if is_tab_bar { "tab-bar" } else { "url-bar" };
        let mut chrome_bar = apply_style(div().id(bar_id), &bar_style)
            .relative()
            .w_full()
            .gap(px(0.0))
            .items_center()
            .when(is_tab_bar, |el| {
                let url_bar_style = self.stylesheet.resolve(Some("url-bar"), &[]);
                let (tab_pt, tab_pb) = resolve_tab_bar_vertical_padding(
                    bar_style.padding,
                    url_bar_style.padding,
                    self.settings.tab_bar_above_url_bar,
                );
                el.pt(px(tab_pt)).pb(px(tab_pb)).overflow_hidden()
            })
            .when(customizing && panel_items.is_empty(), |el| {
                el.min_h(px(36.0))
            })
            .on_mouse_down(gpui::MouseButton::Right, bar_right_down)
            .on_mouse_up(gpui::MouseButton::Right, bar_right_up)
            .child(bar_height_probe);
        let bar_border_insets = style_border_widths(&bar_style);
        let bar_radius = bar_style.border_radius.unwrap_or(0.0);
        let mut bar_customize_outline = None;
        if customizing {
            let pulse = toolbar_customize_pulse(elapsed_secs, reduce_motion);
            let is_dragging_bar = self
                .chrome_bar_drag
                .is_some_and(|d| d.bar_is_tab_bar == is_tab_bar);
            let bar_outline_color = if is_dragging_bar {
                customize_drag_border
            } else {
                customize_border.opacity(0.32 + 0.36 * pulse)
            };
            bar_customize_outline = Some(customize_outline_overlay(
                bar_border_insets,
                bar_radius,
                bar_outline_color,
                !is_dragging_bar,
                None,
            ));
            chrome_bar = chrome_bar
                .border_color(gpui::transparent_black())
                .when(is_dragging_bar, |el| {
                    el.bg(customize_border.opacity(0.08)).cursor_grabbing()
                })
                .when(!is_dragging_bar, |el| el.cursor_grab())
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                        let y = f32::from(event.position.y);
                        this.chrome_bar_drag = Some(ChromeBarDragState {
                            bar_is_tab_bar: is_tab_bar,
                            start_y: y,
                            current_y: y,
                            dirty: false,
                        });
                        cx.stop_propagation();
                        cx.notify();
                    }),
                );
        } else if !self.startup_system_window_frame {
            let controls_side_for_drag = controls_side;
            let controls_h_slot = if is_tab_bar {
                self.measured_tab_bar_height.clone()
            } else {
                self.measured_url_bar_height.clone()
            };
            chrome_bar = chrome_bar.on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    if this.visual_fullscreen() {
                        return;
                    }
                    if let Some(side) = controls_side_for_drag {
                        let vp_w = f32::from(window.viewport_size().width);
                        let ch = controls_h_slot.get().max(24.0);
                        if window_controls_rect_contains_point(
                            f32::from(event.position.x),
                            f32::from(event.position.y),
                            vp_w,
                            ch,
                            side,
                        ) {
                            // Leave event propagating so gpui passes WM_NCLBUTTONDOWN to DefWindowProcW.
                            return;
                        }
                    }
                    if event.click_count == 2 {
                        window.zoom_window();
                    } else {
                        request_system_window_move(
                            this.window_hwnd.load(Ordering::Relaxed),
                            window,
                        );
                    }
                    cx.stop_propagation();
                }),
            );
        }
        for el in bar_items {
            chrome_bar = chrome_bar.child(el);
        }
        if let Some(side) = controls_side {
            match side {
                WindowControlsSide::Right => {
                    let orig_pr = bar_style.padding.map(|p| p.right.max(0.0)).unwrap_or(0.0);
                    chrome_bar = chrome_bar.pr(px(orig_pr + WINDOW_CONTROLS_TOTAL_WIDTH_PX));
                }
                WindowControlsSide::Left => {
                    let orig_pl = bar_style.padding.map(|p| p.left.max(0.0)).unwrap_or(0.0);
                    chrome_bar = chrome_bar.pl(px(orig_pl + WINDOW_CONTROLS_TOTAL_WIDTH_PX));
                }
            }
            let has_flex_grow_item = panel_items.contains(&ToolbarItem::AddressBar)
                || panel_items.contains(&ToolbarItem::TabStrip);
            if is_tab_bar && !has_flex_grow_item {
                chrome_bar = chrome_bar.child(
                    div()
                        .id("window-drag-area")
                        .flex_1()
                        .min_w(px(0.0))
                        .h_full(),
                );
            }
        }
        if let Some(outline) = bar_customize_outline {
            chrome_bar = chrome_bar.child(outline);
        }
        chrome_bar
    }

    fn render_window_controls(
        &self,
        height_px: f32,
        side: WindowControlsSide,
        customizing: bool,
        pulse: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = UiPalette::from_stylesheet(&self.stylesheet);
        let is_light = palette.window_bg.l > 0.5;
        let icon_rest = if is_light {
            rgba(0x1f2328e0).into()
        } else {
            rgba(0xe6e9f2d8).into()
        };
        let icon_hover = if is_light {
            rgba(0x111318ff).into()
        } else {
            rgba(0xffffffff).into()
        };
        let neutral_hover_bg: Hsla = if is_light {
            rgba(0x00000014).into()
        } else {
            rgba(0xffffff1a).into()
        };
        let neutral_press_bg: Hsla = if is_light {
            rgba(0x00000024).into()
        } else {
            rgba(0xffffff28).into()
        };
        let close_hover_bg: Hsla = rgba(0xc42b1cff).into();
        let close_press_bg: Hsla = rgba(0xb02719ff).into();
        let close_icon_hover: Hsla = rgba(0xffffffff).into();
        let transparent_bg: Hsla = rgba(0x00000000).into();
        let hover_spring = crate::motion::effects_fast_spring();
        let is_maximized = window.is_maximized();
        let is_dragging = self.window_controls_drag.is_some();
        let customize_border: Hsla = rgba(0x60a5faff).into();
        let customize_drag_border: Hsla = rgba(0x93c5fdff).into();

        let make_btn =
            |id: &'static str, glyph: IconGlyph, area: WindowControlArea, is_close: bool| {
                InteractiveMotion::new(id, move |frame| {
                    let target_hover_bg = if is_close {
                        close_hover_bg
                    } else {
                        neutral_hover_bg
                    };
                    let target_press_bg = if is_close {
                        close_press_bg
                    } else {
                        neutral_press_bg
                    };
                    let bg = if customizing {
                        transparent_bg
                    } else {
                        lerp_hsla(
                            lerp_hsla(transparent_bg, target_hover_bg, frame.hover),
                            target_press_bg,
                            frame.press,
                        )
                    };
                    let fg = if customizing {
                        icon_rest
                    } else {
                        lerp_hsla(
                            icon_rest,
                            if is_close {
                                close_icon_hover
                            } else {
                                icon_hover
                            },
                            frame.hover.max(frame.press),
                        )
                    };
                    #[allow(unused_mut)]
                    let mut btn = div()
                        .id(id)
                        .w(px(WINDOW_CONTROL_BTN_WIDTH_PX))
                        .h_full()
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(bg)
                        .text_color(fg)
                        .when(!customizing, |el| el.window_control_area(area))
                        .child(VectorIcon::new(glyph).size(12.0));
                    #[cfg(not(target_os = "windows"))]
                    if !customizing {
                        btn = btn
                            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .on_click(move |_, window, _| match area {
                                WindowControlArea::Min => window.minimize_window(),
                                WindowControlArea::Max => window.zoom_window(),
                                WindowControlArea::Close => window.remove_window(),
                                WindowControlArea::Drag => {}
                            });
                    }
                    btn
                })
                .hover_spring(Some(hover_spring))
            };

        let btn_min = make_btn(
            "window-btn-min",
            IconGlyph::WindowMinimize,
            WindowControlArea::Min,
            false,
        );
        let btn_max = make_btn(
            "window-btn-max",
            if is_maximized {
                IconGlyph::WindowRestore
            } else {
                IconGlyph::WindowMaximize
            },
            WindowControlArea::Max,
            false,
        );
        let btn_close = make_btn(
            "window-btn-close",
            IconGlyph::WindowClose,
            WindowControlArea::Close,
            true,
        );

        let mut container = div()
            .id("window-controls")
            .relative()
            .h(px(height_px.max(24.0)))
            .flex()
            .flex_row()
            .items_center();
        container = match side {
            WindowControlsSide::Right => container.child(btn_min).child(btn_max).child(btn_close),
            WindowControlsSide::Left => container.child(btn_close).child(btn_min).child(btn_max),
        };

        if customizing {
            let wc_border_color = if is_dragging {
                customize_drag_border
            } else {
                customize_border.opacity(0.42 + 0.44 * pulse)
            };
            let wc_fill = if is_dragging {
                Some(customize_border.opacity(0.12))
            } else {
                None
            };
            container = container
                .rounded(px(6.0))
                .when(is_dragging, |el| el.cursor_grabbing())
                .when(!is_dragging, |el| el.cursor_grab())
                .child(customize_outline_overlay(
                    (0.0, 0.0, 0.0, 0.0),
                    6.0,
                    wc_border_color,
                    !is_dragging,
                    wc_fill,
                ))
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                        let x = f32::from(event.position.x);
                        let vp_w = f32::from(window.viewport_size().width);
                        let side = this.settings.window_controls_side;
                        let anchor_x = match side {
                            WindowControlsSide::Left => 0.0,
                            WindowControlsSide::Right => {
                                (vp_w - WINDOW_CONTROLS_TOTAL_WIDTH_PX).max(0.0)
                            }
                        };
                        let grab_offset_x =
                            (x - anchor_x).clamp(0.0, WINDOW_CONTROLS_TOTAL_WIDTH_PX);
                        this.window_controls_drag = Some(WindowControlsDragState {
                            grab_offset_x,
                            current_x: x,
                            initial_side: side,
                        });
                        cx.stop_propagation();
                        cx.notify();
                    }),
                );
            if let Some(drag) = self.window_controls_drag {
                let vp_w = f32::from(window.viewport_size().width);
                let dx =
                    compute_window_controls_drag_dx(side, vp_w, drag.current_x, drag.grab_offset_x);
                container = container.relative().left(px(dx));
                return deferred(container).with_priority(6).into_any_element();
            }
        }
        container.into_any_element()
    }

    fn render_viewport_slot(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let engine_rc = self.engine.clone();
        let host_attached = self.host_attached.clone();
        let last_viewport = self.last_viewport.clone();
        let viewport_guard = self.viewport_guard.clone();
        let active_tab = self.state.active_tab().cloned();
        let initial_loaded_web_tabs: Vec<(TabId, String)> = if !*self.host_attached.borrow() {
            self.state
                .tabs
                .iter()
                .filter(|t| !t.is_internal() && t.lifecycle != TabLifecycle::Unloaded)
                .map(|t| (t.id, t.url.clone()))
                .collect()
        } else {
            Vec::new()
        };
        let active_internal = active_tab.as_ref().and_then(|t| t.internal_page());
        let active_unloaded_web = active_tab
            .as_ref()
            .filter(|t| !t.is_internal() && t.lifecycle == TabLifecycle::Unloaded)
            .cloned();
        let backend_name = self.engine.backend_name();
        let is_fullscreen = self.visual_fullscreen();
        let web_fullscreen_backdrop = is_fullscreen
            && active_internal.is_none()
            && active_unloaded_web.is_none()
            && backend_name != "stub";

        let cef_extra_reserve_logical = if !is_fullscreen
            && self.tab_bar_slide.cef_reserves_tab_bar()
            && !self.tab_bar_slide.is_settled()
        {
            self.measured_tab_bar_height.get() * (1.0 - self.tab_bar_slide.phase())
        } else {
            0.0
        };

        let slot_canvas = canvas(
            move |bounds, window, _cx| {
                let scale = window.scale_factor();
                let win_phys = window_physical_size(window);
                let adj_y_logical = f32::from(bounds.origin.y) + cef_extra_reserve_logical;
                let adj_h_logical =
                    (f32::from(bounds.size.height) - cef_extra_reserve_logical).max(1.0);
                let rect = ViewportRect {
                    x: (f32::from(bounds.origin.x) * scale).round() as i32,
                    y: (adj_y_logical * scale).round() as i32,
                    width: (f32::from(bounds.size.width) * scale).max(1.0).round() as u32,
                    height: (adj_h_logical * scale).max(1.0).round() as u32,
                };

                let mut attached = host_attached.borrow_mut();
                if !*attached {
                    if f32::from(bounds.size.width) < 2.0 || f32::from(bounds.size.height) < 2.0 {
                        return;
                    }
                    match window.window_handle() {
                        Ok(wh) => {
                            debug!(?rect, "Attaching web engine to GPUI host window");
                            match engine_rc.attach_host(wh.as_raw(), rect) {
                                Ok(()) => {
                                    *attached = true;
                                    *last_viewport.borrow_mut() = rect;
                                    for (tab_id, tab_url) in &initial_loaded_web_tabs {
                                        debug!(
                                            ?tab_id,
                                            url = %tab_url,
                                            "Ensuring initial non-unloaded tab loaded"
                                        );
                                        if let Err(err) =
                                            engine_rc.ensure_tab_loaded(*tab_id, tab_url)
                                        {
                                            warn!(%err, "ensure_tab_loaded failed");
                                        }
                                    }
                                    if let Some(ref tab) = active_tab {
                                        if tab.is_internal()
                                            || tab.lifecycle == TabLifecycle::Unloaded
                                        {
                                            let _ = engine_rc.set_active_tab(None);
                                        } else if let Err(err) =
                                            engine_rc.set_active_tab(Some(tab.id))
                                        {
                                            warn!(%err, "set_active_tab failed");
                                        }
                                    }
                                }
                                Err(err) => warn!(%err, "attach_host failed"),
                            }
                        }
                        Err(err) => warn!(%err, "window_handle() failed"),
                    }
                } else if let Some(filtered) = viewport_guard.borrow_mut().filter_canvas_viewport(
                    win_phys,
                    rect,
                    Instant::now(),
                ) && *last_viewport.borrow() != filtered
                {
                    *last_viewport.borrow_mut() = filtered;
                    let _ = engine_rc.set_viewport(filtered);
                }
            },
            |_bounds, _state, _window, _cx| {},
        )
        .size_full();

        let mut container = div().relative().flex_1().size_full().child(slot_canvas);
        if web_fullscreen_backdrop {
            container = container.bg(gpui::black());
        }

        if let Some(page) = active_internal {
            let palette = UiPalette::from_stylesheet(&self.stylesheet);
            let page_overlay = div().absolute().inset_0().on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    let mut changed = false;
                    if this.address_focused {
                        this.address_focused = false;
                        this.address_dragging = false;
                        changed = true;
                    }
                    if this.settings_search_focused {
                        this.settings_search_focused = false;
                        this.settings_search_dragging = false;
                        changed = true;
                    }
                    if this.history_search_focused {
                        this.history_search_focused = false;
                        this.history_search_dragging = false;
                        changed = true;
                    }
                    if matches!(this.shortcut_edit, ShortcutEditState::Recording { .. }) {
                        this.shortcut_edit = ShortcutEditState::Idle;
                        changed = true;
                    }
                    if changed {
                        cx.notify();
                    }
                }),
            );

            container = match page {
                InternalPage::NewTab => {
                    let data = NewTabPageData {
                        palette,
                        app_name: APP_NAME.to_string(),
                    };
                    container.child(page_overlay.child(render_new_tab_page(data)))
                }
                InternalPage::History => {
                    let now_ms = current_unix_ms();
                    let offset_min = local_utc_offset_minutes_for_unix_ms(now_ms);
                    let search_query = self.history_search_input.text().to_string();
                    let (total_entries_count, raw_groups) = self
                        .shared_history
                        .lock()
                        .map(|g| {
                            (
                                g.history.len(),
                                g.history.query_grouped(
                                    &search_query,
                                    now_ms,
                                    offset_min,
                                    self.settings.language,
                                ),
                            )
                        })
                        .unwrap_or((0, Vec::new()));

                    let total_matching: usize = raw_groups.iter().map(|g| g.entries.len()).sum();
                    let limit = self.history_visible_limit.max(HISTORY_PAGE_INITIAL_LIMIT);
                    let remaining_hidden_count = total_matching.saturating_sub(limit);
                    let mut visible_ordered_ids: Vec<HistoryEntryId> = Vec::new();
                    let mut budget = limit;
                    let mut group_views = Vec::new();
                    let mut selected_matching_count = 0usize;

                    for grp in raw_groups {
                        let all_matching_ids: Vec<HistoryEntryId> =
                            grp.entries.iter().map(|e| e.id).collect();
                        for &id in &all_matching_ids {
                            if self.history_selected_ids.contains(&id) {
                                selected_matching_count += 1;
                            }
                        }
                        if budget == 0 {
                            continue;
                        }
                        let take_n = grp.entries.len().min(budget);
                        budget -= take_n;
                        let check_state = resolve_group_check_state(
                            &all_matching_ids,
                            &self.history_selected_ids,
                        );
                        let mut rows = Vec::with_capacity(take_n);
                        for entry in grp.entries.into_iter().take(take_n) {
                            visible_ordered_ids.push(entry.id);
                            let dt = civil_datetime_from_unix_ms(entry.visited_at_ms, offset_min);
                            let favicon = self
                                .favicon_cache
                                .get(&entry.url)
                                .and_then(|bytes| decode_favicon_render_image(&bytes, cx));
                            let selected = self.history_selected_ids.contains(&entry.id);
                            rows.push(HistoryEntryRowView {
                                id: entry.id,
                                time_text: format_wall_time(dt.hour, dt.minute),
                                title: entry.title,
                                url: entry.url,
                                favicon,
                                selected,
                            });
                        }
                        group_views.push(HistoryDayGroupView {
                            date: grp.date,
                            heading: grp.heading,
                            all_matching_ids,
                            check_state,
                            rows,
                        });
                    }

                    let page_data = HistoryPageData {
                        palette,
                        language: self.settings.language,
                        scroll_handle: self.history_scroll.clone(),
                        smooth_scroll: self.history_smooth_scroll.clone(),
                        overlay_scrollbars: self.prefers_overlay_scrollbars,
                        retention: self.settings.history_retention,
                        clear_range: self.history_clear_range,
                        clear_range_select_open: self
                            .select_state
                            .is_open("history-clear-range-select"),
                        total_entries_count,
                        selected_count: selected_matching_count,
                        remaining_hidden_count,
                        groups: group_views,
                        search_query,
                        search_focused: self.history_search_focused,
                        search_cursor: self.history_search_input.cursor(),
                        search_selection: self.history_search_input.selected_range(),
                        search_caret_active_at: self.history_search_caret_active_at,
                        search_text_line: self.history_search_line.clone(),
                        search_text_origin_x: self.history_search_text_origin_x.clone(),
                    };

                    let page_actions = HistoryPageActions {
                        on_search_mouse_down: Box::new(cx.listener(
                            |this, event: &gpui::MouseDownEvent, window, cx| {
                                this.address_focused = false;
                                this.address_dragging = false;
                                this.settings_search_focused = false;
                                this.settings_search_dragging = false;
                                this.select_state.dismiss();
                                this.focus_handle.focus(window, cx);
                                this.history_search_caret_active_at = Instant::now();
                                if !this.history_search_focused {
                                    this.history_search_focused = true;
                                    this.history_search_dragging = false;
                                    this.history_search_input.select_all();
                                } else {
                                    let idx = this
                                        .history_search_index_for_x(f32::from(event.position.x));
                                    if event.click_count >= 3 {
                                        this.history_search_input.select_all();
                                        this.history_search_dragging = false;
                                    } else if event.click_count == 2 {
                                        this.history_search_input.select_word_at(idx);
                                        this.history_search_dragging = false;
                                    } else {
                                        this.history_search_input
                                            .set_cursor(idx, event.modifiers.shift);
                                        this.history_search_dragging = true;
                                    }
                                }
                                cx.stop_propagation();
                                cx.notify();
                            },
                        )),
                        on_clear_search: Box::new(cx.listener(|this, _, window, cx| {
                            this.history_search_input.set_text("");
                            this.history_search_focused = true;
                            this.history_search_dragging = false;
                            this.history_search_caret_active_at = Instant::now();
                            this.history_visible_limit = HISTORY_PAGE_INITIAL_LIMIT;
                            this.select_state.dismiss();
                            this.reset_history_scroll();
                            this.focus_handle.focus(window, cx);
                            cx.notify();
                        })),
                        on_toggle_clear_range_select: Box::new(cx.listener(
                            |this, _, window, cx| {
                                this.address_focused = false;
                                this.address_dragging = false;
                                this.history_search_focused = false;
                                this.history_search_dragging = false;
                                this.focus_handle.focus(window, cx);
                                this.select_state.toggle("history-clear-range-select");
                                cx.notify();
                            },
                        )),
                        on_dismiss_clear_range_select: Box::new(cx.listener(|this, _, _, cx| {
                            if this.select_state.dismiss() {
                                cx.notify();
                            }
                        })),
                        on_select_clear_range: Rc::new(cx.listener(|this, &range, _, cx| {
                            this.select_state.dismiss();
                            this.history_clear_range = range;
                            cx.notify();
                        })),
                        on_request_clear_range: Box::new(cx.listener(|this, _, window, cx| {
                            this.select_state.dismiss();
                            this.request_clear_history_range(window, cx);
                        })),
                        on_open_settings: Box::new(cx.listener(|this, _, _, cx| {
                            this.settings_section = SettingsSection::General;
                            this.open_internal_tab(InternalPage::Settings, cx);
                        })),
                        on_open_entry: Rc::new(cx.listener(
                            |this, (url, in_new_tab): &(String, bool), _, cx| {
                                if *in_new_tab {
                                    this.open_new_tab_after(this.state.active_tab, url.clone(), cx);
                                } else if let Some(active_id) = this.state.active_tab {
                                    this.address_input.set_text(url.clone());
                                    this.address_focused = false;
                                    this.address_dragging = false;
                                    this.navigate_tab_normalized(active_id, url.clone(), Some(cx));
                                    this.sync_session_persistence(Instant::now(), false);
                                    cx.notify();
                                }
                            },
                        )),
                        on_toggle_entry: Rc::new(cx.listener(
                            move |this, &(entry_id, shift): &(HistoryEntryId, bool), _, cx| {
                                apply_history_item_toggle(
                                    &mut this.history_selected_ids,
                                    &mut this.history_selection_anchor,
                                    &visible_ordered_ids,
                                    entry_id,
                                    shift,
                                );
                                cx.notify();
                            },
                        )),
                        on_toggle_day_group: Rc::new(cx.listener(
                            |this, group_ids: &Vec<HistoryEntryId>, _, cx| {
                                apply_history_day_group_toggle(
                                    &mut this.history_selected_ids,
                                    group_ids,
                                );
                                cx.notify();
                            },
                        )),
                        on_delete_selected: Box::new(cx.listener(|this, _, window, cx| {
                            this.select_state.dismiss();
                            this.request_delete_selected_history_entries(window, cx);
                        })),
                        on_clear_selection: Box::new(cx.listener(|this, _, _, cx| {
                            if this.history_search_input.text().trim().is_empty() {
                                this.history_selected_ids.clear();
                            } else {
                                let matching = this.matching_selected_history_ids();
                                this.history_selected_ids
                                    .retain(|id| !matching.contains(id));
                            }
                            this.history_selection_anchor = None;
                            cx.notify();
                        })),
                        on_show_more: Box::new(cx.listener(|this, _, _, cx| {
                            this.history_visible_limit = this
                                .history_visible_limit
                                .saturating_add(HISTORY_PAGE_LOAD_MORE_STEP);
                            cx.notify();
                        })),
                    };

                    container
                        .child(page_overlay.child(render_history_page(page_data, page_actions)))
                }
                InternalPage::Settings => {
                    let settings_path = std::path::absolute(&self.config.settings_path)
                        .unwrap_or_else(|_| self.config.settings_path.clone())
                        .display()
                        .to_string();
                    let page_data = SettingsPageData {
                        palette,
                        language: self.settings.language,
                        active_section: self.settings_section,
                        scroll_handle: self.settings_scroll.clone(),
                        smooth_scroll: self.settings_smooth_scroll.clone(),
                        overlay_scrollbars: self.prefers_overlay_scrollbars,
                        language_select_open: self.select_state.is_open("setting-language-select"),
                        history_retention_select_open: self
                            .select_state
                            .is_open("setting-history-retention-select"),
                        animations: self.settings.animations,
                        system_window_frame: self.settings.system_window_frame,
                        restore_previous_tabs: self.settings.restore_previous_tabs,
                        history_retention: self.settings.history_retention,
                        auto_hide_tabs: self.settings.auto_hide_tabs,
                        auto_load_unloaded_tabs: self.settings.auto_load_unloaded_tabs,
                        tab_min_width_lower_px: resolve_theme_min_tab_width_px(&self.stylesheet),
                        tab_min_width: self.settings.tab_min_width,
                        tab_max_width_px: self.settings.tab_max_width_px,
                        shortcuts: self.settings.shortcuts.clone(),
                        shortcut_edit: self.shortcut_edit.clone(),
                        numbered_shortcuts_expanded: self.numbered_shortcuts_expanded,
                        restart_required: self.settings_require_restart(),
                        settings_path,
                        search_query: self.settings_search_input.text().to_string(),
                        search_focused: self.settings_search_focused,
                        search_cursor: self.settings_search_input.cursor(),
                        search_selection: self.settings_search_input.selected_range(),
                        search_caret_active_at: self.settings_search_caret_active_at,
                        search_text_line: self.settings_search_line.clone(),
                        search_text_origin_x: self.settings_search_text_origin_x.clone(),
                    };
                    let page_actions = SettingsPageActions {
                        on_select_section: Rc::new(cx.listener(|this, &section, window, cx| {
                            this.address_focused = false;
                            this.address_dragging = false;
                            this.settings_search_focused = false;
                            this.settings_search_dragging = false;
                            let had_search = !this.settings_search_input.is_empty();
                            if had_search {
                                this.settings_search_input.set_text("");
                            }
                            this.focus_handle.focus(window, cx);
                            let switched = apply_settings_section_switch(
                                &mut this.settings_section,
                                section,
                                &mut this.select_state,
                                &mut this.shortcut_edit,
                                &this.settings_scroll,
                                &this.settings_smooth_scroll,
                            );
                            if had_search && !switched {
                                this.reset_settings_scroll();
                            }
                            cx.notify();
                        })),
                        on_search_mouse_down: Box::new(cx.listener(
                            |this, event: &gpui::MouseDownEvent, window, cx| {
                                this.address_focused = false;
                                this.address_dragging = false;
                                this.select_state.dismiss();
                                if matches!(this.shortcut_edit, ShortcutEditState::Recording { .. })
                                {
                                    this.shortcut_edit = ShortcutEditState::Idle;
                                }
                                this.focus_handle.focus(window, cx);
                                this.settings_search_caret_active_at = Instant::now();
                                if !this.settings_search_focused {
                                    this.settings_search_focused = true;
                                    this.settings_search_dragging = false;
                                    this.settings_search_input.select_all();
                                } else {
                                    let idx = this
                                        .settings_search_index_for_x(f32::from(event.position.x));
                                    if event.click_count >= 3 {
                                        this.settings_search_input.select_all();
                                        this.settings_search_dragging = false;
                                    } else if event.click_count == 2 {
                                        this.settings_search_input.select_word_at(idx);
                                        this.settings_search_dragging = false;
                                    } else {
                                        this.settings_search_input
                                            .set_cursor(idx, event.modifiers.shift);
                                        this.settings_search_dragging = true;
                                    }
                                }
                                cx.stop_propagation();
                                cx.notify();
                            },
                        )),
                        on_clear_search: Box::new(cx.listener(|this, _, window, cx| {
                            this.settings_search_input.set_text("");
                            this.settings_search_focused = true;
                            this.settings_search_dragging = false;
                            this.settings_search_caret_active_at = Instant::now();
                            this.select_state.dismiss();
                            this.shortcut_edit = ShortcutEditState::Idle;
                            this.reset_settings_scroll();
                            this.focus_handle.focus(window, cx);
                            cx.notify();
                        })),
                        on_toggle_language_select: Box::new(cx.listener(|this, _, window, cx| {
                            this.address_focused = false;
                            this.address_dragging = false;
                            this.settings_search_focused = false;
                            this.settings_search_dragging = false;
                            this.shortcut_edit = ShortcutEditState::Idle;
                            this.focus_handle.focus(window, cx);
                            this.select_state.toggle("setting-language-select");
                            cx.notify();
                        })),
                        on_dismiss_language_select: Box::new(cx.listener(|this, _, _, cx| {
                            if this.select_state.dismiss() {
                                cx.notify();
                            }
                        })),
                        on_select_language: Rc::new(cx.listener(|this, &lang, window, cx| {
                            this.select_state.dismiss();
                            this.set_language(lang, window, cx);
                            cx.notify();
                        })),
                        on_toggle_animations: Box::new(cx.listener(|this, _, _, cx| {
                            this.set_animations(!this.settings.animations, cx);
                        })),
                        on_toggle_system_window_frame: Box::new(cx.listener(|this, _, _, cx| {
                            this.set_system_window_frame(!this.settings.system_window_frame, cx);
                        })),
                        on_toggle_restore_tabs: Box::new(cx.listener(|this, _, _, cx| {
                            this.set_restore_previous_tabs(
                                !this.settings.restore_previous_tabs,
                                cx,
                            );
                        })),
                        on_toggle_history_retention_select: Box::new(cx.listener(
                            |this, _, window, cx| {
                                this.address_focused = false;
                                this.address_dragging = false;
                                this.settings_search_focused = false;
                                this.settings_search_dragging = false;
                                this.shortcut_edit = ShortcutEditState::Idle;
                                this.focus_handle.focus(window, cx);
                                this.select_state.toggle("setting-history-retention-select");
                                cx.notify();
                            },
                        )),
                        on_dismiss_history_retention_select: Box::new(cx.listener(
                            |this, _, _, cx| {
                                if this.select_state.dismiss() {
                                    cx.notify();
                                }
                            },
                        )),
                        on_select_history_retention: Rc::new(cx.listener(
                            |this, &retention, window, cx| {
                                this.select_state.dismiss();
                                this.request_set_history_retention(retention, window, cx);
                                cx.notify();
                            },
                        )),
                        on_toggle_auto_hide: Box::new(cx.listener(|this, _, _, cx| {
                            this.set_auto_hide_tabs(!this.settings.auto_hide_tabs, cx);
                        })),
                        on_toggle_auto_load_unloaded: Box::new(cx.listener(|this, _, _, cx| {
                            this.set_auto_load_unloaded_tabs(
                                !this.settings.auto_load_unloaded_tabs,
                                cx,
                            );
                        })),
                        on_change_tab_min_width: Rc::new(cx.listener(
                            |this, event: &SliderChangeEvent, _window, cx| {
                                this.set_tab_min_width(event.value, event.is_dragging, cx);
                            },
                        )),
                        on_change_tab_max_width: Rc::new(cx.listener(
                            |this, event: &SliderChangeEvent, _window, cx| {
                                this.set_tab_max_width(event.value, event.is_dragging, cx);
                            },
                        )),
                        on_start_record_shortcut: Rc::new(cx.listener(
                            |this, &(action, replace_index), window, cx| {
                                this.address_focused = false;
                                this.address_dragging = false;
                                this.settings_search_focused = false;
                                this.settings_search_dragging = false;
                                this.select_state.dismiss();
                                this.shortcut_edit = ShortcutEditState::Recording {
                                    action,
                                    replace_index,
                                };
                                this.focus_handle.focus(window, cx);
                                let _ = this.engine.focus_host();
                                cx.notify();
                            },
                        )),
                        on_remove_shortcut: Rc::new(cx.listener(
                            |this, &(action, index), _window, cx| {
                                this.shortcut_edit = ShortcutEditState::Idle;
                                if this.settings.shortcuts.remove_shortcut_at(action, index) {
                                    this.persist_and_sync_shortcuts(cx);
                                } else {
                                    cx.notify();
                                }
                            },
                        )),
                        on_reset_shortcut_action: Rc::new(cx.listener(
                            |this, &action, _window, cx| {
                                match this.settings.shortcuts.reset_action(action, false) {
                                    Ok(()) => {
                                        this.shortcut_edit = ShortcutEditState::Idle;
                                        this.persist_and_sync_shortcuts(cx);
                                    }
                                    Err((conflicting_shortcut, conflicting_action)) => {
                                        this.shortcut_edit = ShortcutEditState::Conflict {
                                            action,
                                            conflicting_action,
                                            pending: PendingShortcutOp::ResetAction {
                                                conflicting_shortcut,
                                            },
                                        };
                                        cx.notify();
                                    }
                                }
                            },
                        )),
                        on_reset_all_shortcuts: Box::new(cx.listener(|this, _, _, cx| {
                            this.shortcut_edit = ShortcutEditState::Idle;
                            this.settings.shortcuts.reset_all();
                            this.persist_and_sync_shortcuts(cx);
                        })),
                        on_confirm_shortcut_conflict: Box::new(cx.listener(|this, _, _, cx| {
                            if confirm_pending_shortcut_conflict(
                                &mut this.shortcut_edit,
                                &mut this.settings.shortcuts,
                            ) {
                                this.persist_and_sync_shortcuts(cx);
                            } else {
                                cx.notify();
                            }
                        })),
                        on_cancel_shortcut_edit: Box::new(cx.listener(|this, _, _, cx| {
                            if this.shortcut_edit != ShortcutEditState::Idle {
                                this.shortcut_edit = ShortcutEditState::Idle;
                                cx.notify();
                            }
                        })),
                        on_toggle_numbered_shortcuts: Box::new(cx.listener(|this, _, _, cx| {
                            this.numbered_shortcuts_expanded = !this.numbered_shortcuts_expanded;
                            cx.notify();
                        })),
                        on_restart_app: Box::new(cx.listener(|this, _, window, cx| {
                            this.restart_app(window, cx);
                        })),
                        on_open_settings_file: Box::new(cx.listener(|this, _, _, cx| {
                            this.reveal_settings_file(cx);
                        })),
                    };
                    container
                        .child(page_overlay.child(render_settings_page(page_data, page_actions)))
                }
                InternalPage::About => {
                    let profile_dir = resolve_profile_dir_path(
                        &self.config.theme_path,
                        &self.config.settings_path,
                    )
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                    let engine_info = self.engine.build_info();
                    let about_data = AboutPageData {
                        palette,
                        language: self.settings.language,
                        scroll_handle: self.about_scroll.clone(),
                        smooth_scroll: self.about_smooth_scroll.clone(),
                        overlay_scrollbars: self.prefers_overlay_scrollbars,
                        app_name: APP_NAME.to_string(),
                        version: self.config.app_version.clone(),
                        author_label: APP_AUTHOR_LABEL.to_string(),
                        engine_display: engine_info.display_name,
                        profile_dir,
                    };
                    let about_actions = AboutPageActions {
                        on_open_author_url: Box::new(cx.listener(|this, _, _, cx| {
                            this.open_new_tab(APP_AUTHOR_URL.to_string(), cx);
                        })),
                        on_open_profile_dir: Box::new(cx.listener(|this, _, _, cx| {
                            this.open_profile_directory(cx);
                        })),
                        on_open_credits: Box::new(cx.listener(|this, _, _, cx| {
                            this.open_internal_tab(InternalPage::Credits, cx);
                        })),
                    };
                    container
                        .child(page_overlay.child(render_about_page(about_data, about_actions)))
                }
                InternalPage::Credits => {
                    let engine_info = self.engine.build_info();
                    let credits_data = CreditsPageData {
                        palette,
                        language: self.settings.language,
                        scroll_handle: self.credits_scroll.clone(),
                        smooth_scroll: self.credits_smooth_scroll.clone(),
                        overlay_scrollbars: self.prefers_overlay_scrollbars,
                        engine_display: engine_info.display_name,
                        engine_source_label: engine_info.source_label,
                        engine_source_url: engine_info.source_url,
                        has_live_cef_pages: backend_name == "cef",
                        expanded_ids: self.credits_expanded.clone(),
                    };
                    let credits_actions = CreditsPageActions {
                        on_open_url: Rc::new(cx.listener(|this, url: &str, _, cx| {
                            this.open_new_tab(url.to_string(), cx);
                        })),
                        on_toggle_section: Rc::new(cx.listener(|this, section_id: &str, _, cx| {
                            if !this.credits_expanded.remove(section_id) {
                                this.credits_expanded.insert(section_id.to_string());
                            }
                            cx.notify();
                        })),
                    };
                    container.child(
                        page_overlay.child(render_credits_page(credits_data, credits_actions)),
                    )
                }
            };
        } else if let Some(unloaded_tab) = active_unloaded_web {
            let palette = UiPalette::from_stylesheet(&self.stylesheet);
            let target_id = unloaded_tab.id;
            let page_overlay = div().absolute().inset_0().on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.address_focused {
                        this.address_focused = false;
                        this.address_dragging = false;
                        cx.notify();
                    }
                }),
            );
            let placeholder_data = UnloadedTabPageData {
                tab_id: target_id,
                palette,
                language: self.settings.language,
                title: unloaded_tab.title,
                url: unloaded_tab.url,
                favicon: self.tab_favicons.get(&target_id).cloned(),
            };
            let on_load = Box::new(cx.listener(move |this, _, _, cx| {
                this.reload_or_load_tab(target_id, cx);
            }));
            container = container
                .child(page_overlay.child(render_unloaded_tab_page(placeholder_data, on_load)));
        } else if backend_name == "stub" {
            let url = self
                .state
                .active_tab()
                .map(|t| t.url.clone())
                .unwrap_or_default();
            let hint = self.settings.language.strings().stub_viewport_hint;
            let msg = format!("StubEngine viewport — {url}\n{hint}");
            container = container.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(SharedString::from(msg)),
            );
        }

        container
    }
}

impl Render for VetraWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        if self.pending_close_window {
            self.pending_close_window = false;
            self.confirmed_single_window_close = true;
            self.close_current_window(true, cx);
        }
        if self.pending_focus_address_bar {
            self.pending_focus_address_bar = false;
            self.focus_address_bar(window, cx);
        }
        self.reconcile_content_fullscreen_with_active_tab();
        self.sync_window_fullscreen(window, cx);
        self.sync_window_title(window);
        if self.window_hwnd.load(Ordering::Relaxed) == 0 {
            let hwnd = raw_window_hwnd_usize(window);
            if hwnd != 0 {
                self.window_hwnd.store(hwnd, Ordering::Relaxed);
            }
        }
        self.window_scale_bits
            .store(window.scale_factor().to_bits(), Ordering::Relaxed);

        let root_style = self.stylesheet.resolve(Some("root"), &[]);
        let mut root = apply_style(div(), &root_style)
            .size_full()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_move(cx.listener(Self::handle_mouse_move))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.address_dragging = false;
                    this.settings_search_dragging = false;
                    this.history_search_dragging = false;
                    this.nav_press_state = None;
                    *this.nav_hold_task.borrow_mut() = None;
                    *this.tab_scroll_hold_task.borrow_mut() = None;
                    if let Some(drag) = this.window_controls_drag.take() {
                        if drag.initial_side != this.settings.window_controls_side {
                            if let Err(err) =
                                this.settings.save_to_file(&this.config.settings_path)
                            {
                                warn!(%err, path = %this.config.settings_path.display(), "Failed to save settings");
                            }
                            if let Some(bar) = this.customize_toolbar_bar_window {
                                let is_default = is_toolbar_layout_default(&this.settings);
                                let _ = bar.update(cx, |view, _win, cx| {
                                    view.set_is_default_order(is_default, cx);
                                });
                            }
                        }
                        cx.notify();
                    }
                    if let Some(drag) = this.chrome_bar_drag.take() {
                        if drag.dirty {
                            if let Err(err) =
                                this.settings.save_to_file(&this.config.settings_path)
                            {
                                warn!(%err, path = %this.config.settings_path.display(), "Failed to save settings");
                            }
                            if let Some(bar) = this.customize_toolbar_bar_window {
                                let is_default = is_toolbar_layout_default(&this.settings);
                                let _ = bar.update(cx, |view, _win, cx| {
                                    view.set_is_default_order(is_default, cx);
                                });
                            }
                        }
                        cx.notify();
                    }
                    this.finish_toolbar_drag(cx);
                }),
            )
            .on_mouse_up(
                gpui::MouseButton::Middle,
                cx.listener(|this, _, _, _| {
                    this.middle_pressed_tab = None;
                }),
            )
            .on_mouse_up(
                gpui::MouseButton::Right,
                cx.listener(|this, _, _, _| {
                    this.right_pressed_tab = None;
                    this.right_pressed_nav = None;
                    this.right_pressed_toolbar = false;
                }),
            );
        let visual_fullscreen = self.visual_fullscreen();
        if visual_fullscreen
            && self.active_web_tab_id().is_some()
            && self.engine.backend_name() != "stub"
        {
            root = root.bg(gpui::black());
        }

        let now = Instant::now();
        let reduce_motion = cx.reduce_motion();
        let scale_factor = window.scale_factor();
        let viewport_width_px = f32::from(window.viewport_size().width);
        self.opening_tabs.retain(|_, opened_at| {
            if reduce_motion {
                return false;
            }
            let started = *opened_at.get_or_insert(now);
            now.saturating_duration_since(started) < TAB_OPEN_ANIM_DURATION
        });
        self.closing_tabs
            .retain(|v| !v.ghost.is_finished(now, reduce_motion));
        self.toolbar_fade_ghosts
            .retain(|g| !g.is_finished(now, reduce_motion));
        self.toolbar_item_fade_in.retain(|_, &mut started| {
            !reduce_motion && now.saturating_duration_since(started) < TOOLBAR_CROSSFADE_DURATION
        });
        self.tab_bar_slide
            .set_target(self.state.is_panel_visible("tab-bar"), now, reduce_motion);
        let (tab_bar_phase, tab_bar_settled) = self.tab_bar_slide.step(now, reduce_motion);
        let (chrome_reveal_phase, chrome_reveal_settled) =
            fullscreen_chrome_reveal_phase(self.chrome_reveal_started_at, now, reduce_motion);
        if chrome_reveal_settled {
            self.chrome_reveal_started_at = None;
        }
        let toolbar_dt = self
            .toolbar_slide_last_step
            .map(|prev| now.saturating_duration_since(prev).as_secs_f32())
            .unwrap_or(1.0 / 60.0);
        let mut toolbar_slides_settled = true;
        for state in self.toolbar_slide_offsets.values_mut() {
            if !state.step(toolbar_dt, reduce_motion) {
                toolbar_slides_settled = false;
            }
        }
        self.toolbar_slide_last_step = if toolbar_slides_settled {
            None
        } else {
            Some(now)
        };
        let tab_slide_dt = self
            .tab_slide_last_step
            .map(|prev| now.saturating_duration_since(prev).as_secs_f32())
            .unwrap_or(1.0 / 60.0);
        let mut tab_slides_settled = true;
        for state in self.tab_slide_offsets.values_mut() {
            if !state.step(tab_slide_dt, reduce_motion) {
                tab_slides_settled = false;
            }
        }
        self.tab_slide_last_step = if tab_slides_settled { None } else { Some(now) };
        if !self.opening_tabs.is_empty()
            || !self.closing_tabs.is_empty()
            || !tab_bar_settled
            || !chrome_reveal_settled
            || !toolbar_slides_settled
            || !tab_slides_settled
            || !self.toolbar_fade_ghosts.is_empty()
            || !self.toolbar_item_fade_in.is_empty()
            || (self.customize_toolbar_active && !reduce_motion)
        {
            window.request_animation_frame();
        }

        if !visual_fullscreen {
            let chrome_style = self.stylesheet.resolve(Some("chrome"), &[]);
            let tab_bar_visible = self.state.is_panel_visible("tab-bar");

            // Respect user-chosen panel order (settings.tab_bar_above_url_bar) with CSS fallback.
            let tab_bar_rendered = self.tab_bar_slide.should_render_panel();
            let (default_tab_order, default_url_order) = if self.settings.tab_bar_above_url_bar {
                (1, 2)
            } else {
                (2, 1)
            };
            let tab_bar_order = default_tab_order;
            let url_bar_visible = self.state.is_panel_visible("url-bar");
            let url_bar_order = default_url_order;
            let frameless = !self.startup_system_window_frame;
            let tab_bar_is_top =
                tab_bar_rendered && (!url_bar_visible || tab_bar_order <= url_bar_order);
            let controls_on_tab_bar = frameless && tab_bar_is_top;
            let controls_on_url_bar = frameless && !tab_bar_is_top && url_bar_visible;
            let active_controls_side = if frameless {
                Some(self.settings.window_controls_side)
            } else {
                None
            };
            let tab_bar_controls_side = if controls_on_tab_bar {
                active_controls_side
            } else {
                None
            };
            let url_bar_controls_side = if controls_on_url_bar {
                active_controls_side
            } else {
                None
            };

            let tab_strip_in_tab_bar = self.settings.tab_bar_items.contains(&ToolbarItem::TabStrip);
            let tab_strip_in_url_bar = self.settings.url_bar_items.contains(&ToolbarItem::TabStrip);
            let tab_strip_controls_side = if tab_strip_in_tab_bar {
                tab_bar_controls_side
            } else if tab_strip_in_url_bar {
                url_bar_controls_side
            } else {
                None
            };
            let built_tab_strip = if (tab_bar_rendered && tab_strip_in_tab_bar)
                || (url_bar_visible && tab_strip_in_url_bar)
            {
                Some(self.render_tab_strip_widget(
                    viewport_width_px,
                    scale_factor,
                    now,
                    reduce_motion,
                    tab_strip_controls_side,
                    window,
                    cx,
                ))
            } else {
                None
            };
            let (tab_bar_strip, url_bar_strip) = if tab_strip_in_tab_bar {
                (built_tab_strip, None)
            } else {
                (None, built_tab_strip)
            };

            let mut chrome_panels: Vec<(i32, AnyElement)> = Vec::new();
            for key in self
                .global_panel_keys(ChromePanel::TabBar)
                .into_iter()
                .chain(self.global_panel_keys(ChromePanel::UrlBar))
            {
                self.toolbar_item_bounds
                    .entry(key)
                    .or_insert_with(|| Rc::new(RefCell::new(None)));
            }
            if tab_bar_rendered {
                let tab_bar_el = self.render_chrome_panel(
                    ChromePanel::TabBar,
                    tab_bar_strip,
                    tab_bar_controls_side,
                    tab_bar_settled,
                    now,
                    reduce_motion,
                    cx,
                );
                let panel_el: AnyElement = if tab_bar_settled {
                    tab_bar_el.into_any_element()
                } else {
                    let bar_h = self.measured_tab_bar_height.get();
                    div()
                        .w_full()
                        .h(px((bar_h * tab_bar_phase).max(0.0)))
                        .overflow_hidden()
                        .opacity(tab_bar_phase)
                        .child(
                            div()
                                .w_full()
                                .mt(px(-bar_h * (1.0 - tab_bar_phase)))
                                .child(tab_bar_el),
                        )
                        .into_any_element()
                };
                chrome_panels.push((tab_bar_order, panel_el));
            }
            if url_bar_visible {
                chrome_panels.push((
                    url_bar_order,
                    self.render_chrome_panel(
                        ChromePanel::UrlBar,
                        url_bar_strip,
                        url_bar_controls_side,
                        tab_bar_settled,
                        now,
                        reduce_motion,
                        cx,
                    )
                    .into_any_element(),
                ));
            }
            chrome_panels.sort_by_key(|(order, _)| *order);

            let expanded_bottom_slot = self.expanded_chrome_bottom_y.clone();
            let chrome_bounds_probe = canvas(
                move |bounds, _window, _cx| {
                    if tab_bar_visible && tab_bar_settled && chrome_reveal_settled {
                        let bottom = f32::from(bounds.origin.y + bounds.size.height);
                        if bottom > 0.0 {
                            *expanded_bottom_slot.borrow_mut() = bottom;
                        }
                    }
                },
                |_bounds, (), _window, _cx| {},
            )
            .absolute()
            .inset_0();

            let chrome_controls_side = if frameless {
                Some(self.settings.window_controls_side)
            } else {
                None
            };
            let chrome_controls_h = if controls_on_tab_bar {
                if tab_bar_settled {
                    self.measured_tab_bar_height.get()
                } else {
                    self.measured_url_bar_height.get()
                        + (self.measured_tab_bar_height.get() - self.measured_url_bar_height.get())
                            * tab_bar_phase
                }
            } else {
                self.measured_url_bar_height.get()
            }
            .max(24.0);
            let mut chrome = apply_style(div(), &chrome_style)
                .relative()
                .when(
                    !self.customize_toolbar_active && frameless && !visual_fullscreen,
                    |el| {
                        el.on_mouse_down(
                            gpui::MouseButton::Left,
                            cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                                if let Some(side) = chrome_controls_side {
                                    let vp_w = f32::from(window.viewport_size().width);
                                    if window_controls_rect_contains_point(
                                        f32::from(event.position.x),
                                        f32::from(event.position.y),
                                        vp_w,
                                        chrome_controls_h,
                                        side,
                                    ) {
                                        // Leave event propagating so gpui passes WM_NCLBUTTONDOWN to DefWindowProcW.
                                        return;
                                    }
                                }
                                if event.click_count == 2 {
                                    window.zoom_window();
                                } else {
                                    request_system_window_move(
                                        this.window_hwnd.load(Ordering::Relaxed),
                                        window,
                                    );
                                }
                                cx.stop_propagation();
                            }),
                        )
                    },
                )
                .child(chrome_bounds_probe);
            for (_, panel) in chrome_panels {
                chrome = chrome.child(panel);
            }
            if url_bar_visible {
                self.sync_customize_toolbar_bar_window(window, cx);
            } else if self.customize_toolbar_bar_window.is_some()
                || self.customize_toolbar_bar_opening
            {
                self.close_customize_toolbar_bar(cx);
            }
            if frameless {
                let tab_h = self.measured_tab_bar_height.get();
                let url_h = self.measured_url_bar_height.get();
                let controls_h = if controls_on_tab_bar {
                    if tab_bar_settled {
                        tab_h
                    } else {
                        url_h + (tab_h - url_h) * tab_bar_phase
                    }
                } else {
                    url_h
                };
                let side = self.settings.window_controls_side;
                #[cfg(target_os = "windows")]
                {
                    let sf = window.scale_factor();
                    update_window_controls_hit_rect(
                        !visual_fullscreen && !self.customize_toolbar_active,
                        controls_h.max(24.0) * sf,
                        WINDOW_CONTROL_BTN_WIDTH_PX * sf,
                        side == WindowControlsSide::Left,
                    );
                }
                let controls_pulse = if self.customize_toolbar_active {
                    let elapsed = self
                        .customize_toolbar_started_at
                        .map(|start| now.saturating_duration_since(start).as_secs_f32())
                        .unwrap_or(0.0);
                    toolbar_customize_pulse(elapsed, reduce_motion)
                } else {
                    0.5
                };
                let mut controls_anchor = div().absolute().top_0();
                controls_anchor = match side {
                    WindowControlsSide::Right => controls_anchor.right_0(),
                    WindowControlsSide::Left => controls_anchor.left_0(),
                };
                chrome = chrome.child(controls_anchor.child(self.render_window_controls(
                    controls_h,
                    side,
                    self.customize_toolbar_active,
                    controls_pulse,
                    window,
                    cx,
                )));
            } else {
                #[cfg(target_os = "windows")]
                update_window_controls_hit_rect(false, 0.0, 0.0, false);
            }
            if !self.toolbar_fade_ghosts.is_empty() {
                let ghost_color = UiPalette::from_stylesheet(&self.stylesheet).text_strong;
                for ghost in &self.toolbar_fade_ghosts {
                    let opacity = ghost.opacity(now, reduce_motion);
                    if opacity <= 0.005 {
                        continue;
                    }
                    chrome = chrome.child(
                        div()
                            .absolute()
                            .left(px(ghost.x))
                            .top(px(ghost.y))
                            .w(px(ghost.w))
                            .h(px(ghost.h))
                            .flex()
                            .items_center()
                            .justify_center()
                            .opacity(opacity)
                            .text_color(ghost_color)
                            .child(VectorIcon::new(toolbar_item_icon(ghost.item)).size(14.0)),
                    );
                }
            }
            if self.tab_drag.is_some_and(|d| d.dragging) {
                chrome = chrome.child(
                    div()
                        .id("chrome-tab-drag-shield")
                        .absolute()
                        .inset_0()
                        .occlude()
                        .cursor_grabbing(),
                );
            }
            if chrome_reveal_settled {
                root = root.child(chrome);
            } else {
                let est_chrome_h = if tab_bar_visible {
                    *self.expanded_chrome_bottom_y.borrow()
                } else {
                    (*self.expanded_chrome_bottom_y.borrow() - self.measured_tab_bar_height.get())
                        .max(36.0)
                };
                let slide_offset = (est_chrome_h * (1.0 - chrome_reveal_phase)).max(0.0);
                root = root.child(
                    div().w_full().flex_shrink_0().overflow_hidden().child(
                        chrome
                            .mt(px(-slide_offset))
                            .mb(px(slide_offset))
                            .opacity(chrome_reveal_phase),
                    ),
                );
            }
            if !self.tab_scroll_buttons.borrow().is_settled() {
                window.request_animation_frame();
            }
        }

        root.child(self.render_viewport_slot(cx))
    }
}

impl Drop for VetraWindow {
    fn drop(&mut self) {
        if self.settings_slider_dragging {
            self.settings_slider_dragging = false;
            let _ = self.settings.save_to_file(&self.config.settings_path);
        }
        self.sync_session_persistence(Instant::now(), true);
        let _ = self.sync_history_persistence(Instant::now(), true);
    }
}

fn style_border_widths(decl: &vetra_core::style::StyleDeclaration) -> (f32, f32, f32, f32) {
    let base = decl.border.map(|b| b.width.max(0.0)).unwrap_or(0.0);
    let top = decl.border_top.map(|b| b.width.max(0.0)).unwrap_or(base);
    let right = decl.border_right.map(|b| b.width.max(0.0)).unwrap_or(base);
    let bottom = decl.border_bottom.map(|b| b.width.max(0.0)).unwrap_or(base);
    let left = decl.border_left.map(|b| b.width.max(0.0)).unwrap_or(base);
    (top, right, bottom, left)
}

fn customize_outline_overlay(
    border_insets: (f32, f32, f32, f32),
    radius_px: f32,
    border_color: Hsla,
    dashed: bool,
    fill: Option<Hsla>,
) -> gpui::Div {
    let (bt, br, bb, bl) = border_insets;
    div()
        .absolute()
        .top(px(-bt))
        .right(px(-br))
        .bottom(px(-bb))
        .left(px(-bl))
        .rounded(px(radius_px.max(0.0)))
        .border_1()
        .when(dashed, |el| el.border_dashed())
        .border_color(border_color)
        .when_some(fill, |el, bg| el.bg(bg))
}

fn style_horizontal_pad_and_border(decl: &vetra_core::style::StyleDeclaration) -> f32 {
    let pad_x = decl
        .padding
        .map(|p| p.left.max(0.0) + p.right.max(0.0))
        .unwrap_or(0.0);
    let border_l = decl
        .border_left
        .or(decl.border)
        .map(|b| b.width.max(0.0))
        .unwrap_or(0.0);
    let border_r = decl
        .border_right
        .or(decl.border)
        .map(|b| b.width.max(0.0))
        .unwrap_or(0.0);
    pad_x + border_l + border_r
}

fn style_horizontal_pad_and_max_border(style: &ResolvedInteractiveStyle) -> f32 {
    let base_pad_border = style_horizontal_pad_and_border(&style.base);
    if let Some(hover_b) = style.hover.border {
        let pad_x = style
            .base
            .padding
            .map(|p| p.left.max(0.0) + p.right.max(0.0))
            .unwrap_or(0.0);
        base_pad_border.max(pad_x + 2.0 * hover_b.width.max(0.0))
    } else {
        base_pad_border
    }
}

fn resolve_theme_min_tab_width_px(stylesheet: &StyleSheet) -> u16 {
    let variants: [&[&str]; 4] = [
        &["tab"],
        &["tab", "active"],
        &["tab", "unloaded"],
        &["tab", "unloaded", "active"],
    ];
    let mut required_px = vetra_core::TAB_MIN_WIDTH_LOWER_PX as f32;
    for classes in variants {
        let resolved = resolve_interactive_style(stylesheet, None, classes);
        let pad_border_x = style_horizontal_pad_and_max_border(&resolved);
        let gap_px = resolved
            .base
            .gap
            .unwrap_or(DEFAULT_TAB_INNER_GAP_PX)
            .max(0.0);
        let mut state_min =
            pad_border_x + TAB_FAVICON_SIZE_PX + gap_px + TAB_CONTROL_INNER_HEIGHT_PX;
        if let Some(vetra_core::style::Length::Px(css_min_w)) = resolved.base.min_width
            && css_min_w > 0.0
        {
            state_min = state_min.max(css_min_w);
        }
        required_px = required_px.max(state_min);
    }
    (required_px.ceil() as u16).clamp(
        vetra_core::TAB_MIN_WIDTH_LOWER_PX,
        vetra_core::TAB_MAX_WIDTH_UPPER_PX,
    )
}

fn style_horizontal_margin(decl: &vetra_core::style::StyleDeclaration) -> f32 {
    decl.margin.map(|m| m.left + m.right).unwrap_or(0.0)
}

fn style_horizontal_outer_insets(decl: &vetra_core::style::StyleDeclaration) -> f32 {
    style_horizontal_pad_and_border(decl) + style_horizontal_margin(decl)
}

fn gpui_round_half_toward_zero(value: f32) -> f32 {
    (value.abs() - 0.5).ceil().copysign(value)
}

fn sanitize_scale_factor(scale_factor: f32) -> f32 {
    if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    }
}

fn gpui_round_to_device_px(logical: f32, scale_factor: f32) -> f32 {
    gpui_round_half_toward_zero(logical * sanitize_scale_factor(scale_factor))
}

fn snap_to_device_px(logical: f32, scale_factor: f32) -> f32 {
    let sf = sanitize_scale_factor(scale_factor);
    gpui_round_half_toward_zero(logical * sf) / sf
}

fn snap_stroke_to_device_px(logical: f32, scale_factor: f32) -> f32 {
    if logical <= 0.0 {
        0.0
    } else {
        let sf = sanitize_scale_factor(scale_factor);
        gpui_round_half_toward_zero(logical * sf).max(1.0) / sf
    }
}

fn estimate_snapped_control_outer_width(
    decl: &vetra_core::style::StyleDeclaration,
    inner_width_px: f32,
    scale_factor: f32,
) -> f32 {
    let box_w = match decl.width {
        Some(vetra_core::style::Length::Px(w)) if w > 0.0 => snap_to_device_px(w, scale_factor),
        _ => {
            let pad_x = decl
                .padding
                .map(|p| {
                    snap_to_device_px(p.left.max(0.0), scale_factor)
                        + snap_to_device_px(p.right.max(0.0), scale_factor)
                })
                .unwrap_or(0.0);
            let border_l = decl
                .border_left
                .or(decl.border)
                .map(|b| snap_stroke_to_device_px(b.width.max(0.0), scale_factor))
                .unwrap_or(0.0);
            let border_r = decl
                .border_right
                .or(decl.border)
                .map(|b| snap_stroke_to_device_px(b.width.max(0.0), scale_factor))
                .unwrap_or(0.0);
            snap_to_device_px(inner_width_px, scale_factor) + pad_x + border_l + border_r
        }
    };
    let margin_x = decl
        .margin
        .map(|m| snap_to_device_px(m.left, scale_factor) + snap_to_device_px(m.right, scale_factor))
        .unwrap_or(0.0);
    box_w + margin_x
}

fn resolve_tab_bar_fade_color(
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
                    .map(|s| crate::style_bridge::to_hsla(s.color))
                    .unwrap_or(first);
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

#[derive(Debug, Clone, Copy, PartialEq)]
struct TabBarLayout {
    base_tab_width_px: f32,
    extra_device_px_tabs: usize,
    scale_factor: f32,
    snapped_gap_px: f32,
    is_overflowing: bool,
    is_scrollable: bool,
    wants_scroll_buttons: bool,
    show_scroll_buttons: bool,
    arrow_button_clip_width_px: f32,
    arrow_button_neg_margin_px: f32,
    arrow_slot_width_px: f32,
    strip_viewport_width_px: f32,
    settled_strip_viewport_width_px: f32,
    strip_content_width_px: f32,
    max_scroll_px: f32,
    settled_max_scroll_px: f32,
}

impl TabBarLayout {
    fn tab_width_plus_one_dp(&self) -> f32 {
        let sf = sanitize_scale_factor(self.scale_factor);
        (gpui_round_to_device_px(self.base_tab_width_px, sf) + 1.0) / sf
    }

    #[cfg(test)]
    fn tab_width_for_index(&self, idx: usize) -> f32 {
        if idx < self.extra_device_px_tabs {
            self.tab_width_plus_one_dp()
        } else {
            self.base_tab_width_px
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct TabBarLayoutInput<'a> {
    bar_inner_width_px: f32,
    scale_factor: f32,
    live_tab_factors: &'a [f32],
    closing_ghosts_width_px: f32,
    min_tab_width_px: f32,
    max_tab_width_px: f32,
    gap_px: f32,
    new_tab_btn_width_px: f32,
    scroll_btn_width_px: f32,
    arrows_phase: Option<f32>,
}

fn compute_tab_bar_layout(input: TabBarLayoutInput<'_>) -> TabBarLayout {
    let sf = sanitize_scale_factor(input.scale_factor);
    let gap_dp = gpui_round_to_device_px(input.gap_px.max(0.0), sf).max(0.0);
    let snapped_gap_px = gap_dp / sf;
    let min_w_dp = (input.min_tab_width_px.max(24.0) * sf - 1e-4)
        .ceil()
        .max(1.0);
    let min_w = min_w_dp / sf;
    let max_w_dp = gpui_round_to_device_px(input.max_tab_width_px, sf).max(min_w_dp);
    let max_w = max_w_dp / sf;

    let bar_dp = (input.bar_inner_width_px.max(0.0) * sf + 1e-4)
        .floor()
        .max(0.0);
    let new_tab_dp = gpui_round_to_device_px(input.new_tab_btn_width_px.max(0.0), sf).max(0.0);
    let scroll_btn_dp = gpui_round_to_device_px(input.scroll_btn_width_px.max(0.0), sf).max(0.0);
    let avail_without_arrows_dp = (bar_dp - new_tab_dp - gap_dp).max(0.0);
    let n = input.live_tab_factors.len();

    if n == 0 {
        return TabBarLayout {
            base_tab_width_px: max_w,
            extra_device_px_tabs: 0,
            scale_factor: sf,
            snapped_gap_px,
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

    let n_eff: f32 = input
        .live_tab_factors
        .iter()
        .map(|f| f.clamp(0.0, 1.0))
        .sum();
    let opening_gap_discount_dp: f32 = if n > 1 {
        input
            .live_tab_factors
            .iter()
            .map(|f| (1.0 - f.clamp(0.0, 1.0)) * gap_dp)
            .sum()
    } else {
        0.0
    };
    let settled_live_gaps_dp = (n.saturating_sub(1) as f32) * gap_dp;
    let live_gaps_dp = (settled_live_gaps_dp - opening_gap_discount_dp).max(0.0);
    let closing_dp = gpui_round_to_device_px(input.closing_ghosts_width_px.max(0.0), sf).max(0.0);
    let all_tabs_settled = closing_dp <= 0.5 && input.live_tab_factors.iter().all(|&f| f >= 0.999);

    let min_live_content_dp = n_eff * min_w_dp + live_gaps_dp + closing_dp;
    let min_settled_content_dp = (n as f32) * min_w_dp + settled_live_gaps_dp;
    let is_overflowing = min_live_content_dp > avail_without_arrows_dp + 0.5
        || min_settled_content_dp > avail_without_arrows_dp + 0.5;

    let full_arrow_slot_dp = scroll_btn_dp + gap_dp;
    let wants_scroll_buttons =
        is_overflowing && avail_without_arrows_dp >= 2.0 * full_arrow_slot_dp + min_w_dp;
    let phase = input
        .arrows_phase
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

    if !is_overflowing && min_live_content_dp <= avail_for_strip_dp + 0.5 {
        if all_tabs_settled || input.live_tab_factors.iter().all(|&f| f >= 0.999) {
            let avail_tabs_i32 =
                (avail_for_strip_dp - settled_live_gaps_dp - closing_dp).max(0.0) as i32;
            let n_i32 = n as i32;
            let min_i32 = min_w_dp as i32;
            let max_i32 = max_w_dp as i32;
            let (base_i32, extra_device_px_tabs) = if n_i32 * max_i32 <= avail_tabs_i32 {
                (max_i32, 0)
            } else {
                let base = (avail_tabs_i32 / n_i32).clamp(min_i32, max_i32);
                let rem = (avail_tabs_i32 - n_i32 * base).clamp(0, n_i32 - 1) as usize;
                (base, if base < max_i32 { rem } else { 0 })
            };
            let content_dp = (n * (base_i32 as usize) + extra_device_px_tabs) as f32
                + settled_live_gaps_dp
                + closing_dp;
            let viewport_dp = content_dp.min(avail_for_strip_dp);
            TabBarLayout {
                base_tab_width_px: (base_i32 as f32) / sf,
                extra_device_px_tabs,
                scale_factor: sf,
                snapped_gap_px,
                is_overflowing: false,
                is_scrollable: false,
                wants_scroll_buttons,
                show_scroll_buttons,
                arrow_button_clip_width_px: arrow_clip_dp / sf,
                arrow_button_neg_margin_px: arrow_neg_margin_dp / sf,
                arrow_slot_width_px: arrow_slot_dp / sf,
                strip_viewport_width_px: viewport_dp / sf,
                settled_strip_viewport_width_px: settled_avail_for_strip_dp / sf,
                strip_content_width_px: content_dp / sf,
                max_scroll_px: 0.0,
                settled_max_scroll_px: 0.0,
            }
        } else {
            let avail_tabs_dp = (avail_for_strip_dp - live_gaps_dp - closing_dp).max(0.0);
            let mut base_dp = if n_eff > 1e-3 {
                (avail_tabs_dp / n_eff).floor().clamp(min_w_dp, max_w_dp)
            } else {
                max_w_dp
            };
            let eval_animated_tabs_dp = |candidate_base_dp: f32| -> f32 {
                let mut total = 0.0_f32;
                for &raw_f in input.live_tab_factors {
                    let f = raw_f.clamp(0.0, 1.0);
                    if f >= 0.999 {
                        total += candidate_base_dp;
                    } else {
                        let w_dp = gpui_round_half_toward_zero(candidate_base_dp * f);
                        let mr_dp = if n > 1 {
                            gpui_round_half_toward_zero(-gap_dp * (1.0 - f))
                        } else {
                            0.0
                        };
                        total += w_dp + mr_dp;
                    }
                }
                total
            };
            let mut animated_tabs_dp = eval_animated_tabs_dp(base_dp);
            let mut raw_content_dp = animated_tabs_dp + settled_live_gaps_dp + closing_dp;
            while base_dp + 1.0 <= max_w_dp {
                let next_tabs_dp = eval_animated_tabs_dp(base_dp + 1.0);
                let next_content_dp = next_tabs_dp + settled_live_gaps_dp + closing_dp;
                if next_content_dp <= avail_for_strip_dp + 1e-3 {
                    base_dp += 1.0;
                    animated_tabs_dp = next_tabs_dp;
                    raw_content_dp = next_content_dp;
                } else {
                    break;
                }
            }
            let settled_count = input
                .live_tab_factors
                .iter()
                .filter(|&&f| f >= 0.999)
                .count();
            let extra_device_px_tabs = if base_dp < max_w_dp && settled_count > 0 {
                let rem_dp = (avail_for_strip_dp - raw_content_dp).floor().max(0.0) as usize;
                rem_dp.min(settled_count)
            } else {
                0
            };
            let content_dp = (animated_tabs_dp
                + extra_device_px_tabs as f32
                + settled_live_gaps_dp
                + closing_dp)
                .clamp(0.0, avail_for_strip_dp);
            TabBarLayout {
                base_tab_width_px: base_dp / sf,
                extra_device_px_tabs,
                scale_factor: sf,
                snapped_gap_px,
                is_overflowing: false,
                is_scrollable: false,
                wants_scroll_buttons,
                show_scroll_buttons,
                arrow_button_clip_width_px: arrow_clip_dp / sf,
                arrow_button_neg_margin_px: arrow_neg_margin_dp / sf,
                arrow_slot_width_px: arrow_slot_dp / sf,
                strip_viewport_width_px: content_dp / sf,
                settled_strip_viewport_width_px: settled_avail_for_strip_dp / sf,
                strip_content_width_px: content_dp / sf,
                max_scroll_px: 0.0,
                settled_max_scroll_px: 0.0,
            }
        }
    } else {
        let strip_content_dp = min_live_content_dp;
        let max_scroll_dp = (strip_content_dp - avail_for_strip_dp).max(0.0);
        let settled_max_scroll_dp = if is_overflowing {
            (min_settled_content_dp - settled_avail_for_strip_dp).max(0.0)
        } else {
            0.0
        };
        TabBarLayout {
            base_tab_width_px: min_w,
            extra_device_px_tabs: 0,
            scale_factor: sf,
            snapped_gap_px,
            is_overflowing,
            is_scrollable: true,
            wants_scroll_buttons,
            show_scroll_buttons,
            arrow_button_clip_width_px: arrow_clip_dp / sf,
            arrow_button_neg_margin_px: arrow_neg_margin_dp / sf,
            arrow_slot_width_px: arrow_slot_dp / sf,
            strip_viewport_width_px: avail_for_strip_dp / sf,
            settled_strip_viewport_width_px: settled_avail_for_strip_dp / sf,
            strip_content_width_px: strip_content_dp / sf,
            max_scroll_px: max_scroll_dp / sf,
            settled_max_scroll_px: settled_max_scroll_dp / sf,
        }
    }
}

fn compute_reveal_tab_scroll_target(
    tab_index: usize,
    tab_count: usize,
    base_tab_width_px: f32,
    gap_px: f32,
    strip_viewport_width_px: f32,
    current_scroll_px: f32,
) -> f32 {
    if tab_count == 0 || strip_viewport_width_px <= 0.5 {
        return 0.0;
    }
    let idx = tab_index.min(tab_count - 1);
    let step = base_tab_width_px + gap_px.max(0.0);
    let content_w = (tab_count as f32) * base_tab_width_px
        + (tab_count.saturating_sub(1) as f32) * gap_px.max(0.0);
    let max_scroll = (content_w - strip_viewport_width_px).max(0.0);
    if max_scroll <= 0.5 {
        return 0.0;
    }
    let cur = current_scroll_px.clamp(0.0, max_scroll);
    let tab_left = (idx as f32) * step;
    let tab_right = tab_left + base_tab_width_px;
    if tab_left < cur {
        tab_left.clamp(0.0, max_scroll)
    } else if tab_right > cur + strip_viewport_width_px {
        (tab_right - strip_viewport_width_px).clamp(0.0, max_scroll)
    } else {
        cur
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TabCompactChrome {
    show_title: bool,
}

fn resolve_tab_compact_chrome(
    tab_width_px: f32,
    pad_border_x: f32,
    tab_gap_px: f32,
    font_size_px: f32,
) -> TabCompactChrome {
    let gap = tab_gap_px.max(0.0);
    let fs = font_size_px.max(10.0);
    let mandatory_px =
        pad_border_x.max(0.0) + TAB_FAVICON_SIZE_PX + gap + TAB_CONTROL_INNER_HEIGHT_PX;
    let extra_inner_px = tab_width_px - mandatory_px;
    let min_title_px = (fs * 0.85).max(10.0);
    let show_title = extra_inner_px >= gap + min_title_px;
    TabCompactChrome { show_title }
}

fn render_static_tab_leading_visual(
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

fn is_tab_already_active(state: &BrowserState, id: TabId) -> bool {
    state.active_tab == Some(id) && state.tabs.iter().any(|t| t.id == id)
}

fn sync_active_tab_to_engine(state: &BrowserState, engine: &dyn WebEngine, host_attached: bool) {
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

struct TabActivationOutcome {
    switched: bool,
    needs_notify: bool,
    script_commands: Vec<BrowserCommand>,
}

struct TabSwitchCtx<'a> {
    state: &'a mut BrowserState,
    select_state: &'a mut SelectState,
    address_input: &'a mut TextInputState,
    address_focused: &'a mut bool,
    address_dragging: &'a mut bool,
    pending_reveal_tab: &'a Cell<Option<TabId>>,
    engine: &'a dyn WebEngine,
    host_attached: bool,
    script_engine: &'a mut Option<ScriptEngine>,
}

impl TabSwitchCtx<'_> {
    #[cfg(test)]
    fn activate(&mut self, id: TabId) -> TabActivationOutcome {
        self.activate_with_policy(id, true)
    }

    fn activate_with_policy(
        &mut self,
        id: TabId,
        auto_load_unloaded: bool,
    ) -> TabActivationOutcome {
        if is_tab_already_active(self.state, id) {
            let select_dismissed = self.select_state.dismiss();
            let focus_cleared = *self.address_focused || *self.address_dragging;
            *self.address_focused = false;
            *self.address_dragging = false;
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
    fn close_and_sync(&mut self, id: TabId) -> Option<TabActivationOutcome> {
        self.close_and_sync_with_policy(id, true)
    }

    fn close_and_sync_with_policy(
        &mut self,
        id: TabId,
        auto_load_unloaded: bool,
    ) -> Option<TabActivationOutcome> {
        let prev_active = self.state.active_tab;
        let _ = self.engine.unload_tab(id);
        let next_id = self.state.close_tab_with_policy(id, auto_load_unloaded)?;
        if prev_active != Some(next_id) {
            let _ = self.select_state.dismiss();
            Some(self.finish_activated_tab(next_id, Vec::new()))
        } else {
            Some(TabActivationOutcome {
                switched: false,
                needs_notify: true,
                script_commands: Vec::new(),
            })
        }
    }

    fn finish_activated_tab(&mut self, id: TabId, unloaded: Vec<TabId>) -> TabActivationOutcome {
        debug!(tab_id = ?id, "Activated tab");
        self.pending_reveal_tab.set(self.state.active_tab);
        if let Some(tab) = self.state.active_tab() {
            self.address_input.set_text(address_bar_text_for_tab(tab));
            *self.address_focused = false;
            *self.address_dragging = false;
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

fn configure_tab_motion(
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

fn tab_icon_slot(glyph: IconGlyph) -> gpui::Div {
    div()
        .w(px(TAB_CONTROL_INNER_HEIGHT_PX))
        .h(px(TAB_CONTROL_INNER_HEIGHT_PX))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .child(VectorIcon::new(glyph).size(14.0))
}

fn nav_icon_slot(glyph: IconGlyph) -> gpui::Div {
    div()
        .w(px(14.0))
        .h(px(NAV_CONTROL_INNER_HEIGHT_PX))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .child(VectorIcon::new(glyph).size(14.0))
}

fn load_stylesheet_file(path: &PathBuf) -> StyleSheet {
    let base = StyleSheet::default_theme();
    match std::fs::read_to_string(path) {
        Ok(css) => match parse_stylesheet(&css) {
            Ok(overrides) => base.with_overrides(&overrides),
            Err(err) => {
                warn!(%err, "Failed to parse theme.css; falling back to built-in default theme");
                base
            }
        },
        Err(err) => {
            warn!(
                %err,
                path = %path.display(),
                "Failed to read theme.css; falling back to built-in default theme"
            );
            base
        }
    }
}

fn start_file_watcher(
    theme_path: PathBuf,
    script_path: PathBuf,
    settings_path: PathBuf,
    theme_dirty: Arc<AtomicBool>,
    script_dirty: Arc<AtomicBool>,
    settings_dirty: Arc<AtomicBool>,
) -> Option<RecommendedWatcher> {
    let watch_dir = theme_path
        .parent()
        .or_else(|| settings_path.parent())?
        .to_path_buf();
    let theme_name = theme_path.file_name().map(|n| n.to_os_string());
    let script_name = script_path.file_name().map(|n| n.to_os_string());
    let settings_name = settings_path.file_name().map(|n| n.to_os_string());

    let mut watcher = notify::recommended_watcher(move |res: Result<Event, notify::Error>| {
        if let Ok(event) = res {
            for p in event.paths {
                let name = p.file_name().map(|n| n.to_os_string());
                if name == theme_name {
                    theme_dirty.store(true, Ordering::Release);
                }
                if name == script_name {
                    script_dirty.store(true, Ordering::Release);
                }
                if name == settings_name {
                    settings_dirty.store(true, Ordering::Release);
                }
            }
        }
    })
    .ok()?;

    let _ = watcher.watch(&watch_dir, RecursiveMode::NonRecursive);
    Some(watcher)
}

#[cfg(test)]
mod tests {
    use super::{
        CONTENT_FULLSCREEN_EXIT_TIMEOUT, FullscreenState, NAV_CONTROL_INNER_HEIGHT_PX,
        TAB_CONTROL_INNER_HEIGHT_PX, TabLeadingVisual, TopEdgePointerSample,
        ViewportTransitionGuard, address_text_vertical_positions, apply_initial_auto_hide,
        collect_intercepted_shortcuts, format_window_title, next_top_edge_state,
        populate_initial_tabs, prepare_settings_file_for_reveal, resolve_new_tab_btn_style,
        resolve_profile_dir_path, resolve_tab_leading_visual, should_reduce_motion,
        tab_css_classes,
    };
    use crate::widgets::{IconGlyph, optical_baseline_delta};
    use gpui::px;
    use std::time::{Duration, Instant};
    use vetra_core::{
        AppSettings, BrowserState, ScriptEngine, Tab, TabId, TabLifecycle, UnloadPolicy,
        parse_stylesheet,
    };
    use vetra_engine::ViewportRect;

    #[test]
    fn initial_auto_hide_setting_hides_tab_bar_on_startup() {
        let mut hidden_state = BrowserState::new(UnloadPolicy::default());
        apply_initial_auto_hide(
            &mut hidden_state,
            &AppSettings {
                auto_hide_tabs: true,
                ..AppSettings::default()
            },
        );
        assert!(
            !hidden_state.is_panel_visible("tab-bar"),
            "expected tab-bar to start hidden when auto_hide_tabs is enabled"
        );
        assert!(hidden_state.is_panel_visible("url-bar"));

        let mut visible_state = BrowserState::new(UnloadPolicy::default());
        apply_initial_auto_hide(
            &mut visible_state,
            &AppSettings {
                auto_hide_tabs: false,
                ..AppSettings::default()
            },
        );
        assert!(visible_state.is_panel_visible("tab-bar"));
    }

    #[test]
    fn hovering_url_bar_or_menu_button_while_tabs_hidden_does_not_reveal_tab_bar() {
        for y in [6.0, 20.0, 38.0] {
            assert!(
                !next_top_edge_state(
                    false,
                    TopEdgePointerSample::WindowMove {
                        x: 1250.0,
                        y,
                        client_width: 1280.0,
                    },
                    86.0,
                    false,
                ),
                "hovering menu button / url-bar at y={y} while collapsed must not reveal tab-bar"
            );
        }

        // Hovering native OS titlebar caption buttons (y < 0) must not pop open tab-bar.
        assert!(!next_top_edge_state(
            false,
            TopEdgePointerSample::WindowMove {
                x: 1260.0,
                y: -18.0,
                client_width: 1280.0,
            },
            86.0,
            false,
        ));

        // LeavePoll alone (e.g. cursor over another foreground window) must never reveal tab-bar.
        assert!(!next_top_edge_state(
            false,
            TopEdgePointerSample::LeavePoll {
                x: 400.0,
                y: 2.0,
                client_width: 1280.0,
            },
            86.0,
            false,
        ));
    }

    #[test]
    fn reaching_top_edge_reveals_tabs_and_moving_down_to_menu_button_keeps_tabs_open() {
        // Push cursor to top client edge -> reveals tab-bar.
        let revealed = next_top_edge_state(
            false,
            TopEdgePointerSample::WindowMove {
                x: 600.0,
                y: 2.0,
                client_width: 1280.0,
            },
            86.0,
            false,
        );
        assert!(revealed, "top client edge must reveal tab-bar");

        // Moving across tab-bar and slight upward border slop keeps tab-bar visible.
        assert!(next_top_edge_state(
            true,
            TopEdgePointerSample::WindowMove {
                x: 600.0,
                y: 24.0,
                client_width: 1280.0,
            },
            86.0,
            false,
        ));
        assert!(next_top_edge_state(
            true,
            TopEdgePointerSample::WindowMove {
                x: 600.0,
                y: -3.0,
                client_width: 1280.0,
            },
            86.0,
            false,
        ));

        // Moving down into #url-bar onto the menu button (y = 62 inside expanded #chrome = 86)
        // MUST keep tab-bar open instead of collapsing it and yanking the menu button upward.
        assert!(
            next_top_edge_state(
                true,
                TopEdgePointerSample::WindowMove {
                    x: 1250.0,
                    y: 62.0,
                    client_width: 1280.0,
                },
                86.0,
                false,
            ),
            "moving down onto menu button inside expanded #chrome must keep tab-bar open"
        );

        // Leaving #chrome downward into web viewport / CEF child HWND collapses tab-bar.
        assert!(!next_top_edge_state(
            true,
            TopEdgePointerSample::LeavePoll {
                x: 600.0,
                y: 95.0,
                client_width: 1280.0,
            },
            86.0,
            false,
        ));
    }

    #[test]
    fn revealed_tabs_stay_open_while_menu_popup_is_open_and_collapse_after_close() {
        // While menu popup is open, moving cursor down into the popup (y = 130 > 86) keeps tab-bar open.
        assert!(next_top_edge_state(
            true,
            TopEdgePointerSample::LeavePoll {
                x: 1220.0,
                y: 130.0,
                client_width: 1280.0,
            },
            86.0,
            true,
        ));

        // Once popup closes, LeavePoll outside #chrome (below, left, right, or far above) collapses it.
        for (x, y) in [
            (1220.0, 130.0),
            (-10.0, 30.0),
            (1295.0, 30.0),
            (500.0, -20.0),
        ] {
            assert!(
                !next_top_edge_state(
                    true,
                    TopEdgePointerSample::LeavePoll {
                        x,
                        y,
                        client_width: 1280.0,
                    },
                    86.0,
                    false,
                ),
                "expected LeavePoll at ({x}, {y}) after popup close to collapse tab-bar"
            );
        }

        // Opening menu popup while tab-bar was hidden must NOT pop tab-bar open.
        assert!(!next_top_edge_state(
            false,
            TopEdgePointerSample::LeavePoll {
                x: 1220.0,
                y: 70.0,
                client_width: 1280.0,
            },
            86.0,
            true,
        ));
    }

    #[test]
    fn default_theme_omits_status_bar_rule() {
        let sheet = parse_stylesheet(include_str!("../../../assets/default_theme.css"))
            .expect("parse default_theme.css");
        let has_status_bar = sheet.rules.iter().any(|rule| {
            rule.selectors
                .iter()
                .any(|sel| sel.id.as_deref() == Some("status-bar"))
        });
        assert!(
            !has_status_bar,
            "did not expect #status-bar rule in default_theme.css"
        );
    }

    #[test]
    fn formats_window_title_with_app_name() {
        assert_eq!(format_window_title(None), "Vetra");
        assert_eq!(format_window_title(Some("")), "Vetra");
        assert_eq!(format_window_title(Some("   ")), "Vetra");
        assert_eq!(format_window_title(Some("Vetra")), "Vetra");
        assert_eq!(
            format_window_title(Some("Example Domain")),
            "Example Domain • Vetra"
        );
    }

    #[test]
    fn collects_script_and_builtin_intercepted_shortcuts() {
        let mut se = ScriptEngine::new().expect("QuickJS init");
        se.load_script(include_str!("../../../assets/default_init.js"))
            .expect("load default_init.js");

        let mut bindings = super::ShortcutBindings::default();
        let shortcuts = collect_intercepted_shortcuts(&bindings, Some(&se));
        for expected in [
            "ctrl+t",
            "ctrl+w",
            "ctrl+f4",
            "ctrl+tab",
            "ctrl+shift+tab",
            "ctrl+r",
            "f5",
            "alt+left",
            "alt+right",
            "ctrl+l",
            "f11",
            "ctrl+,",
            "ctrl+1",
            "ctrl+9",
        ] {
            assert!(
                shortcuts.iter().any(|s| s == expected),
                "expected {expected} in intercepted shortcuts {shortcuts:?}"
            );
        }
        for removed in ["ctrl+b", "ctrl+shift+b", "ctrl+shift+d"] {
            assert!(
                !shortcuts.iter().any(|s| s == removed),
                "did not expect {removed} in default intercepted shortcuts {shortcuts:?}"
            );
        }

        // Removing Ctrl+W from settings removes it from CEF interception; assigning a custom key adds it.
        assert!(bindings.remove_shortcut_at(super::ShortcutAction::CloseTab, 0));
        bindings
            .assign_shortcut(
                super::ShortcutAction::DuplicateTab,
                None,
                "Ctrl+Shift+K",
                false,
            )
            .expect("assign custom shortcut");
        let updated = collect_intercepted_shortcuts(&bindings, Some(&se));
        assert!(!updated.iter().any(|s| s == "ctrl+w"));
        assert!(updated.iter().any(|s| s == "ctrl+shift+k"));

        se.load_script(r#"vetra.bind("Alt+Shift+M", () => {});"#)
            .expect("load custom hotkey script");
        let with_custom = collect_intercepted_shortcuts(&bindings, Some(&se));
        assert!(
            with_custom.iter().any(|s| s == "shift+alt+m"),
            "expected custom script binding in intercepted shortcuts {with_custom:?}"
        );
    }

    #[test]
    fn prepares_missing_settings_file_and_resolves_clean_absolute_paths() {
        let unique = format!(
            "vetra-ui-path-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        );
        let dir = std::env::temp_dir().join(unique).join("profile");
        let theme_path = dir.join("theme.css");
        let settings_path = dir.join("settings.cfg");

        let resolved_file = prepare_settings_file_for_reveal(
            &settings_path,
            &AppSettings {
                auto_hide_tabs: true,
                ..AppSettings::default()
            },
        );
        assert!(resolved_file.is_absolute());
        assert!(!resolved_file.to_string_lossy().starts_with(r"\\?\"));
        assert!(resolved_file.exists());
        assert_eq!(
            AppSettings::load_from_file(&resolved_file),
            AppSettings {
                auto_hide_tabs: true,
                ..AppSettings::default()
            }
        );

        // Must not overwrite an existing user-edited settings.cfg
        std::fs::write(&resolved_file, "# user comment\nauto_hide_tabs = false\n")
            .expect("write custom settings.cfg");
        let preserved = prepare_settings_file_for_reveal(
            &settings_path,
            &AppSettings {
                auto_hide_tabs: true,
                ..AppSettings::default()
            },
        );
        let raw = std::fs::read_to_string(&preserved).expect("read preserved settings.cfg");
        assert!(raw.contains("# user comment"));
        assert!(!AppSettings::parse(&raw).auto_hide_tabs);

        let resolved_dir =
            resolve_profile_dir_path(&theme_path, &settings_path).expect("profile dir");
        assert!(resolved_dir.is_absolute());
        assert!(!resolved_dir.to_string_lossy().starts_with(r"\\?\"));
        assert_eq!(resolved_dir, dir);

        let _ = std::fs::remove_dir_all(dir.parent().expect("temp root"));
    }

    #[test]
    fn maps_animations_setting_inversely_to_gpui_reduce_motion() {
        assert!(!should_reduce_motion(&AppSettings::default()));
        assert!(should_reduce_motion(&AppSettings {
            animations: false,
            ..AppSettings::default()
        }));
    }

    #[test]
    fn address_input_and_nav_buttons_align_height_and_optical_baseline() {
        let sheet = parse_stylesheet(include_str!("../../../assets/default_theme.css"))
            .expect("parse default_theme.css");
        let nav_btn = sheet.resolve(None, &["nav-btn"]);
        let addr_input = sheet.resolve(Some("address-input"), &[]);

        let nav_pad = nav_btn.padding.expect("nav-btn padding");
        let nav_border = nav_btn.border.expect("nav-btn border").width;
        let addr_pad = addr_input.padding.expect("address-input padding");
        let addr_border = addr_input.border.expect("address-input border").width;

        let icon_btn_outer_h =
            nav_pad.top + nav_pad.bottom + 2.0 * nav_border + NAV_CONTROL_INNER_HEIGHT_PX;
        let addr_outer_h =
            addr_pad.top + addr_pad.bottom + 2.0 * addr_border + NAV_CONTROL_INNER_HEIGHT_PX;

        assert_eq!(icon_btn_outer_h, 28.0);
        assert_eq!(addr_outer_h, 28.0);
        assert_eq!(addr_input.font_size, Some(13.0));

        // Verify #address-input centers selection/caret box while shifting Segoe UI glyphs to optical center.
        let scale = 13.0_f32 / 2048.0;
        let ascent = px(2210.0 * scale);
        let descent = px(514.0 * scale);
        let cap_height = px(1434.0 * scale);
        let x_height = px(1024.0 * scale);
        let delta_y = optical_baseline_delta(ascent, descent, cap_height, x_height);

        let canvas_h = px(NAV_CONTROL_INNER_HEIGHT_PX);
        let line_h = px(13.0 * 1.35).max(px(18.0));
        let (box_y, glyph_paint_y) =
            address_text_vertical_positions(px(85.0), canvas_h, line_h, delta_y);

        // Caret & selection stay centered in the 18px canvas (top offset == 0.0px).
        assert!((f32::from(box_y) - 85.0).abs() < 0.01);

        // Painted baseline puts optical glyph center right on the canvas midpoint (85 + 9 = 94.0).
        let painted_baseline = glyph_paint_y + (line_h - ascent - descent) * 0.5 + ascent;
        let optical_height = (cap_height * 2.0 + x_height) / 3.0;
        let optical_center_y = painted_baseline - optical_height * 0.5;
        assert!(
            (f32::from(optical_center_y) - 94.0).abs() < 0.01,
            "expected address input optical text center {optical_center_y:?} to match canvas center 94.0px"
        );
    }

    #[test]
    fn tabs_and_new_tab_button_share_compact_outer_height() {
        let sheet = parse_stylesheet(include_str!("../../../assets/default_theme.css"))
            .expect("parse default_theme.css");
        let tab = sheet.resolve(None, &["tab"]);
        let new_tab_btn = resolve_new_tab_btn_style(&sheet).base;

        let tab_pad = tab.padding.expect("tab padding");
        let tab_border = tab.border.expect("tab border").width;
        let btn_pad = new_tab_btn.padding.expect("new-tab-btn padding");
        let btn_border = new_tab_btn.border.expect("new-tab-btn border").width;

        let tab_outer_h =
            tab_pad.top + tab_pad.bottom + 2.0 * tab_border + TAB_CONTROL_INNER_HEIGHT_PX;
        let btn_outer_h =
            btn_pad.top + btn_pad.bottom + 2.0 * btn_border + TAB_CONTROL_INNER_HEIGHT_PX;
        let btn_outer_w =
            btn_pad.left + btn_pad.right + 2.0 * btn_border + TAB_CONTROL_INNER_HEIGHT_PX;

        assert_eq!(tab_outer_h, 28.0);
        assert_eq!(btn_outer_h, tab_outer_h);
        assert_eq!(btn_outer_w, 28.0);
        assert_eq!(tab.font_size, Some(13.0));
        assert_eq!(new_tab_btn.border_radius, tab.border_radius);

        // Legacy user theme.css without an explicit #new-tab-btn rule must still align with .tab height.
        let legacy_sheet = parse_stylesheet(
            r#"
            .tab { padding: 5px 10px; border-radius: 7px; border: 1px solid #2c3142; }
            .nav-btn { padding: 8px 14px; border-radius: 4px; border: 1px solid #2d3345; }
            "#,
        )
        .expect("parse legacy css");
        let legacy_tab = legacy_sheet.resolve(None, &["tab"]);
        let legacy_btn = resolve_new_tab_btn_style(&legacy_sheet).base;
        let legacy_tab_pad = legacy_tab.padding.unwrap();
        let legacy_btn_pad = legacy_btn.padding.unwrap();
        assert_eq!(
            legacy_btn_pad.top + legacy_btn_pad.bottom,
            legacy_tab_pad.top + legacy_tab_pad.bottom
        );
        assert_eq!(legacy_btn.border_radius, Some(7.0));
    }

    #[test]
    fn tab_leading_visual_and_classes_reflect_loading_favicon_unload_and_internal_states() {
        let mut web_tab = Tab::new(TabId(1), "https://example.com");
        web_tab.lifecycle = TabLifecycle::Active;
        web_tab.is_loading = true;

        // Live loading web tab shows spinner (even if same-origin favicon is already cached)
        // and exposes `.tab.active.loading` to theme.css.
        assert_eq!(
            resolve_tab_leading_visual(&web_tab, false),
            TabLeadingVisual::LoadingSpinner
        );
        assert_eq!(
            resolve_tab_leading_visual(&web_tab, true),
            TabLeadingVisual::LoadingSpinner
        );
        assert_eq!(
            tab_css_classes(&web_tab, true),
            vec!["tab", "active", "loading"]
        );
        assert_eq!(tab_css_classes(&web_tab, false), vec!["tab", "loading"]);

        // Once loading finishes, cached site favicon or fallback globe takes over.
        web_tab.is_loading = false;
        assert_eq!(
            resolve_tab_leading_visual(&web_tab, true),
            TabLeadingVisual::SiteFavicon
        );
        assert_eq!(
            resolve_tab_leading_visual(&web_tab, false),
            TabLeadingVisual::FallbackGlobe
        );
        assert_eq!(tab_css_classes(&web_tab, true), vec!["tab", "active"]);

        // Unloaded tabs never show a spinner or `.loading`, even if `is_loading` was stale.
        web_tab.lifecycle = TabLifecycle::Unloaded;
        web_tab.is_loading = true;
        assert_eq!(
            resolve_tab_leading_visual(&web_tab, true),
            TabLeadingVisual::SiteFavicon
        );
        assert_eq!(
            resolve_tab_leading_visual(&web_tab, false),
            TabLeadingVisual::FallbackGlobe
        );
        assert_eq!(tab_css_classes(&web_tab, false), vec!["tab", "unloaded"]);

        // Internal vetra:// pages always display their dedicated page icon without `.loading`.
        let mut settings_tab = Tab::new(TabId(2), "vetra://settings");
        settings_tab.lifecycle = TabLifecycle::Active;
        settings_tab.is_loading = true;
        assert_eq!(
            resolve_tab_leading_visual(&settings_tab, false),
            TabLeadingVisual::Internal(IconGlyph::Settings)
        );
        assert_eq!(tab_css_classes(&settings_tab, true), vec!["tab", "active"]);

        let mut credits_tab = Tab::new(TabId(3), "vetra://credits");
        credits_tab.lifecycle = TabLifecycle::Active;
        credits_tab.is_loading = true;
        assert_eq!(
            resolve_tab_leading_visual(&credits_tab, false),
            TabLeadingVisual::Internal(IconGlyph::FileText)
        );
        assert_eq!(tab_css_classes(&credits_tab, true), vec!["tab", "active"]);
    }

    #[test]
    fn fullscreen_state_composes_html5_and_f11_and_defers_host_shrink_until_renderer_exits() {
        let mut fs = FullscreenState::default();
        let tab1 = TabId(1);
        let tab2 = TabId(2);
        let t0 = Instant::now();
        assert!(!fs.is_active(Some(tab1)));

        // Background tab trying to enter HTML5 fullscreen is immediately rejected.
        assert_eq!(
            fs.on_content_fullscreen_changed(tab2, true, Some(tab1)),
            Some((tab2, false))
        );
        assert!(!fs.is_active(Some(tab1)));

        // Active web tab enters HTML5 fullscreen -> host window becomes fullscreen.
        assert_eq!(
            fs.on_content_fullscreen_changed(tab1, true, Some(tab1)),
            None
        );
        assert!(fs.is_active(Some(tab1)));
        assert!(fs.is_tab_content_fullscreen(Some(tab1)));

        // Escape requests HTML5 fullscreen exit with `will_cause_resize = true`, while keeping
        // the host window fullscreen until Blink confirms `FullscreenChanged(false)` so the
        // restored window never shows a cropped 2560x1440 video frame.
        assert_eq!(
            fs.request_exit_content_fullscreen(tab1, Some(tab1), t0),
            (tab1, true)
        );
        assert!(
            fs.is_active(Some(tab1)),
            "host window must remain fullscreen while waiting for Blink to exit DOM fullscreen"
        );
        assert!(!fs.expire_pending_exits(t0 + Duration::from_millis(50)));
        assert!(fs.is_active(Some(tab1)));

        assert_eq!(
            fs.on_content_fullscreen_changed(tab1, false, Some(tab1)),
            None
        );
        assert!(!fs.is_active(Some(tab1)));

        // Fallback safety deadline shrinks the host window if an unresponsive renderer never
        // confirms `FullscreenChanged(false)`.
        let _ = fs.on_content_fullscreen_changed(tab1, true, Some(tab1));
        let _ = fs.request_exit_content_fullscreen(tab1, Some(tab1), t0);
        assert!(fs.is_active(Some(tab1)));
        assert!(fs.expire_pending_exits(t0 + CONTENT_FULLSCREEN_EXIT_TIMEOUT));
        assert!(!fs.is_active(Some(tab1)));

        // F11 browser fullscreen toggles on and off immediately, including on internal pages (`None`).
        assert!(fs.toggle_f11(Some(tab1), t0).is_empty());
        assert!(fs.is_active(Some(tab1)));
        assert!(fs.is_active(None));

        // HTML5 fullscreen entered on top of F11 exits with `will_cause_resize = false`
        // and leaves the window in F11 fullscreen until F11 is pressed again.
        assert_eq!(
            fs.on_content_fullscreen_changed(tab1, true, Some(tab1)),
            None
        );
        assert_eq!(
            fs.request_exit_content_fullscreen(tab1, Some(tab1), t0),
            (tab1, false)
        );
        assert_eq!(
            fs.on_content_fullscreen_changed(tab1, false, Some(tab1)),
            None
        );
        assert!(fs.is_active(Some(tab1)));
        assert!(fs.toggle_f11(Some(tab1), t0).is_empty());
        assert!(!fs.is_active(Some(tab1)));

        // Pressing F11 while in HTML5-only fullscreen requests renderer exit first and defers
        // host shrink until `FullscreenChanged(false)` (or a second impatient F11 press).
        assert_eq!(
            fs.on_content_fullscreen_changed(tab1, true, Some(tab1)),
            None
        );
        assert_eq!(fs.toggle_f11(Some(tab1), t0), vec![(tab1, true)]);
        assert!(fs.is_active(Some(tab1)));
        assert_eq!(
            fs.on_content_fullscreen_changed(tab1, false, Some(tab1)),
            None
        );
        assert!(!fs.is_active(Some(tab1)));

        // Switching to another tab or an internal `vetra://` page exits host fullscreen immediately.
        assert_eq!(
            fs.on_content_fullscreen_changed(tab1, true, Some(tab1)),
            None
        );
        assert_eq!(fs.reconcile_active_web_tab(Some(tab2)), vec![(tab1, true)]);
        assert!(!fs.is_active(Some(tab2)));

        // Ctrl+L (`exit_all_for_ui_reveal`) exits both F11 and HTML5 fullscreen immediately.
        let _ = fs.toggle_f11(Some(tab1), t0);
        let _ = fs.on_content_fullscreen_changed(tab1, true, Some(tab1));
        assert_eq!(fs.exit_all_for_ui_reveal(), vec![(tab1, true)]);
        assert!(!fs.is_active(Some(tab1)));
    }

    #[test]
    fn viewport_transition_guard_pretargets_monitor_and_suppresses_intermediate_canvas_rects() {
        let mut guard = ViewportTransitionGuard::default();
        let t0 = Instant::now();
        let windowed_win = (1280, 820);
        let windowed_vp = ViewportRect {
            x: 0,
            y: 70,
            width: 1280,
            height: 750,
        };
        let monitor = (2560, 1440);

        // Entering fullscreen immediately pre-targets the full monitor viewport.
        assert_eq!(
            guard.begin_enter_fullscreen(windowed_win, windowed_vp, monitor, t0),
            Some(ViewportRect {
                x: 0,
                y: 0,
                width: 2560,
                height: 1440,
            })
        );

        // If GPUI renders `#chrome`-less frame BEFORE `SetWindowPos` expands the HWND,
        // `slot_canvas` sees `(0, 0, 1280, 820)` — guard must suppress it!
        assert_eq!(
            guard.filter_canvas_viewport(
                windowed_win,
                ViewportRect {
                    x: 0,
                    y: 0,
                    width: 1280,
                    height: 820,
                },
                t0 + Duration::from_millis(4),
            ),
            None
        );

        // Once `WM_SIZE` delivers the 2560x1440 fullscreen window size, canvas updates pass through.
        let fs_vp = ViewportRect {
            x: 0,
            y: 0,
            width: 2560,
            height: 1440,
        };
        assert_eq!(
            guard.filter_canvas_viewport(monitor, fs_vp, t0 + Duration::from_millis(6)),
            Some(fs_vp)
        );

        // Exiting fullscreen immediately restores the pre-fullscreen viewport and suppresses
        // pre-shrink `(0, 70, 2560, 1370)` frames until the HWND shrinks back to 1280x820.
        let t1 = t0 + Duration::from_secs(1);
        assert_eq!(guard.begin_exit_fullscreen(monitor, t1), Some(windowed_vp));
        assert_eq!(
            guard.filter_canvas_viewport(
                monitor,
                ViewportRect {
                    x: 0,
                    y: 70,
                    width: 2560,
                    height: 1370,
                },
                t1 + Duration::from_millis(3),
            ),
            None
        );

        // Once `WM_SIZE` shrinks the window back to 1280x820, even an auto-hidden-tab-adjusted
        // `#chrome` height `(0, 42, 1280, 778)` passes right through.
        let collapsed_vp = ViewportRect {
            x: 0,
            y: 42,
            width: 1280,
            height: 778,
        };
        assert_eq!(
            guard.filter_canvas_viewport(windowed_win, collapsed_vp, t1 + Duration::from_millis(5)),
            Some(collapsed_vp)
        );
    }

    #[test]
    fn startup_restores_previous_tabs_by_default_and_skips_when_disabled() {
        use vetra_core::{SavedSession, SavedTab};

        let unique = format!(
            "vetra-ui-startup-tabs-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let dir = std::env::temp_dir().join(unique);
        let session_path = dir.join("session.cfg");
        let defaults = vec![
            "https://example.com".to_string(),
            "https://www.rust-lang.org".to_string(),
        ];

        // 1. Default settings (restore enabled) with missing session.cfg falls back to initial_urls.
        let mut first_boot = BrowserState::default();
        populate_initial_tabs(
            &mut first_boot,
            &AppSettings::default(),
            &session_path,
            &defaults,
        );
        assert_eq!(first_boot.tabs.len(), 2);
        assert_eq!(first_boot.tabs[0].url, "https://example.com");
        assert_eq!(first_boot.active_tab, Some(first_boot.tabs[0].id));

        // 2. Save a custom session and verify default settings restore it on next startup.
        let saved = SavedSession {
            active_index: 1,
            window: None,
            additional_windows: Vec::new(),
            tabs: vec![
                SavedTab::new("https://first.test/one", "First One", true),
                SavedTab::new("https://second.test/two", "Second Two", false),
            ],
        };
        saved
            .save_to_file(&session_path)
            .expect("write session.cfg");

        let mut restored_state = BrowserState::default();
        populate_initial_tabs(
            &mut restored_state,
            &AppSettings::default(),
            &session_path,
            &defaults,
        );
        assert_eq!(restored_state.tabs.len(), 2);
        assert_eq!(restored_state.tabs[0].url, "https://first.test/one");
        assert_eq!(restored_state.tabs[0].title, "First One");
        assert!(restored_state.tabs[0].pinned);
        assert_eq!(restored_state.tabs[1].url, "https://second.test/two");
        assert_eq!(restored_state.active_tab, Some(restored_state.tabs[1].id));

        // 3. Disabling `restore_previous_tabs` opens `initial_urls` even when session.cfg exists.
        let mut disabled_state = BrowserState::default();
        populate_initial_tabs(
            &mut disabled_state,
            &AppSettings {
                restore_previous_tabs: false,
                ..AppSettings::default()
            },
            &session_path,
            &defaults,
        );
        assert_eq!(disabled_state.tabs.len(), 2);
        assert_eq!(disabled_state.tabs[0].url, "https://example.com");
        assert_eq!(disabled_state.tabs[1].url, "https://www.rust-lang.org");
        assert_eq!(disabled_state.active_tab, Some(disabled_state.tabs[0].id));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn never_history_retention_keeps_in_memory_nav_but_omits_chains_from_disk_and_restore() {
        use vetra_core::{HistoryRetention, Language, SavedSession};

        let unique = format!(
            "vetra-ui-never-retention-session-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let dir = std::env::temp_dir().join(unique);
        let session_path = dir.join("session.cfg");
        let defaults = vec!["https://fallback.test".to_string()];

        // Build a live BrowserState whose active tab navigated A -> B -> C and stepped back to B.
        let mut live_state = BrowserState::default();
        let tab_id = live_state.open_tab("https://alpha.test/1", true);
        live_state.tab_mut(tab_id).unwrap().pinned = true;
        live_state
            .tab_mut(tab_id)
            .unwrap()
            .update_current_nav_title("Alpha 1");
        let _ = live_state
            .tab_mut(tab_id)
            .unwrap()
            .plan_user_url_navigation("https://beta.test/2".to_string(), Language::English);
        live_state
            .tab_mut(tab_id)
            .unwrap()
            .update_current_nav_title("Beta 2");
        let _ = live_state
            .tab_mut(tab_id)
            .unwrap()
            .plan_user_url_navigation("https://gamma.test/3".to_string(), Language::English);
        live_state
            .tab_mut(tab_id)
            .unwrap()
            .update_current_nav_title("Gamma 3");
        let _ = live_state
            .tab_mut(tab_id)
            .unwrap()
            .plan_history_delta_navigation(-1);
        assert!(live_state.tabs[0].can_go_back);
        assert!(live_state.tabs[0].can_go_forward);

        // 1. With `HistoryRetention::Never`, live in-memory state keeps Back/Forward,
        //    while the persisted window snapshot strips `history` down to current page only.
        let never_settings = AppSettings {
            history_retention: HistoryRetention::Never,
            ..AppSettings::default()
        };
        let never_snap = super::build_persisted_window_session(&live_state, None, &never_settings);
        assert!(
            live_state.tabs[0].can_go_back && live_state.tabs[0].can_go_forward,
            "live in-memory tab must retain Back/Forward during current run"
        );
        assert_eq!(never_snap.tabs.len(), 1);
        assert_eq!(never_snap.tabs[0].url, "https://beta.test/2");
        assert_eq!(never_snap.tabs[0].title, "Beta 2");
        assert!(never_snap.tabs[0].pinned);
        assert!(
            never_snap.tabs[0].history.is_empty() && never_snap.tabs[0].history_index == 0,
            "persisted snapshot under HistoryRetention::Never must not write past/forward steps"
        );

        // 2. Even if an older session.cfg on disk still contains `tab_nav` chains,
        //    restoring on startup under `HistoryRetention::Never` restores only the current page.
        let full_snap =
            super::build_persisted_window_session(&live_state, None, &AppSettings::default());
        assert_eq!(full_snap.tabs[0].history.len(), 3);
        SavedSession::from_windows(vec![full_snap])
            .save_to_file(&session_path)
            .expect("write full session.cfg");

        let mut restored_never = BrowserState::default();
        populate_initial_tabs(
            &mut restored_never,
            &never_settings,
            &session_path,
            &defaults,
        );
        assert_eq!(restored_never.tabs.len(), 1);
        assert_eq!(restored_never.tabs[0].url, "https://beta.test/2");
        assert_eq!(restored_never.tabs[0].title, "Beta 2");
        assert!(restored_never.tabs[0].pinned);
        assert!(!restored_never.tabs[0].can_go_back);
        assert!(!restored_never.tabs[0].can_go_forward);
        assert_eq!(restored_never.tabs[0].nav_entries.len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fullscreen_toast_copy_builds_localized_inline_exit_sentences() {
        let en_esc = super::fullscreen_toast_copy(super::Language::English, true, Some("F11"));
        assert_eq!(en_esc.prefix, "Press Esc or ");
        assert_eq!(en_esc.action, "Exit");
        assert_eq!(en_esc.suffix, " to leave full screen");

        let ru_f11 = super::fullscreen_toast_copy(super::Language::Russian, false, Some("F11"));
        assert_eq!(ru_f11.prefix, "Нажмите F11 или ");
        assert_eq!(ru_f11.action, "Выйти");
        assert_eq!(ru_f11.suffix, ", чтобы покинуть полноэкранный режим");

        let ru_custom =
            super::fullscreen_toast_copy(super::Language::Russian, false, Some("Ctrl+Shift+F"));
        assert_eq!(ru_custom.prefix, "Нажмите Ctrl+Shift+F или ");

        let en_unbound = super::fullscreen_toast_copy(super::Language::English, false, None);
        assert_eq!(en_unbound.prefix, "Click ");
        assert_eq!(en_unbound.action, "Exit");
        let ru_unbound = super::fullscreen_toast_copy(super::Language::Russian, false, None);
        assert_eq!(ru_unbound.prefix, "Нажмите ");
        assert_eq!(ru_unbound.action, "Выйти");
    }

    #[test]
    fn shortcut_capture_state_machine_handles_recording_escape_conflict_replace_and_menu_hints() {
        use super::{
            CaptureKeyOutcome, PendingShortcutOp, ShortcutAction, ShortcutBindings,
            ShortcutEditState, confirm_pending_shortcut_conflict, record_key_during_capture,
            resolve_tab_context_menu_hints,
        };

        let mut bindings = ShortcutBindings::default();
        let mut edit = ShortcutEditState::Recording {
            action: ShortcutAction::DuplicateTab,
            replace_index: None,
        };

        // Unmodified non-function keys (such as Space or PageDown) are consumed during recording
        // without scrolling the settings page or closing recording.
        assert_eq!(
            record_key_during_capture(&mut edit, &mut bindings, false, false, false, "space"),
            CaptureKeyOutcome::ConsumedNoSave
        );
        assert!(matches!(edit, ShortcutEditState::Recording { .. }));

        // Escape cancels recording cleanly.
        assert_eq!(
            record_key_during_capture(&mut edit, &mut bindings, false, false, false, "escape"),
            CaptureKeyOutcome::ConsumedNoSave
        );
        assert_eq!(edit, ShortcutEditState::Idle);

        // Recording a free Cyrillic chord normalizes and saves immediately.
        edit = ShortcutEditState::Recording {
            action: ShortcutAction::DuplicateTab,
            replace_index: None,
        };
        assert_eq!(
            record_key_during_capture(&mut edit, &mut bindings, true, true, false, "К"),
            CaptureKeyOutcome::SavedAndChanged
        );
        assert_eq!(edit, ShortcutEditState::Idle);
        assert_eq!(
            bindings.shortcuts_for(ShortcutAction::DuplicateTab),
            &["ctrl+shift+r".to_string()]
        );

        // Recording an already-assigned shortcut transitions into Conflict without overwriting yet.
        edit = ShortcutEditState::Recording {
            action: ShortcutAction::UnloadTab,
            replace_index: None,
        };
        assert_eq!(
            record_key_during_capture(&mut edit, &mut bindings, true, false, false, "w"),
            CaptureKeyOutcome::ConsumedNoSave
        );
        assert_eq!(
            edit,
            ShortcutEditState::Conflict {
                action: ShortcutAction::UnloadTab,
                conflicting_action: ShortcutAction::CloseTab,
                pending: PendingShortcutOp::Assign {
                    replace_index: None,
                    shortcut: "ctrl+w".to_string(),
                },
            }
        );
        assert_eq!(
            bindings.shortcuts_for(ShortcutAction::CloseTab),
            &["ctrl+w".to_string(), "ctrl+f4".to_string()]
        );

        // Confirming Replace steals Ctrl+W from CloseTab -> CloseTab hint updates to Ctrl+F4,
        // and UnloadTab hint updates to Ctrl+W!
        assert!(confirm_pending_shortcut_conflict(&mut edit, &mut bindings));
        assert_eq!(edit, ShortcutEditState::Idle);
        let hints = resolve_tab_context_menu_hints(&bindings);
        assert_eq!(hints.close_tab.as_deref(), Some("Ctrl+F4"));
        assert_eq!(hints.unload_tab.as_deref(), Some("Ctrl+W"));
        assert_eq!(hints.duplicate.as_deref(), Some("Ctrl+Shift+R"));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn popup_noactivate_hook_sets_exstyle_and_returns_ma_noactivate_without_eating_clicks() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, GWL_EXSTYLE, GWLP_WNDPROC,
            GetWindowLongPtrW, MA_ACTIVATE, MA_NOACTIVATE, SendMessageW, SetWindowLongPtrW,
            WM_LBUTTONDOWN, WM_MOUSEACTIVATE, WS_EX_NOACTIVATE, WS_POPUP,
        };

        static CLICKS: AtomicUsize = AtomicUsize::new(0);

        unsafe extern "system" fn fake_gpui_wndproc(
            hwnd: HWND,
            msg: u32,
            wparam: WPARAM,
            lparam: LPARAM,
        ) -> LRESULT {
            if msg == WM_MOUSEACTIVATE {
                return MA_ACTIVATE as LRESULT;
            }
            if msg == WM_LBUTTONDOWN {
                CLICKS.fetch_add(1, Ordering::SeqCst);
                return 0;
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }

        CLICKS.store(0, Ordering::SeqCst);
        let class_static: Vec<u16> = "STATIC\0".encode_utf16().collect();
        let title: Vec<u16> = "vetra-noactivate-test\0".encode_utf16().collect();

        unsafe {
            let hwnd = CreateWindowExW(
                0,
                class_static.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                0,
                0,
                100,
                40,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            assert!(!hwnd.is_null(), "expected test popup HWND");
            let fn_ptr: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
                fake_gpui_wndproc;
            let _ = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, fn_ptr as usize as isize);

            // Calling twice must be idempotent (never self-recursing on `GWLP_WNDPROC`).
            super::ensure_noactivate_popup_hwnd(hwnd);
            super::ensure_noactivate_popup_hwnd(hwnd);

            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let ma_res = SendMessageW(hwnd, WM_MOUSEACTIVATE, 0, 0);
            let _ = SendMessageW(hwnd, WM_LBUTTONDOWN, 1, 0);
            let _ = DestroyWindow(hwnd);

            assert_ne!(
                ex_style & (WS_EX_NOACTIVATE as isize),
                0,
                "expected WS_EX_NOACTIVATE on fullscreen toast HWND"
            );
            assert_eq!(
                ma_res, MA_NOACTIVATE as LRESULT,
                "expected WM_MOUSEACTIVATE to return MA_NOACTIVATE instead of MA_ACTIVATE"
            );
            assert_eq!(
                CLICKS.load(Ordering::SeqCst),
                1,
                "expected mouse clicks to still dispatch after MA_NOACTIVATE"
            );
        }
    }

    #[test]
    fn resolve_initial_window_placement_handles_multimonitor_dpi_taskbar_and_unplugged_display() {
        use super::{
            DisplayLayoutSnapshot, SavedWindowPlacement, WindowBounds, bounds, point, px,
            resolve_initial_window_placement, size,
        };
        use gpui::DisplayId;

        let primary_id = DisplayId::new(1);
        let secondary_id = DisplayId::new(2);
        // Simulate 4K primary @ 150% DPI (logical 0..2560 x 0..1440) + 4K secondary @ 200% DPI
        // (physical x=3840..7680 => GPUI logical 1920..3840, overlapping 1920..2560!).
        let displays = vec![
            DisplayLayoutSnapshot {
                display_id: primary_id,
                uuid: Some("mon-primary".to_string()),
                bounds: bounds(point(px(0.0), px(0.0)), size(px(2560.0), px(1440.0))),
                visible_bounds: bounds(point(px(0.0), px(48.0)), size(px(2560.0), px(1392.0))),
                is_primary: true,
            },
            DisplayLayoutSnapshot {
                display_id: secondary_id,
                uuid: Some("mon-secondary".to_string()),
                bounds: bounds(point(px(1920.0), px(0.0)), size(px(1920.0), px(1080.0))),
                visible_bounds: bounds(point(px(1920.0), px(0.0)), size(px(1920.0), px(1032.0))),
                is_primary: false,
            },
        ];

        // 1. Overlapping logical coordinate (x=2000, w=1000 => center=2500 inside both 0..2560 and 1920..3840)
        // must match secondary display via `display_uuid` instead of primary!
        let on_secondary = SavedWindowPlacement::new(
            2000.0,
            60.0,
            1000.0,
            720.0,
            false,
            Some("mon-secondary".to_string()),
        )
        .unwrap();
        let resolved_sec = resolve_initial_window_placement(Some(&on_secondary), &displays, true);
        assert!(resolved_sec.display_id == Some(secondary_id));
        assert_eq!(
            resolved_sec.window_bounds,
            WindowBounds::Windowed(bounds(
                point(px(2000.0), px(60.0)),
                size(px(1000.0), px(720.0)),
            ))
        );

        // 2. Top-docked taskbar on Windows (`visible_bounds.origin.y == 48`, `bounds.origin.y == 0`):
        // Win32 workspace coordinate `y = 0` must NOT be pushed down to 48!
        let top_taskbar_win = SavedWindowPlacement::new(
            80.0,
            0.0,
            1280.0,
            900.0,
            false,
            Some("mon-primary".to_string()),
        )
        .unwrap();
        let resolved_top =
            resolve_initial_window_placement(Some(&top_taskbar_win), &displays, true);
        assert!(resolved_top.display_id == Some(primary_id));
        assert_eq!(
            resolved_top.window_bounds,
            WindowBounds::Windowed(bounds(
                point(px(80.0), px(0.0)),
                size(px(1280.0), px(900.0)),
            ))
        );

        // 3. Maximized window on secondary monitor restores as `WindowBounds::Maximized(restore_bounds)`.
        let max_secondary = SavedWindowPlacement::new(
            2100.0,
            90.0,
            1100.0,
            700.0,
            true,
            Some("mon-secondary".to_string()),
        )
        .unwrap();
        let resolved_max = resolve_initial_window_placement(Some(&max_secondary), &displays, true);
        assert!(resolved_max.display_id == Some(secondary_id));
        assert_eq!(
            resolved_max.window_bounds,
            WindowBounds::Maximized(bounds(
                point(px(2100.0), px(90.0)),
                size(px(1100.0), px(700.0)),
            ))
        );

        // 4. Unplugged monitor (`mon-unplugged` at x=5000, size=3000x2000 larger than laptop primary):
        // falls back to primary monitor, clamps size to fit primary work area (2560x1392), and clamps onto screen.
        let unplugged = SavedWindowPlacement::new(
            5000.0,
            300.0,
            3000.0,
            2000.0,
            false,
            Some("mon-unplugged".to_string()),
        )
        .unwrap();
        let resolved_unplugged =
            resolve_initial_window_placement(Some(&unplugged), &displays[..1], true);
        assert!(resolved_unplugged.display_id == Some(primary_id));
        assert_eq!(
            resolved_unplugged.window_bounds,
            WindowBounds::Windowed(bounds(
                point(px(0.0), px(0.0)),
                size(px(2560.0), px(1392.0)),
            ))
        );
    }

    #[test]
    fn tracked_window_placement_preserves_pre_fullscreen_and_pre_minimize_states() {
        use super::{SampledWindowState, SavedWindowPlacement, next_tracked_window_placement};

        let windowed =
            SavedWindowPlacement::new(220.0, 140.0, 1360.0, 860.0, false, Some("m1".to_string()))
                .unwrap();
        let tracked = next_tracked_window_placement(
            None,
            SampledWindowState::Windowed {
                bounds: (220.0, 140.0, 1360.0, 860.0),
            },
            Some("m1".to_string()),
        );
        assert_eq!(tracked, Some(windowed.clone()));

        // Entering fullscreen must keep the pre-fullscreen windowed placement untouched.
        let during_fs = next_tracked_window_placement(
            tracked.as_ref(),
            SampledWindowState::Fullscreen,
            Some("m1".to_string()),
        );
        assert_eq!(during_fs, Some(windowed.clone()));

        // Maximizing updates `maximized = true` while keeping restore bounds; entering fullscreen
        // from maximized preserves `maximized = true`.
        let maximized = next_tracked_window_placement(
            during_fs.as_ref(),
            SampledWindowState::Maximized {
                restore_bounds: (220.0, 140.0, 1360.0, 860.0),
            },
            Some("m1".to_string()),
        );
        assert_eq!(
            maximized,
            SavedWindowPlacement::new(220.0, 140.0, 1360.0, 860.0, true, Some("m1".to_string()))
        );
        let fs_from_max = next_tracked_window_placement(
            maximized.as_ref(),
            SampledWindowState::Fullscreen,
            Some("m1".to_string()),
        );
        assert_eq!(fs_from_max, maximized);

        // Minimizing from maximized (`WPF_RESTORETOMAXIMIZED`) preserves maximized + restore bounds.
        let min_from_max = next_tracked_window_placement(
            maximized.as_ref(),
            SampledWindowState::Minimized {
                restore_to_maximized: true,
                restore_bounds: Some((220.0, 140.0, 1360.0, 860.0)),
            },
            None,
        );
        assert_eq!(min_from_max, maximized);
    }

    #[test]
    fn tab_bar_layout_caps_at_max_width_shrinks_uniformly_and_overflows_without_oscillation() {
        use super::{TabBarLayoutInput, compute_tab_bar_layout};

        // 1. Few tabs (3 tabs in 1200px inner bar): each tab stays at max 240px,
        // strip wraps tightly around the 3 tabs (3*240 + 2*6 = 732px) so `+` sits right after tab 3.
        let few = compute_tab_bar_layout(TabBarLayoutInput {
            bar_inner_width_px: 1200.0,
            scale_factor: 1.0,
            live_tab_factors: &[1.0; 3],
            closing_ghosts_width_px: 0.0,
            min_tab_width_px: 80.0,
            max_tab_width_px: 240.0,
            gap_px: 6.0,
            new_tab_btn_width_px: 28.0,
            scroll_btn_width_px: 24.0,
            arrows_phase: None,
        });
        assert!(!few.is_overflowing);
        assert!(!few.show_scroll_buttons);
        assert!((few.base_tab_width_px - 240.0).abs() < 1e-3);
        assert_eq!(few.extra_device_px_tabs, 0);
        assert!((few.strip_viewport_width_px - 732.0).abs() < 1e-3);
        assert_eq!(few.max_scroll_px, 0.0);

        // 2. Medium tab count (8 tabs in 1200px inner bar):
        // avail_without_arrows = 1200 - 28 - 6 = 1166; minus 7*6=42 gaps => 1124 / 8 = 140px base
        // with +1px distributed across the first 4 tabs (4*141 + 4*140 + 42 = 1166px exact).
        let shrunk = compute_tab_bar_layout(TabBarLayoutInput {
            bar_inner_width_px: 1200.0,
            scale_factor: 1.0,
            live_tab_factors: &[1.0; 8],
            closing_ghosts_width_px: 0.0,
            min_tab_width_px: 80.0,
            max_tab_width_px: 240.0,
            gap_px: 6.0,
            new_tab_btn_width_px: 28.0,
            scroll_btn_width_px: 24.0,
            arrows_phase: None,
        });
        assert!(!shrunk.is_overflowing);
        assert!(!shrunk.show_scroll_buttons);
        assert!((shrunk.base_tab_width_px - 140.0).abs() < 1e-3);
        assert_eq!(shrunk.extra_device_px_tabs, 4);
        assert!((shrunk.strip_viewport_width_px - 1166.0).abs() < 1e-3);
        assert_eq!(shrunk.max_scroll_px, 0.0);

        // 3. Overflowing tabs (16 tabs in 1200px inner bar):
        // Clamp at min 80px, show `‹` and `›` scroll buttons, reserve `+` on the right.
        let over = compute_tab_bar_layout(TabBarLayoutInput {
            bar_inner_width_px: 1200.0,
            scale_factor: 1.0,
            live_tab_factors: &[1.0; 16],
            closing_ghosts_width_px: 0.0,
            min_tab_width_px: 80.0,
            max_tab_width_px: 240.0,
            gap_px: 6.0,
            new_tab_btn_width_px: 28.0,
            scroll_btn_width_px: 24.0,
            arrows_phase: None,
        });
        assert!(over.is_overflowing);
        assert!(over.show_scroll_buttons);
        assert!((over.base_tab_width_px - 80.0).abs() < 1e-3);
        // 1166 - 2 * (24 + 6) = 1106px viewport; content = 16*80 + 15*6 = 1370px; max_scroll = 264px.
        assert!((over.strip_viewport_width_px - 1106.0).abs() < 1e-3);
        assert!((over.max_scroll_px - 264.0).abs() < 1e-3);

        // 4. Exact overflow threshold sweep (13 tabs: min content = 13*80 + 12*6 = 1112px;
        // plus `+` 28 + 6 = 1146px): sweeping window width across 1140..=1152 must flip cleanly
        // once with positive `max_scroll_px` whenever `is_overflowing` is true.
        let mut prev_overflow = true;
        let mut transitions = 0;
        for w in 1140..=1152 {
            let l = compute_tab_bar_layout(TabBarLayoutInput {
                bar_inner_width_px: w as f32,
                scale_factor: 1.0,
                live_tab_factors: &[1.0; 13],
                closing_ghosts_width_px: 0.0,
                min_tab_width_px: 80.0,
                max_tab_width_px: 240.0,
                gap_px: 6.0,
                new_tab_btn_width_px: 28.0,
                scroll_btn_width_px: 24.0,
                arrows_phase: None,
            });
            if l.is_overflowing != prev_overflow {
                transitions += 1;
                prev_overflow = l.is_overflowing;
            }
            if l.is_overflowing {
                assert!(
                    l.max_scroll_px > 10.0,
                    "expected real scroll range at w={w}"
                );
            } else {
                assert_eq!(l.max_scroll_px, 0.0);
            }
        }
        assert_eq!(transitions, 1, "expected monotonic single threshold flip");

        // 5. Newly opening 16th tab (`factor = 0.25`) keeps `settled_max_scroll_px` at full 16-tab
        // scroll range (264px) even while its live animated width is still expanding.
        let mut opening_factors = [1.0_f32; 16];
        opening_factors[15] = 0.25;
        let opening_over = compute_tab_bar_layout(TabBarLayoutInput {
            bar_inner_width_px: 1200.0,
            scale_factor: 1.0,
            live_tab_factors: &opening_factors,
            closing_ghosts_width_px: 0.0,
            min_tab_width_px: 80.0,
            max_tab_width_px: 240.0,
            gap_px: 6.0,
            new_tab_btn_width_px: 28.0,
            scroll_btn_width_px: 24.0,
            arrows_phase: None,
        });
        assert!((opening_over.settled_max_scroll_px - 264.0).abs() < 1e-3);
    }

    #[test]
    fn reveal_tab_scroll_target_keeps_visible_tabs_steady_and_scrolls_clipped_or_new_tabs_in_view()
    {
        use super::compute_reveal_tab_scroll_target;

        // 16 tabs * 80px + 15 * 6px = 1370px content inside 1106px viewport (max_scroll = 264px).
        // Tab 2 (left = 172, right = 252) is already inside [100, 1206] -> no scroll jump.
        assert!(
            (compute_reveal_tab_scroll_target(2, 16, 80.0, 6.0, 1106.0, 100.0) - 100.0).abs()
                < 1e-3
        );

        // Newly opened tab 15 at end (left = 1290, right = 1370) scrolls flush to right edge (264.0).
        assert!(
            (compute_reveal_tab_scroll_target(15, 16, 80.0, 6.0, 1106.0, 0.0) - 264.0).abs() < 1e-3
        );

        // Activating tab 1 on the left (left = 86) while scrolled to 264 scrolls left to 86.0.
        assert!(
            (compute_reveal_tab_scroll_target(1, 16, 80.0, 6.0, 1106.0, 264.0) - 86.0).abs() < 1e-3
        );
    }

    #[test]
    fn theme_min_tab_width_and_compact_chrome_adapt_to_custom_css_padding_borders_and_gaps() {
        use super::{resolve_tab_compact_chrome, resolve_theme_min_tab_width_px};
        use vetra_core::style::parse_stylesheet;

        let default_sheet = parse_stylesheet(include_str!("../../../assets/default_theme.css"))
            .expect("parse default_theme.css");
        // Default `.tab`: padding 9+6=15px, border 1+1=2px, icon 16px, gap 6px, close 18px => 57px.
        assert_eq!(resolve_theme_min_tab_width_px(&default_sheet), 57);

        // Wide tab (160px, default theme): shows title and close button (no snowflake icon).
        let wide = resolve_tab_compact_chrome(160.0, 17.0, 6.0, 13.0);
        assert!(wide.show_title);

        // Default min width (80px, default theme): title + `×` fit cleanly.
        let default_min = resolve_tab_compact_chrome(80.0, 17.0, 6.0, 13.0);
        assert!(default_min.show_title);

        // At default theme's 57px floor: `×` always stays visible while title hides cleanly so no
        // second 6px gap overflows the tab box.
        let floor_default = resolve_tab_compact_chrome(57.0, 17.0, 6.0, 13.0);
        assert!(!floor_default.show_title);

        // Wide custom theme: padding 20+20=40px, border 2+2=4px, gap 10px => 44 + 16 + 10 + 18 = 88px.
        let wide_sheet = parse_stylesheet(
            ".tab { padding: 6px 20px; border: 2px solid #445566; gap: 10px; font-size: 15px; }",
        )
        .expect("parse wide theme");
        assert_eq!(resolve_theme_min_tab_width_px(&wide_sheet), 88);
        // At 96px in the wide theme, adding a title (+10px second gap + text) would clip `×`, so
        // `show_title` stays false until there is real room (>= 111px).
        let wide_at_96 = resolve_tab_compact_chrome(96.0, 44.0, 10.0, 15.0);
        assert!(!wide_at_96.show_title);
        let wide_at_116 = resolve_tab_compact_chrome(116.0, 44.0, 10.0, 15.0);
        assert!(wide_at_116.show_title);

        // Active-state thicker border is accounted for so activating a min-width tab never clips `×`.
        let active_border_sheet = parse_stylesheet(
            ".tab { padding: 4px 8px; border: 1px solid #222; } .active { border: 3px solid #fff; }",
        )
        .expect("parse active border theme");
        // padding 16px + active border 6px + icon 16px + gap 6px + close 18px = 62px.
        assert_eq!(resolve_theme_min_tab_width_px(&active_border_sheet), 62);

        // Explicit CSS `min-width` raises the floor when larger than icon + close geometry.
        let css_min_sheet =
            parse_stylesheet(".tab { padding: 4px 6px; min-width: 92px; }").expect("css min");
        assert_eq!(resolve_theme_min_tab_width_px(&css_min_sheet), 92);

        // Compact custom theme without `.active` inherits 1px fallback active border (48px),
        // and drops to 46px when `.active` also zeroes its border.
        let compact_fallback_active =
            parse_stylesheet(".tab { padding: 2px 4px; border: 0px solid #000; gap: 4px; }")
                .expect("parse compact theme");
        assert_eq!(resolve_theme_min_tab_width_px(&compact_fallback_active), 48);

        let compact_borderless = parse_stylesheet(
            ".tab { padding: 2px 4px; border: 0px solid #000; gap: 4px; } .active { border: 0px solid #000; }",
        )
        .expect("parse borderless compact theme");
        assert_eq!(resolve_theme_min_tab_width_px(&compact_borderless), 46);

        // User override changing only `.tab` padding/radius also keeps `#new-tab-btn` height-aligned
        // unless `#new-tab-btn` itself was explicitly overridden by the user.
        let custom_tab_pad = vetra_core::style::parse_theme_with_defaults(
            ".tab { padding: 7px 14px; border-radius: 9px; }",
        )
        .expect("layered custom tab padding");
        let aligned_plus = super::resolve_new_tab_btn_style(&custom_tab_pad).base;
        assert_eq!(aligned_plus.padding, Some(vetra_core::Edges::uniform(7.0)));
        assert_eq!(aligned_plus.border_radius, Some(9.0));

        // Missing or empty `theme.css` on disk still loads the full built-in default theme (57px floor).
        let missing_path =
            std::env::temp_dir().join(format!("vetra-missing-theme-{}.css", std::process::id()));
        let _ = std::fs::remove_file(&missing_path);
        let fallback_sheet = super::load_stylesheet_file(&missing_path);
        assert_eq!(resolve_theme_min_tab_width_px(&fallback_sheet), 57);
    }

    #[test]
    fn tab_bar_device_pixel_widths_never_clip_last_tab_across_dpi_scales_and_arrow_animations() {
        use super::{TabBarLayoutInput, compute_tab_bar_layout, gpui_round_to_device_px};

        for scale_factor in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
            for n in [1_usize, 3, 7, 14, 19, 20, 24] {
                let factors = vec![1.0_f32; n];
                // Sweep widths around the exact `66.51px * 20` fractional-rounding trap and beyond.
                for bar_w_step in [760, 985, 1117, 1364, 1365, 1366, 1483, 1620] {
                    let bar_inner_width_px = bar_w_step as f32 / scale_factor.min(1.25);
                    for arrows_phase in [0.0_f32, 0.35, 0.75, 1.0] {
                        let layout = compute_tab_bar_layout(TabBarLayoutInput {
                            bar_inner_width_px,
                            scale_factor,
                            live_tab_factors: &factors,
                            closing_ghosts_width_px: 0.0,
                            min_tab_width_px: 66.0,
                            max_tab_width_px: 240.0,
                            gap_px: 6.0,
                            new_tab_btn_width_px: 32.0,
                            scroll_btn_width_px: 24.0,
                            arrows_phase: Some(arrows_phase),
                        });

                        let gap_dp = gpui_round_to_device_px(layout.snapped_gap_px, scale_factor);
                        let viewport_dp =
                            gpui_round_to_device_px(layout.strip_viewport_width_px, scale_factor);
                        let content_dp: f32 = (0..n)
                            .map(|idx| {
                                gpui_round_to_device_px(
                                    layout.tab_width_for_index(idx),
                                    scale_factor,
                                )
                            })
                            .sum::<f32>()
                            + (n.saturating_sub(1) as f32) * gap_dp;

                        if !layout.is_scrollable {
                            assert!(
                                (content_dp - viewport_dp).abs() < 1e-3,
                                "non-scrollable tabs overflowed or left a gap at sf={scale_factor}, n={n}, bar={bar_inner_width_px}, phase={arrows_phase}: content_dp={content_dp} vs viewport_dp={viewport_dp}"
                            );
                        }

                        let bar_dp = gpui_round_to_device_px(bar_inner_width_px, scale_factor);
                        let new_tab_dp = gpui_round_to_device_px(32.0, scale_factor);
                        let arrow_slots_dp = if layout.show_scroll_buttons {
                            2.0 * gpui_round_to_device_px(layout.arrow_slot_width_px, scale_factor)
                        } else {
                            0.0
                        };
                        assert!(
                            viewport_dp + arrow_slots_dp + gap_dp + new_tab_dp <= bar_dp + 1e-3,
                            "tab bar children exceeded #tab-bar inner width at sf={scale_factor}, n={n}, bar={bar_inner_width_px}, phase={arrows_phase}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn closing_ghost_keeps_plus_button_stationary_with_exact_device_pixel_budget() {
        use super::{
            TabBarLayoutInput, compute_tab_bar_layout, gpui_round_half_toward_zero,
            gpui_round_to_device_px,
        };

        for scale_factor in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
            for n in [7_usize, 11, 14] {
                let factors = vec![1.0_f32; n];
                let bar_inner_width_px = 1100.0;
                let gap_px = 6.0;
                let new_tab_btn_width_px = 28.0;
                let min_tab_width_px = 57.0;
                let max_tab_width_px = 240.0;

                let gap_dp = gpui_round_to_device_px(gap_px, scale_factor);
                let bar_dp = (bar_inner_width_px * scale_factor + 1e-4).floor();
                let new_tab_dp = gpui_round_to_device_px(new_tab_btn_width_px, scale_factor);
                let avail_strip_dp = bar_dp - new_tab_dp - gap_dp;

                for ghost_step in 1..=12 {
                    let ghost_dp =
                        gpui_round_half_toward_zero((ghost_step as f32 * 9.0) * scale_factor);
                    let layout = compute_tab_bar_layout(TabBarLayoutInput {
                        bar_inner_width_px,
                        scale_factor,
                        live_tab_factors: &factors,
                        closing_ghosts_width_px: ghost_dp / scale_factor,
                        min_tab_width_px,
                        max_tab_width_px,
                        gap_px,
                        new_tab_btn_width_px,
                        scroll_btn_width_px: 24.0,
                        arrows_phase: Some(0.0),
                    });

                    if layout.is_overflowing {
                        continue;
                    }
                    let max_w_dp = gpui_round_to_device_px(max_tab_width_px, scale_factor);
                    let base_dp = gpui_round_to_device_px(layout.base_tab_width_px, scale_factor);
                    if base_dp >= max_w_dp {
                        continue;
                    }

                    let viewport_dp =
                        gpui_round_to_device_px(layout.strip_viewport_width_px, scale_factor);
                    let content_dp: f32 = (0..n)
                        .map(|idx| {
                            gpui_round_to_device_px(layout.tab_width_for_index(idx), scale_factor)
                        })
                        .sum::<f32>()
                        + (n.saturating_sub(1) as f32) * gap_dp
                        + ghost_dp;

                    assert!(
                        (viewport_dp - avail_strip_dp).abs() < 1e-3,
                        "plus button drifted during close animation at sf={scale_factor}, n={n}, ghost_dp={ghost_dp}: viewport_dp={viewport_dp} vs avail_strip_dp={avail_strip_dp}"
                    );
                    assert!(
                        (content_dp - viewport_dp).abs() < 1e-3,
                        "tab widths + ghost drifted from viewport at sf={scale_factor}, n={n}, ghost_dp={ghost_dp}: content_dp={content_dp} vs viewport_dp={viewport_dp}"
                    );
                }
            }
        }
    }

    #[test]
    fn opening_tab_keeps_plus_button_stationary_with_exact_device_pixel_budget() {
        use super::{
            TabBarLayoutInput, compute_tab_bar_layout, gpui_round_half_toward_zero,
            gpui_round_to_device_px,
        };

        for scale_factor in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
            for n in [7_usize, 11, 14] {
                let bar_inner_width_px = 1100.0;
                let gap_px = 6.0;
                let new_tab_btn_width_px = 28.0;
                let min_tab_width_px = 57.0;
                let max_tab_width_px = 240.0;

                let gap_dp = gpui_round_to_device_px(gap_px, scale_factor);
                let bar_dp = (bar_inner_width_px * scale_factor + 1e-4).floor();
                let new_tab_dp = gpui_round_to_device_px(new_tab_btn_width_px, scale_factor);
                let avail_strip_dp = bar_dp - new_tab_dp - gap_dp;
                let max_w_dp = gpui_round_to_device_px(max_tab_width_px, scale_factor);

                for opening_idx in [0_usize, n / 2, n - 1] {
                    for step in 1..=10 {
                        let f = (step as f32) * 0.095;
                        let mut factors = vec![1.0_f32; n];
                        factors[opening_idx] = f;

                        let layout = compute_tab_bar_layout(TabBarLayoutInput {
                            bar_inner_width_px,
                            scale_factor,
                            live_tab_factors: &factors,
                            closing_ghosts_width_px: 0.0,
                            min_tab_width_px,
                            max_tab_width_px,
                            gap_px,
                            new_tab_btn_width_px,
                            scroll_btn_width_px: 24.0,
                            arrows_phase: Some(0.0),
                        });

                        if layout.is_overflowing {
                            continue;
                        }
                        let base_dp =
                            gpui_round_to_device_px(layout.base_tab_width_px, scale_factor);
                        if base_dp >= max_w_dp {
                            continue;
                        }

                        let viewport_dp =
                            gpui_round_to_device_px(layout.strip_viewport_width_px, scale_factor);
                        let mut remaining_extra = layout.extra_device_px_tabs;
                        let mut content_dp = (n.saturating_sub(1) as f32) * gap_dp;
                        for &tab_f in &factors {
                            if tab_f >= 0.999 {
                                let extra = if remaining_extra > 0 {
                                    remaining_extra -= 1;
                                    1.0
                                } else {
                                    0.0
                                };
                                content_dp += base_dp + extra;
                            } else {
                                content_dp += gpui_round_half_toward_zero(base_dp * tab_f);
                                content_dp += gpui_round_half_toward_zero(-gap_dp * (1.0 - tab_f));
                            }
                        }

                        assert!(
                            (viewport_dp - avail_strip_dp).abs() < 1e-3,
                            "plus button drifted during open animation at sf={scale_factor}, n={n}, idx={opening_idx}, f={f:.2}: viewport_dp={viewport_dp} vs avail_strip_dp={avail_strip_dp}"
                        );
                        assert!(
                            (content_dp - viewport_dp).abs() < 1e-3,
                            "tab widths drifted from viewport during open at sf={scale_factor}, n={n}, idx={opening_idx}, f={f:.2}: content_dp={content_dp} vs viewport_dp={viewport_dp}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn clicking_active_tab_keeps_color_steady_without_press_flash() {
        use super::configure_tab_motion;
        use crate::motion::{InteractiveMotion, InteractiveMotionState, MotionFrame};
        use crate::style_bridge::{
            apply_animated_interactive_style, resolve_css_motion_springs, resolve_interactive_style,
        };
        use gpui::{Styled, div};
        use std::time::{Duration, Instant};
        use vetra_core::style::parse_stylesheet;

        let sheet = parse_stylesheet(include_str!("../../../assets/default_theme.css"))
            .expect("parse default_theme.css");
        let inactive_style = resolve_interactive_style(&sheet, None, &["tab"]);
        let active_style = resolve_interactive_style(&sheet, None, &["tab", "active"]);
        let (hover_spring, active_spring) = resolve_css_motion_springs(&inactive_style.base);

        let mut rest_active_el = apply_animated_interactive_style(
            div(),
            &inactive_style,
            Some(&active_style),
            MotionFrame {
                hover: 1.0,
                press: 0.0,
                active: 1.0,
            },
        );
        let rest_bg = rest_active_el.style().background.clone();
        let rest_fg = rest_active_el.style().text.color;
        let rest_border = rest_active_el.style().border_color;

        let t0 = Instant::now();
        let tab_motion = configure_tab_motion(
            InteractiveMotion::new(("tab", 1_u64), |_| div()),
            true,
            hover_spring,
            active_spring,
        );
        let mut state = InteractiveMotionState::new(true, t0);

        // Hover onto the already-active tab and settle hover=1.0 across normal 16ms frames.
        assert!(InteractiveMotion::handle_pointer_down(
            false,
            state.flags(),
            true
        ));
        let mut now = t0;
        let mut settled_hover_frame = MotionFrame::default();
        for _ in 0..16 {
            now += Duration::from_millis(16);
            let (f, _) = tab_motion.step_state(&mut state, now, false);
            settled_hover_frame = f;
        }
        assert!((settled_hover_frame.hover - 1.0).abs() < 1e-3);
        assert_eq!(settled_hover_frame.press, 0.0);
        assert!((settled_hover_frame.active - 1.0).abs() < 1e-3);

        // Left-clicking an already-active hovered tab must not trigger press state, extra animation
        // frames, or any background/text/border color shift across mouse-down, hold, and mouse-up.
        let changed_on_down =
            InteractiveMotion::handle_pointer_down(tab_motion.is_pressable(), state.flags(), true);
        assert!(
            !changed_on_down,
            "clicking an already-hovered active tab should not trigger press repaint"
        );

        for step_ms in [16_u64, 32, 64] {
            now += Duration::from_millis(step_ms);
            let (frame, all_settled) = tab_motion.step_state(&mut state, now, false);
            assert_eq!(frame.press, 0.0, "active tab must never accumulate press");
            assert!(
                all_settled,
                "active tab click must stay settled without animation frames"
            );
            let mut el = apply_animated_interactive_style(
                div(),
                &inactive_style,
                Some(&active_style),
                frame,
            );
            assert_eq!(el.style().background, rest_bg);
            assert_eq!(el.style().text.color, rest_fg);
            assert_eq!(el.style().border_color, rest_border);
        }

        let changed_on_up = InteractiveMotion::handle_pointer_up(state.flags(), true);
        assert!(!changed_on_up);

        // Moving cursor onto or off an active tab without custom `.active:hover` keeps its surface
        // bitwise-identical across intermediate hover spring frames too.
        for hover_t in [0.0_f32, 0.25, 0.5, 0.75, 1.0] {
            let mut mid_hover_el = apply_animated_interactive_style(
                div(),
                &inactive_style,
                Some(&active_style),
                MotionFrame {
                    hover: hover_t,
                    press: 0.0,
                    active: 1.0,
                },
            );
            assert_eq!(mid_hover_el.style().background, rest_bg);
            assert_eq!(mid_hover_el.style().text.color, rest_fg);
            assert_eq!(mid_hover_el.style().border_color, rest_border);
        }

        // Clicking an inactive hovered tab activates it smoothly without press-tint overshoot.
        let mut inact_state = InteractiveMotionState::new(false, t0);
        let inact_tab = configure_tab_motion(
            InteractiveMotion::new(("tab", 2_u64), |_| div()),
            false,
            hover_spring,
            active_spring,
        );
        assert!(InteractiveMotion::handle_pointer_down(
            inact_tab.is_pressable(),
            inact_state.flags(),
            true
        ));
        let mut t_inact = t0;
        for _ in 0..16 {
            t_inact += Duration::from_millis(16);
            let _ = inact_tab.step_state(&mut inact_state, t_inact, false);
        }
        // `on_mouse_down` switches `is_active` to true; `press` stays 0.0 throughout activation.
        let activating_tab = configure_tab_motion(
            InteractiveMotion::new(("tab", 2_u64), |_| div()),
            true,
            hover_spring,
            active_spring,
        );
        let (mid_act_frame, mid_act_settled) =
            activating_tab.step_state(&mut inact_state, t_inact + Duration::from_millis(32), false);
        assert_eq!(mid_act_frame.press, 0.0);
        assert!(mid_act_frame.active > 0.05 && mid_act_frame.active < 0.99);
        assert!(!mid_act_settled);

        // Regular chrome action buttons still animate tactile press feedback on click.
        let action_btn = InteractiveMotion::new("nav-reload", |_| div());
        let mut btn_state = InteractiveMotionState::new(false, t0);
        assert!(InteractiveMotion::handle_pointer_down(
            action_btn.is_pressable(),
            btn_state.flags(),
            true
        ));
        let (btn_frame, btn_settled) =
            action_btn.step_state(&mut btn_state, t0 + Duration::from_millis(40), false);
        assert!(btn_frame.press > 0.1, "action button must still press");
        assert!(!btn_settled);
    }

    #[test]
    fn repeated_click_on_active_tab_and_background_tab_close_skip_redundant_activation() {
        use super::TabSwitchCtx;
        use crate::widgets::SelectState;
        use raw_window_handle::RawWindowHandle;
        use std::cell::Cell;
        use vetra_core::{
            BrowserCommand, BrowserState, ScriptEngine, ScriptLogLevel, TabId, TextInputState,
        };
        use vetra_engine::{EngineBuildInfo, EngineError, EngineEvent, ViewportRect, WebEngine};

        #[derive(Default)]
        struct CountingEngine {
            ensure_calls: Cell<usize>,
            set_active_calls: Cell<usize>,
            unload_calls: Cell<usize>,
        }

        impl WebEngine for CountingEngine {
            fn backend_name(&self) -> &'static str {
                "counting-test"
            }
            fn build_info(&self) -> EngineBuildInfo {
                EngineBuildInfo {
                    display_name: "Test".to_string(),
                    source_label: None,
                    source_url: None,
                }
            }
            fn attach_host(
                &self,
                _handle: RawWindowHandle,
                _viewport: ViewportRect,
            ) -> Result<(), EngineError> {
                Ok(())
            }
            fn ensure_tab_loaded(&self, _tab_id: TabId, _url: &str) -> Result<(), EngineError> {
                self.ensure_calls.set(self.ensure_calls.get() + 1);
                Ok(())
            }
            fn set_active_tab(&self, _tab_id: Option<TabId>) -> Result<(), EngineError> {
                self.set_active_calls.set(self.set_active_calls.get() + 1);
                Ok(())
            }
            fn set_viewport(&self, _rect: ViewportRect) -> Result<(), EngineError> {
                Ok(())
            }
            fn navigate(&self, _tab_id: TabId, _url: &str) -> Result<(), EngineError> {
                Ok(())
            }
            fn go_back(&self, _tab_id: TabId) -> Result<(), EngineError> {
                Ok(())
            }
            fn go_forward(&self, _tab_id: TabId) -> Result<(), EngineError> {
                Ok(())
            }
            fn reload(&self, _tab_id: TabId) -> Result<(), EngineError> {
                Ok(())
            }
            fn unload_tab(&self, _tab_id: TabId) -> Result<(), EngineError> {
                self.unload_calls.set(self.unload_calls.get() + 1);
                Ok(())
            }
            fn tick(&self) {}
            fn drain_events(&self) -> Vec<EngineEvent> {
                Vec::new()
            }
            fn shutdown(&self) {}
        }

        let mut state = BrowserState::default();
        let t1 = state.open_tab("https://one.example", true);
        let t2 = state.open_tab("https://two.example", false);
        let t3 = state.open_tab("https://three.example", false);
        let mut select_state = SelectState::default();
        let mut address_input = TextInputState::new("https://one.example");
        let mut address_focused = false;
        let mut address_dragging = false;
        let pending_reveal_tab = Cell::new(None);
        let engine = CountingEngine::default();
        let mut se = ScriptEngine::new().expect("script engine");
        se.load_script(
            r#"vetra.on("tab_activated", (tabId) => { vetra.log(`Activated tab #${tabId}`); });"#,
        )
        .expect("load custom tab_activated listener");
        let mut script_engine = Some(se);

        // 1. Real switch from Tab 1 to Tab 2 activates Tab 2, updates URL, syncs engine, and emits script event once.
        let out_switch = TabSwitchCtx {
            state: &mut state,
            select_state: &mut select_state,
            address_input: &mut address_input,
            address_focused: &mut address_focused,
            address_dragging: &mut address_dragging,
            pending_reveal_tab: &pending_reveal_tab,
            engine: &engine,
            host_attached: true,
            script_engine: &mut script_engine,
        }
        .activate(t2);
        assert!(out_switch.switched);
        assert!(out_switch.needs_notify);
        assert_eq!(address_input.text(), "https://two.example");
        assert_eq!(pending_reveal_tab.get(), Some(t2));
        assert_eq!(engine.ensure_calls.get(), 1);
        assert_eq!(engine.set_active_calls.get(), 1);
        assert_eq!(
            out_switch.script_commands,
            vec![BrowserCommand::Log {
                level: ScriptLogLevel::Info,
                message: format!("Activated tab #{}", t2.0)
            }]
        );

        // 2. User types an unsubmitted draft in the address bar and clicks the already-active Tab 2:
        //    unfocuses address bar without wiping the draft, without engine IPC, and without script_log spam.
        pending_reveal_tab.set(None);
        address_input.set_text("https://draft.example".to_string());
        address_focused = true;
        let out_repeat_with_focus = TabSwitchCtx {
            state: &mut state,
            select_state: &mut select_state,
            address_input: &mut address_input,
            address_focused: &mut address_focused,
            address_dragging: &mut address_dragging,
            pending_reveal_tab: &pending_reveal_tab,
            engine: &engine,
            host_attached: true,
            script_engine: &mut script_engine,
        }
        .activate(t2);
        assert!(
            !out_repeat_with_focus.switched,
            "clicking already-active tab must not re-run tab switch"
        );
        assert!(
            out_repeat_with_focus.needs_notify,
            "unfocusing address bar still repaints chrome once"
        );
        assert!(!address_focused);
        assert_eq!(
            address_input.text(),
            "https://draft.example",
            "clicking active tab must not wipe unsubmitted address-bar draft"
        );
        assert_eq!(pending_reveal_tab.get(), None);
        assert_eq!(engine.ensure_calls.get(), 1);
        assert_eq!(engine.set_active_calls.get(), 1);
        assert!(out_repeat_with_focus.script_commands.is_empty());

        // 3. Repeated click on already-active Tab 2 with no open dropdown and no address focus is a pure 0-work no-op.
        let out_idle_repeat = TabSwitchCtx {
            state: &mut state,
            select_state: &mut select_state,
            address_input: &mut address_input,
            address_focused: &mut address_focused,
            address_dragging: &mut address_dragging,
            pending_reveal_tab: &pending_reveal_tab,
            engine: &engine,
            host_attached: true,
            script_engine: &mut script_engine,
        }
        .activate(t2);
        assert!(!out_idle_repeat.switched);
        assert!(
            !out_idle_repeat.needs_notify,
            "repeated click with nothing focused must not schedule a window redraw"
        );
        assert_eq!(engine.ensure_calls.get(), 1);
        assert_eq!(engine.set_active_calls.get(), 1);
        assert!(out_idle_repeat.script_commands.is_empty());

        // 4. Closing inactive background Tab 1 while Tab 2 is active does not re-activate Tab 2,
        //    does not wipe address-bar draft, and does not emit `Activated tab #2`.
        let out_bg_close = TabSwitchCtx {
            state: &mut state,
            select_state: &mut select_state,
            address_input: &mut address_input,
            address_focused: &mut address_focused,
            address_dragging: &mut address_dragging,
            pending_reveal_tab: &pending_reveal_tab,
            engine: &engine,
            host_attached: true,
            script_engine: &mut script_engine,
        }
        .close_and_sync(t1)
        .expect("tabs remain");
        assert!(!out_bg_close.switched);
        assert!(out_bg_close.needs_notify);
        assert_eq!(engine.unload_calls.get(), 1);
        assert_eq!(engine.ensure_calls.get(), 1);
        assert_eq!(engine.set_active_calls.get(), 1);
        assert_eq!(address_input.text(), "https://draft.example");
        assert!(out_bg_close.script_commands.is_empty());

        // 5. Closing active Tab 2 switches cleanly to Tab 3, reveals Tab 3, updates URL, and emits event once.
        let out_active_close = TabSwitchCtx {
            state: &mut state,
            select_state: &mut select_state,
            address_input: &mut address_input,
            address_focused: &mut address_focused,
            address_dragging: &mut address_dragging,
            pending_reveal_tab: &pending_reveal_tab,
            engine: &engine,
            host_attached: true,
            script_engine: &mut script_engine,
        }
        .close_and_sync(t2)
        .expect("tab 3 remains");
        assert!(out_active_close.switched);
        assert!(out_active_close.needs_notify);
        assert_eq!(state.active_tab, Some(t3));
        assert_eq!(pending_reveal_tab.get(), Some(t3));
        assert_eq!(address_input.text(), "https://three.example");
        assert_eq!(engine.unload_calls.get(), 2);
        assert_eq!(engine.ensure_calls.get(), 2);
        assert_eq!(engine.set_active_calls.get(), 2);
        assert_eq!(
            out_active_close.script_commands,
            vec![BrowserCommand::Log {
                level: ScriptLogLevel::Info,
                message: format!("Activated tab #{}", t3.0)
            }]
        );
    }

    #[test]
    fn default_init_js_is_silent_and_tab_switch_logs_at_debug_not_info() {
        use super::*;
        use raw_window_handle::RawWindowHandle;

        #[derive(Default)]
        struct NoopEngine;
        impl WebEngine for NoopEngine {
            fn backend_name(&self) -> &'static str {
                "noop"
            }
            fn attach_host(
                &self,
                _parent: RawWindowHandle,
                _rect: ViewportRect,
            ) -> Result<(), vetra_engine::EngineError> {
                Ok(())
            }
            fn set_viewport(&self, _rect: ViewportRect) -> Result<(), vetra_engine::EngineError> {
                Ok(())
            }
            fn ensure_tab_loaded(
                &self,
                _tab: TabId,
                _initial_url: &str,
            ) -> Result<(), vetra_engine::EngineError> {
                Ok(())
            }
            fn navigate(&self, _tab: TabId, _url: &str) -> Result<(), vetra_engine::EngineError> {
                Ok(())
            }
            fn reload(&self, _tab: TabId) -> Result<(), vetra_engine::EngineError> {
                Ok(())
            }
            fn go_back(&self, _tab: TabId) -> Result<(), vetra_engine::EngineError> {
                Ok(())
            }
            fn go_forward(&self, _tab: TabId) -> Result<(), vetra_engine::EngineError> {
                Ok(())
            }
            fn set_active_tab(&self, _tab: Option<TabId>) -> Result<(), vetra_engine::EngineError> {
                Ok(())
            }
            fn unload_tab(&self, _tab: TabId) -> Result<(), vetra_engine::EngineError> {
                Ok(())
            }
            fn tick(&self) {}
            fn drain_events(&self) -> Vec<EngineEvent> {
                Vec::new()
            }
            fn shutdown(&self) {}
        }

        struct MessageVisitor(String);
        impl tracing::field::Visit for MessageVisitor {
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                if field.name() == "message" {
                    self.0 = format!("{value:?}");
                }
            }
        }

        struct CaptureSubscriber {
            events: Arc<Mutex<Vec<(tracing::Level, String)>>>,
        }
        impl tracing::Subscriber for CaptureSubscriber {
            fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
                metadata.target().starts_with("vetra")
            }
            fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
                tracing::span::Id::from_u64(1)
            }
            fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}
            fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {
            }
            fn event(&self, event: &tracing::Event<'_>) {
                if !self.enabled(event.metadata()) {
                    return;
                }
                let mut visitor = MessageVisitor(String::new());
                event.record(&mut visitor);
                self.events
                    .lock()
                    .expect("events lock")
                    .push((*event.metadata().level(), visitor.0));
            }
            fn enter(&self, _span: &tracing::span::Id) {}
            fn exit(&self, _span: &tracing::span::Id) {}
        }

        let mut se = ScriptEngine::new().expect("script engine");
        let startup_cmds = se
            .load_script(include_str!("../../../assets/default_init.js"))
            .expect("load default_init.js");
        assert!(
            startup_cmds.is_empty(),
            "default_init.js must not emit startup commands, got {startup_cmds:?}"
        );
        let tab_cmds = se
            .emit_event(BrowserEvent::TabActivated(1))
            .expect("emit tab_activated");
        assert!(
            tab_cmds.is_empty(),
            "default_init.js must not spam script_log on tab_activated, got {tab_cmds:?}"
        );

        let mut state = BrowserState::default();
        let _t1 = state.open_tab("https://one.example", true);
        let t2 = state.open_tab("https://two.example", false);
        let mut select_state = SelectState::default();
        let mut address_input = TextInputState::new("https://one.example");
        let mut address_focused = false;
        let mut address_dragging = false;
        let pending_reveal_tab = Cell::new(None);
        let engine = NoopEngine;
        let mut script_engine = Some(se);

        let events = Arc::new(Mutex::new(Vec::new()));
        let subscriber = CaptureSubscriber {
            events: events.clone(),
        };

        tracing::subscriber::with_default(subscriber, || {
            tracing::callsite::rebuild_interest_cache();
            let out = TabSwitchCtx {
                state: &mut state,
                select_state: &mut select_state,
                address_input: &mut address_input,
                address_focused: &mut address_focused,
                address_dragging: &mut address_dragging,
                pending_reveal_tab: &pending_reveal_tab,
                engine: &engine,
                host_attached: true,
                script_engine: &mut script_engine,
            }
            .activate(t2);
            assert!(out.switched);
            assert!(out.script_commands.is_empty());

            let captured = events.lock().expect("events lock").clone();
            assert!(
                !captured.iter().any(|(lvl, _)| *lvl <= tracing::Level::INFO),
                "switching tabs must not emit INFO/WARN/ERROR logs, got {captured:?}"
            );
            assert!(
                captured.iter().any(
                    |(lvl, msg)| *lvl == tracing::Level::DEBUG && msg.contains("Activated tab")
                ),
                "switching tabs must emit a DEBUG 'Activated tab' log, got {captured:?}"
            );

            events.lock().expect("events lock").clear();
            let repeat = TabSwitchCtx {
                state: &mut state,
                select_state: &mut select_state,
                address_input: &mut address_input,
                address_focused: &mut address_focused,
                address_dragging: &mut address_dragging,
                pending_reveal_tab: &pending_reveal_tab,
                engine: &engine,
                host_attached: true,
                script_engine: &mut script_engine,
            }
            .activate(t2);
            assert!(!repeat.switched);
            assert!(
                events.lock().expect("events lock").is_empty(),
                "clicking already-active tab must not emit any log events"
            );
        });
    }

    #[test]
    fn emit_script_log_dispatches_each_script_level_to_matching_tracing_level() {
        use super::*;

        struct ScriptLogVisitor(String);
        impl tracing::field::Visit for ScriptLogVisitor {
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                if field.name() == "script_log" {
                    self.0 = format!("{value:?}");
                }
            }
            fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
                if field.name() == "script_log" {
                    self.0 = value.to_string();
                }
            }
        }

        struct ScriptLogSubscriber {
            events: Arc<Mutex<Vec<(tracing::Level, String)>>>,
        }
        impl tracing::Subscriber for ScriptLogSubscriber {
            fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
                metadata.target().starts_with("vetra")
            }
            fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
                tracing::span::Id::from_u64(1)
            }
            fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}
            fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {
            }
            fn event(&self, event: &tracing::Event<'_>) {
                if !self.enabled(event.metadata()) {
                    return;
                }
                let mut visitor = ScriptLogVisitor(String::new());
                event.record(&mut visitor);
                self.events
                    .lock()
                    .expect("events lock")
                    .push((*event.metadata().level(), visitor.0));
            }
            fn enter(&self, _span: &tracing::span::Id) {}
            fn exit(&self, _span: &tracing::span::Id) {}
        }

        let events = Arc::new(Mutex::new(Vec::new()));
        let subscriber = ScriptLogSubscriber {
            events: events.clone(),
        };

        tracing::subscriber::with_default(subscriber, || {
            tracing::callsite::rebuild_interest_cache();
            emit_script_log(ScriptLogLevel::Trace, "t-msg");
            emit_script_log(ScriptLogLevel::Debug, "d-msg");
            emit_script_log(ScriptLogLevel::Info, "i-msg");
            emit_script_log(ScriptLogLevel::Warn, "w-msg");
            emit_script_log(ScriptLogLevel::Error, "e-msg");
        });

        let captured = events.lock().expect("events lock").clone();
        assert_eq!(
            captured,
            vec![
                (tracing::Level::TRACE, "t-msg".to_string()),
                (tracing::Level::DEBUG, "d-msg".to_string()),
                (tracing::Level::INFO, "i-msg".to_string()),
                (tracing::Level::WARN, "w-msg".to_string()),
                (tracing::Level::ERROR, "e-msg".to_string()),
            ]
        );
    }

    #[test]
    fn unloaded_tabs_use_unloaded_css_class_have_no_snowflake_glyph_and_hydrate_cached_favicons() {
        use super::*;
        use vetra_core::{FaviconCache, SavedSession, SavedTab};

        // 1. Snowflake icon is completely removed from the icon set.
        assert!(
            !IconGlyph::ALL
                .iter()
                .any(|g| g.cache_key().contains("snowflake")),
            "snowflake glyph must be removed"
        );

        // 2. Unloaded tab emits `.tab.unloaded` CSS classes instead of `.tab.discarded`.
        let dir = std::env::temp_dir().join(format!(
            "vetra-ui-unloaded-favicons-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let session_path = dir.join("session.cfg");
        let favicons_path = dir.join("favicons.cache");

        let alpha_png: Arc<[u8]> = Arc::from(vec![0x89, b'P', b'N', b'G', 10, 20, 30]);
        let mut fav_cache = FaviconCache::new();
        let _ = fav_cache.insert("https://alpha.test/page", alpha_png.clone());
        fav_cache
            .save_to_file(&favicons_path)
            .expect("save favicons.cache");

        let saved = SavedSession {
            tabs: vec![
                SavedTab::new("https://alpha.test/page", "Alpha", false),
                SavedTab::new("https://beta.test/active", "Beta", false),
                SavedTab::new("vetra://settings", "Settings", false),
            ],
            active_index: 1,
            window: None,
            additional_windows: Vec::new(),
        };
        saved.save_to_file(&session_path).expect("save session.cfg");

        let mut state = BrowserState::default();
        populate_initial_tabs(&mut state, &AppSettings::default(), &session_path, &[]);

        assert_eq!(
            tab_css_classes(&state.tabs[0], false),
            vec!["tab", "unloaded"]
        );
        assert_eq!(
            state.tabs[0].favicon_png.as_deref(),
            Some(alpha_png.as_ref()),
            "restored unloaded background tab must hydrate its cached favicon from disk"
        );
        assert!(state.tabs[2].favicon_png.is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tab_context_menu_flags_and_popup_clamping_cover_all_tab_states_and_edges() {
        use crate::dialogs::{
            TAB_CONTEXT_MENU_HEIGHT, TAB_CONTEXT_MENU_WIDTH, TabContextMenuFlags,
            clamp_context_menu_origin, resolve_tab_context_menu_flags,
        };

        let mut state = BrowserState::default();
        let t1 = state.open_tab("https://one.test", true);

        // Single active live web tab: reload & unload enabled; unload-others, close-others, close-right disabled.
        assert_eq!(
            resolve_tab_context_menu_flags(&state, t1),
            Some(TabContextMenuFlags {
                can_reload: true,
                can_copy_address: true,
                can_unload_tab: true,
                can_unload_others: false,
                can_close_others: false,
                can_close_right: false,
            })
        );

        let t2_unloaded = state.open_tab("https://two.test", false);
        let t3_settings = state.open_tab("vetra://settings", false);

        // Background unloaded tab in the middle: reload enabled, unload-tab disabled,
        // unload-others enabled (t1 is still live!), close-others & close-right enabled.
        assert_eq!(
            resolve_tab_context_menu_flags(&state, t2_unloaded),
            Some(TabContextMenuFlags {
                can_reload: true,
                can_copy_address: true,
                can_unload_tab: false,
                can_unload_others: true,
                can_close_others: true,
                can_close_right: true,
            })
        );

        // Rightmost internal Settings tab: reload & unload-tab disabled, close-right disabled.
        assert_eq!(
            resolve_tab_context_menu_flags(&state, t3_settings),
            Some(TabContextMenuFlags {
                can_reload: false,
                can_copy_address: true,
                can_unload_tab: false,
                can_unload_others: true,
                can_close_others: true,
                can_close_right: false,
            })
        );

        // Clamping keeps popup inside display edges and flips upward when bottom-docked.
        assert_eq!(
            clamp_context_menu_origin(
                120.0,
                32.0,
                TAB_CONTEXT_MENU_WIDTH,
                TAB_CONTEXT_MENU_HEIGHT,
                0.0,
                0.0,
                1920.0,
                1080.0,
            ),
            (120.0, 32.0)
        );
        let (rx, ry) = clamp_context_menu_origin(
            1850.0,
            1050.0,
            TAB_CONTEXT_MENU_WIDTH,
            TAB_CONTEXT_MENU_HEIGHT,
            0.0,
            0.0,
            1920.0,
            1080.0,
        );
        assert_eq!(rx, 1920.0 - TAB_CONTEXT_MENU_WIDTH - 4.0);
        assert_eq!(ry, 1050.0 - TAB_CONTEXT_MENU_HEIGHT);
    }

    #[test]
    fn switching_to_unloaded_tab_with_auto_load_disabled_hides_engine_view_until_explicit_load() {
        use super::*;
        use raw_window_handle::RawWindowHandle;
        use vetra_engine::EngineError;

        #[derive(Default)]
        struct TrackingEngine {
            loaded: RefCell<Vec<TabId>>,
            active: Cell<Option<TabId>>,
        }

        impl WebEngine for TrackingEngine {
            fn backend_name(&self) -> &'static str {
                "tracking"
            }
            fn attach_host(&self, _: RawWindowHandle, _: ViewportRect) -> Result<(), EngineError> {
                Ok(())
            }
            fn ensure_tab_loaded(&self, tab_id: TabId, _: &str) -> Result<(), EngineError> {
                self.loaded.borrow_mut().push(tab_id);
                Ok(())
            }
            fn set_active_tab(&self, tab_id: Option<TabId>) -> Result<(), EngineError> {
                self.active.set(tab_id);
                Ok(())
            }
            fn set_viewport(&self, _: ViewportRect) -> Result<(), EngineError> {
                Ok(())
            }
            fn navigate(&self, _: TabId, _: &str) -> Result<(), EngineError> {
                Ok(())
            }
            fn go_back(&self, _: TabId) -> Result<(), EngineError> {
                Ok(())
            }
            fn go_forward(&self, _: TabId) -> Result<(), EngineError> {
                Ok(())
            }
            fn reload(&self, _: TabId) -> Result<(), EngineError> {
                Ok(())
            }
            fn unload_tab(&self, _: TabId) -> Result<(), EngineError> {
                Ok(())
            }
            fn tick(&self) {}
            fn drain_events(&self) -> Vec<EngineEvent> {
                Vec::new()
            }
            fn shutdown(&self) {}
        }

        let mut state = BrowserState::default();
        let t1 = state.open_tab("https://live.example", true);
        let t2 = state.open_tab("https://sleeping.example", false);
        let engine = TrackingEngine::default();
        sync_active_tab_to_engine(&state, &engine, true);
        assert_eq!(*engine.loaded.borrow(), vec![t1]);
        assert_eq!(engine.active.get(), Some(t1));

        let mut select_state = SelectState::default();
        let mut address_input = TextInputState::new("https://live.example");
        let mut address_focused = false;
        let mut address_dragging = false;
        let pending_reveal_tab = Cell::new(None);
        let mut script_engine = None;

        // 1. Activate unloaded `t2` with `auto_load_unloaded = false`:
        //    engine hides live view (`set_active_tab(None)`) without loading `t2`!
        let out = TabSwitchCtx {
            state: &mut state,
            select_state: &mut select_state,
            address_input: &mut address_input,
            address_focused: &mut address_focused,
            address_dragging: &mut address_dragging,
            pending_reveal_tab: &pending_reveal_tab,
            engine: &engine,
            host_attached: true,
            script_engine: &mut script_engine,
        }
        .activate_with_policy(t2, false);
        assert!(out.switched);
        assert_eq!(state.active_tab, Some(t2));
        assert_eq!(state.tab_mut(t2).unwrap().lifecycle, TabLifecycle::Unloaded);
        assert_eq!(*engine.loaded.borrow(), vec![t1]);
        assert_eq!(engine.active.get(), None);

        // 2. Clicking the already-selected unloaded tab chip again does NOT wake it.
        let repeat = TabSwitchCtx {
            state: &mut state,
            select_state: &mut select_state,
            address_input: &mut address_input,
            address_focused: &mut address_focused,
            address_dragging: &mut address_dragging,
            pending_reveal_tab: &pending_reveal_tab,
            engine: &engine,
            host_attached: true,
            script_engine: &mut script_engine,
        }
        .activate_with_policy(t2, true);
        assert!(!repeat.switched);
        assert_eq!(state.tab_mut(t2).unwrap().lifecycle, TabLifecycle::Unloaded);
        assert_eq!(*engine.loaded.borrow(), vec![t1]);

        // 3. Explicit load (placeholder "Load" button / Reload) wakes `t2` in the engine.
        let _ = state.load_active_tab();
        sync_active_tab_to_engine(&state, &engine, true);
        assert_eq!(state.tab_mut(t2).unwrap().lifecycle, TabLifecycle::Active);
        assert_eq!(*engine.loaded.borrow(), vec![t1, t2]);
        assert_eq!(engine.active.get(), Some(t2));
    }

    #[test]
    fn active_tab_shows_stop_button_only_for_loading_live_web_tabs() {
        use super::active_tab_shows_stop_button;

        assert!(!active_tab_shows_stop_button(None));

        let mut state = BrowserState::default();
        let web_id = state.open_tab("https://example.com", true);
        let settings_id = state.open_tab("vetra://settings", false);

        assert!(!active_tab_shows_stop_button(
            state.tabs.iter().find(|t| t.id == web_id)
        ));

        state.tab_mut(web_id).unwrap().is_loading = true;
        assert!(active_tab_shows_stop_button(
            state.tabs.iter().find(|t| t.id == web_id)
        ));

        state.tab_mut(web_id).unwrap().lifecycle = TabLifecycle::Unloaded;
        assert!(!active_tab_shows_stop_button(
            state.tabs.iter().find(|t| t.id == web_id)
        ));

        state.tab_mut(settings_id).unwrap().is_loading = true;
        assert!(!active_tab_shows_stop_button(
            state.tabs.iter().find(|t| t.id == settings_id)
        ));
    }

    #[test]
    fn icon_swap_cross_morphs_cleanly_in_both_directions() {
        use crate::motion::sample_icon_swap;

        let start = sample_icon_swap(0.0, true);
        assert!((start.out_opacity - 1.0).abs() < 1e-5);
        assert!((start.out_scale - 1.0).abs() < 1e-5);
        assert!(start.out_rotation_rad.abs() < 1e-5);
        assert!(start.in_opacity.abs() < 1e-5);
        assert!((start.in_scale - 0.55).abs() < 1e-5);
        assert!(start.in_rotation_rad < -1.5);

        let mid_cw = sample_icon_swap(0.35, true);
        let mid_ccw = sample_icon_swap(0.35, false);
        assert!(mid_cw.out_rotation_rad > 0.0);
        assert!(mid_ccw.out_rotation_rad < 0.0);
        assert!(mid_cw.in_rotation_rad < 0.0);
        assert!(mid_ccw.in_rotation_rad > 0.0);

        let end = sample_icon_swap(1.0, true);
        assert!(end.out_opacity.abs() < 1e-5);
        assert!((end.in_opacity - 1.0).abs() < 1e-5);
        assert!((end.in_scale - 1.0).abs() < 1e-5);
        assert!(end.in_rotation_rad.abs() < 1e-5);
    }

    #[test]
    fn switching_settings_section_resets_scroll_and_cancels_open_dropdown_or_shortcut_capture() {
        use super::{
            SelectState, SettingsSection, ShortcutEditState, apply_settings_section_switch,
            new_smooth_scroll_handle,
        };
        use gpui::{ScrollHandle, point};
        use vetra_core::ShortcutAction;

        let mut section = SettingsSection::General;
        let mut select_state = SelectState::new();
        select_state.toggle("setting-language-select");
        assert!(select_state.is_open("setting-language-select"));

        let mut shortcut_edit = ShortcutEditState::Recording {
            action: ShortcutAction::NewTab,
            replace_index: None,
        };
        let scroll = ScrollHandle::new();
        scroll.set_offset(point(px(0.0), px(-180.0)));
        let smooth = new_smooth_scroll_handle();
        smooth
            .borrow_mut()
            .animate_to_target(240.0, 180.0, 600.0, false);
        assert!(smooth.borrow().active);

        // Switching from General -> Shortcuts resets scroll/momentum, dismisses select, and clears capture.
        let changed = apply_settings_section_switch(
            &mut section,
            SettingsSection::Shortcuts,
            &mut select_state,
            &mut shortcut_edit,
            &scroll,
            &smooth,
        );
        assert!(changed);
        assert_eq!(section, SettingsSection::Shortcuts);
        assert!(!select_state.has_open());
        assert_eq!(shortcut_edit, ShortcutEditState::Idle);
        assert_eq!(f32::from(scroll.offset().y), 0.0);
        assert!(!smooth.borrow().active);
        assert_eq!(smooth.borrow().target_top_px, 0.0);

        // Clicking the already-active section preserves scroll and active shortcut editing.
        shortcut_edit = ShortcutEditState::Recording {
            action: ShortcutAction::CloseTab,
            replace_index: Some(0),
        };
        scroll.set_offset(point(px(0.0), px(-96.0)));
        let same = apply_settings_section_switch(
            &mut section,
            SettingsSection::Shortcuts,
            &mut select_state,
            &mut shortcut_edit,
            &scroll,
            &smooth,
        );
        assert!(!same);
        assert_eq!(
            shortcut_edit,
            ShortcutEditState::Recording {
                action: ShortcutAction::CloseTab,
                replace_index: Some(0),
            }
        );
        assert_eq!(f32::from(scroll.offset().y), -96.0);
    }

    #[test]
    fn nav_button_visibility_drag_and_menu_height_rules() {
        use super::{
            compute_nav_history_menu_height, should_show_nav_button, should_trigger_nav_drag_menu,
        };
        assert!(should_show_nav_button(false, false));
        assert!(!should_show_nav_button(false, true));
        assert!(should_show_nav_button(true, true));
        assert!(should_show_nav_button(true, false));

        assert!(!should_trigger_nav_drag_menu(20.0, 20.0));
        assert!(!should_trigger_nav_drag_menu(20.0, 25.9));
        assert!(should_trigger_nav_drag_menu(20.0, 26.0));
        assert!(should_trigger_nav_drag_menu(20.0, 40.0));

        // Empty state still reserves 1 row for the muted placeholder + 1 divider + customize row.
        assert_eq!(
            compute_nav_history_menu_height(0),
            crate::widgets::menu_popup_height(2, 1)
        );
        assert_eq!(
            compute_nav_history_menu_height(0),
            compute_nav_history_menu_height(1)
        );
        assert!(compute_nav_history_menu_height(3) > compute_nav_history_menu_height(1));
        // Capped at NAV_HISTORY_MENU_MAX_ITEMS.
        assert_eq!(
            compute_nav_history_menu_height(50),
            compute_nav_history_menu_height(12)
        );
    }

    #[test]
    fn nav_menu_toggle_debounce_guards_same_direction_only() {
        use super::{
            NAV_HISTORY_TOGGLE_DEBOUNCE, NavHistoryDirection, was_nav_menu_recently_closed,
        };
        let t0 = Instant::now();
        let closed = Some((NavHistoryDirection::Back, t0));
        assert!(was_nav_menu_recently_closed(
            closed,
            NavHistoryDirection::Back,
            t0 + Duration::from_millis(20)
        ));
        assert!(!was_nav_menu_recently_closed(
            closed,
            NavHistoryDirection::Forward,
            t0 + Duration::from_millis(20)
        ));
        assert!(!was_nav_menu_recently_closed(
            closed,
            NavHistoryDirection::Back,
            t0 + NAV_HISTORY_TOGGLE_DEBOUNCE + Duration::from_millis(1)
        ));
        assert!(!was_nav_menu_recently_closed(
            None,
            NavHistoryDirection::Back,
            t0
        ));
    }

    #[test]
    fn align_popup_origin_avoids_cursor_pixel() {
        use super::align_popup_hwnd_origin_for_cursor;
        // Normal placement opens strictly to the right/below the cursor pixel.
        assert_eq!(
            align_popup_hwnd_origin_for_cursor(20, 60, 260, 120, 0, 0, 1920, 1080, 2),
            (22, 62)
        );
        // Near right/bottom edges, flips strictly left/above the cursor pixel.
        let (x, y) = align_popup_hwnd_origin_for_cursor(1900, 1050, 260, 120, 0, 0, 1920, 1080, 2);
        assert!(x + 260 < 1900);
        assert!(y + 120 < 1050);
    }

    #[test]
    fn toolbar_customize_pulse_respects_reduce_motion_and_stays_in_unit_range() {
        use super::toolbar_customize_pulse;
        assert_eq!(toolbar_customize_pulse(0.25, true), 0.5);
        assert_eq!(toolbar_customize_pulse(1.1, true), 0.5);

        let p0 = toolbar_customize_pulse(0.0, false);
        let p_mid = toolbar_customize_pulse(1.11, false);
        assert!((0.0..=1.0).contains(&p0));
        assert!((0.0..=1.0).contains(&p_mid));
        assert!(p0 < 0.01);
        assert!(p_mid > 0.99);
    }

    #[test]
    fn compute_toolbar_reorder_moves_items_across_midpoints() {
        use super::compute_toolbar_reorder;
        use vetra_core::ToolbarItem;

        let items = vec![
            ToolbarItem::Back,
            ToolbarItem::Forward,
            ToolbarItem::Reload,
            ToolbarItem::AddressBar,
            ToolbarItem::Menu,
        ];
        let bounds = vec![
            (ToolbarItem::Back, 0.0, 32.0),
            (ToolbarItem::Forward, 38.0, 32.0),
            (ToolbarItem::Reload, 76.0, 32.0),
            (ToolbarItem::AddressBar, 114.0, 400.0),
            (ToolbarItem::Menu, 520.0, 32.0),
        ];

        // Staying inside its own region yields no change.
        assert_eq!(
            compute_toolbar_reorder(&items, ToolbarItem::Back, 20.0, &bounds),
            None
        );

        // Dragging Back past Forward's center (54) puts Back after Forward.
        assert_eq!(
            compute_toolbar_reorder(&items, ToolbarItem::Back, 60.0, &bounds),
            Some(vec![
                ToolbarItem::Forward,
                ToolbarItem::Back,
                ToolbarItem::Reload,
                ToolbarItem::AddressBar,
                ToolbarItem::Menu,
            ])
        );

        // Dragging Menu all the way left past Back's center (16) puts Menu first.
        assert_eq!(
            compute_toolbar_reorder(&items, ToolbarItem::Menu, 10.0, &bounds),
            Some(vec![
                ToolbarItem::Menu,
                ToolbarItem::Back,
                ToolbarItem::Forward,
                ToolbarItem::Reload,
                ToolbarItem::AddressBar,
            ])
        );

        // Dragging AddressBar left past Reload's center (92) puts AddressBar before Reload.
        assert_eq!(
            compute_toolbar_reorder(&items, ToolbarItem::AddressBar, 80.0, &bounds),
            Some(vec![
                ToolbarItem::Back,
                ToolbarItem::Forward,
                ToolbarItem::AddressBar,
                ToolbarItem::Reload,
                ToolbarItem::Menu,
            ])
        );
    }

    #[test]
    fn toolbar_drag_visual_offset_stays_glued_across_swaps_and_slide_spring_settles() {
        use super::{
            ChromePanel, ToolbarDragState, ToolbarSlideOffset, compute_toolbar_drag_visual_dx,
            predict_toolbar_slot_lefts,
        };
        use vetra_core::ToolbarItem;

        // Grab Back (left=8, width=32) at cursor x=20 (grab_offset=12).
        let mut drag = ToolbarDragState {
            panel: ChromePanel::UrlBar,
            index: 0,
            grab_offset_x: 12.0,
            current_x: 65.0,
            dirty: false,
            over_palette: false,
        };
        let old_slot_left = 8.0;
        let old_visual_left = old_slot_left + compute_toolbar_drag_visual_dx(drag, old_slot_left);

        // After swapping right past Forward (width=32, gap=6), Back's slot is now 46.
        let new_slot_left = 46.0;
        let new_visual_left = new_slot_left + compute_toolbar_drag_visual_dx(drag, new_slot_left);
        assert!((old_visual_left - new_visual_left).abs() < 1e-4);
        assert!((new_visual_left - (drag.current_x - drag.grab_offset_x)).abs() < 1e-4);

        // Moving further right keeps exact 1:1 tracking with no clamping jump.
        drag.current_x = 300.0;
        let tracked = new_slot_left + compute_toolbar_drag_visual_dx(drag, new_slot_left);
        assert!((tracked - 288.0).abs() < 1e-4);

        // Predicted slot positions after reorder preserve exact spacing.
        let next_order = vec![ToolbarItem::Forward, ToolbarItem::Back, ToolbarItem::Reload];
        let old_bounds = vec![
            (ToolbarItem::Back, 8.0, 32.0),
            (ToolbarItem::Forward, 46.0, 32.0),
            (ToolbarItem::Reload, 84.0, 32.0),
        ];
        let predicted = predict_toolbar_slot_lefts(&next_order, &old_bounds, 6.0);
        assert_eq!(
            predicted,
            vec![
                (ToolbarItem::Forward, 8.0, 32.0),
                (ToolbarItem::Back, 46.0, 32.0),
                (ToolbarItem::Reload, 84.0, 32.0),
            ]
        );

        // Critically-damped slide spring settles cleanly to 0.0 without overshoot.
        let mut slide = ToolbarSlideOffset::default();
        slide.add_delta(38.0);
        let mut settled = false;
        for _ in 0..40 {
            let prev_x = slide.x;
            settled = slide.step(1.0 / 60.0, false);
            assert!(slide.x >= 0.0, "x must not overshoot past 0");
            assert!(slide.x <= prev_x + 1e-5, "x must decay monotonically");
            if settled {
                break;
            }
        }
        assert!(settled);
        assert_eq!(slide.x, 0.0);

        slide.add_delta(-24.0);
        assert!(slide.step(1.0 / 60.0, true));
        assert_eq!(slide.x, 0.0);

        // Background-sync slide spring uses a faster omega (~170ms visual settle) and catches up
        // on 30Hz frames instead of slowing down via a 1/60s dt cap.
        let mut sync_slide = ToolbarSlideOffset::default();
        sync_slide.add_sync_delta(38.0);
        let mut sync_frames = 0usize;
        let mut sync_settled = false;
        for _ in 0..40 {
            sync_frames += 1;
            let prev_x = sync_slide.x;
            sync_settled = sync_slide.step(1.0 / 60.0, false);
            assert!(sync_slide.x >= 0.0, "sync x must not overshoot past 0");
            assert!(
                sync_slide.x <= prev_x + 1e-5,
                "sync x must decay monotonically"
            );
            if sync_settled {
                break;
            }
        }
        assert!(sync_settled);
        assert!(
            sync_frames <= 16,
            "sync slide should settle within ~270ms at 60Hz, took {sync_frames} frames"
        );

        let mut slow_frame_a = ToolbarSlideOffset::default();
        slow_frame_a.add_sync_delta(38.0);
        slow_frame_a.step(1.0 / 30.0, false);
        let mut slow_frame_b = ToolbarSlideOffset::default();
        slow_frame_b.add_sync_delta(38.0);
        slow_frame_b.step(1.0 / 60.0, false);
        slow_frame_b.step(1.0 / 60.0, false);
        assert!(
            (slow_frame_a.x - slow_frame_b.x).abs() < 1e-3,
            "a 1/30s frame should advance the same distance as two 1/60s frames"
        );

        // Cross-fade ghost fades smoothly 1.0 -> 0.0, incoming item fades 0.0 -> 1.0.
        let t0 = std::time::Instant::now();
        let ghost = super::ToolbarFadeGhost {
            item: ToolbarItem::Menu,
            x: 10.0,
            y: 4.0,
            w: 30.0,
            h: 30.0,
            started_at: t0,
        };
        assert!((ghost.opacity(t0, false) - 1.0).abs() < 1e-4);
        assert!((super::toolbar_crossfade_progress(t0, t0, false) - 0.0).abs() < 1e-4);
        let mid = t0 + super::TOOLBAR_CROSSFADE_DURATION / 2;
        assert!(ghost.opacity(mid, false) > 0.0 && ghost.opacity(mid, false) < 1.0);
        assert!(super::toolbar_crossfade_progress(t0, mid, false) > 0.0);
        let end = t0 + super::TOOLBAR_CROSSFADE_DURATION;
        assert_eq!(ghost.opacity(end, false), 0.0);
        assert!(ghost.is_finished(end, false));
        assert_eq!(super::toolbar_crossfade_progress(t0, end, false), 1.0);
        assert_eq!(ghost.opacity(t0, true), 0.0);
        assert_eq!(super::toolbar_crossfade_progress(t0, t0, true), 1.0);
    }

    #[test]
    fn detects_single_moved_toolbar_item_for_same_panel_crossfade() {
        use super::{ToolbarItemKey, detect_single_moved_toolbar_item};
        use vetra_core::ToolbarItem;

        let k = |item: ToolbarItem| ToolbarItemKey {
            item,
            occurrence: 0,
        };
        let back = k(ToolbarItem::Back);
        let fwd = k(ToolbarItem::Forward);
        let reload = k(ToolbarItem::Reload);
        let menu = k(ToolbarItem::Menu);
        let addr = k(ToolbarItem::AddressBar);

        // Single button jumped across 2+ items -> uniquely detected.
        assert_eq!(
            detect_single_moved_toolbar_item(
                &[back, reload, fwd, menu, addr],
                &[back, menu, reload, fwd, addr],
            ),
            Some(menu)
        );
        // Unchanged -> None.
        assert_eq!(
            detect_single_moved_toolbar_item(&[back, reload, fwd], &[back, reload, fwd]),
            None
        );
        // Adjacent 2-item swap is ambiguous -> None (both slide smoothly).
        assert_eq!(
            detect_single_moved_toolbar_item(&[back, reload, fwd], &[reload, back, fwd]),
            None
        );
        // Flex container moved across panel -> None (never cross-fades address bar / tab strip).
        assert_eq!(
            detect_single_moved_toolbar_item(
                &[addr, back, reload, fwd],
                &[back, reload, fwd, addr]
            ),
            None
        );
        // Different lengths (cross-panel add/remove) -> None.
        assert_eq!(
            detect_single_moved_toolbar_item(&[back, reload, menu], &[back, reload]),
            None
        );
    }

    #[test]
    fn toolbar_sync_slide_deltas_only_animates_same_panel_reorders() {
        use super::{ToolbarItemKey, compute_toolbar_sync_slide_deltas};
        use vetra_core::ToolbarItem;

        let k_back = ToolbarItemKey {
            item: ToolbarItem::Back,
            occurrence: 0,
        };
        let k_fwd = ToolbarItemKey {
            item: ToolbarItem::Forward,
            occurrence: 0,
        };
        let k_reload = ToolbarItemKey {
            item: ToolbarItem::Reload,
            occurrence: 0,
        };
        let k_menu = ToolbarItemKey {
            item: ToolbarItem::Menu,
            occurrence: 0,
        };
        let k_addr = ToolbarItemKey {
            item: ToolbarItem::AddressBar,
            occurrence: 0,
        };
        let k_strip = ToolbarItemKey {
            item: ToolbarItem::TabStrip,
            occurrence: 0,
        };
        let k_spacer = ToolbarItemKey {
            item: ToolbarItem::Spacer,
            occurrence: 0,
        };
        let old_keys = vec![k_back, k_fwd, k_reload];
        let old_bounds = vec![
            (k_back, 8.0, 32.0),
            (k_fwd, 46.0, 32.0),
            (k_reload, 84.0, 32.0),
        ];

        // Unchanged order produces no deltas.
        assert!(
            compute_toolbar_sync_slide_deltas(&old_keys, &old_bounds, &old_keys, &[], 6.0)
                .is_empty()
        );

        // Same-panel reorder produces exact old_left - new_left deltas only for moved items.
        let reordered = vec![k_fwd, k_back, k_reload];
        assert_eq!(
            compute_toolbar_sync_slide_deltas(&old_keys, &old_bounds, &reordered, &[], 6.0),
            vec![(k_fwd, 38.0), (k_back, -38.0)]
        );

        // Cross-panel removal of Menu between Reload and flex AddressBar shifts AddressBar left.
        let url_with_menu = vec![k_reload, k_menu, k_addr];
        let url_without_menu = vec![k_reload, k_addr];
        let url_bounds = vec![
            (k_reload, 8.0, 32.0),
            (k_menu, 46.0, 32.0),
            (k_addr, 84.0, 600.0),
        ];
        assert_eq!(
            compute_toolbar_sync_slide_deltas(
                &url_with_menu,
                &url_bounds,
                &url_without_menu,
                &[],
                6.0
            ),
            vec![(k_addr, 38.0)]
        );

        // Cross-panel insertion of Menu before flex TabStrip shifts TabStrip right using Menu's
        // width from the source panel.
        let tab_old = vec![k_strip];
        let tab_next = vec![k_menu, k_strip];
        let tab_bounds = vec![(k_strip, 8.0, 700.0)];
        assert_eq!(
            compute_toolbar_sync_slide_deltas(
                &tab_old,
                &tab_bounds,
                &tab_next,
                &[(k_menu, 32.0)],
                6.0
            ),
            vec![(k_strip, -38.0)]
        );

        // Adding Spacer after Menu (right of flex AddressBar) shifts Menu left without touching
        // items on the left of AddressBar.
        let url_right_old = vec![k_reload, k_addr, k_menu];
        let url_right_next = vec![k_reload, k_addr, k_menu, k_spacer];
        let url_right_bounds = vec![
            (k_reload, 8.0, 32.0),
            (k_addr, 46.0, 614.0),
            (k_menu, 666.0, 32.0),
        ];
        assert_eq!(
            compute_toolbar_sync_slide_deltas(
                &url_right_old,
                &url_right_bounds,
                &url_right_next,
                &[(k_spacer, 28.0)],
                6.0
            ),
            vec![(k_menu, 34.0)]
        );

        // Removing Menu to the right of flex TabStrip does not shift TabStrip's left edge.
        let tab_right_old = vec![k_strip, k_menu];
        let tab_right_next = vec![k_strip];
        let tab_right_bounds = vec![(k_strip, 8.0, 652.0), (k_menu, 666.0, 32.0)];
        assert!(
            compute_toolbar_sync_slide_deltas(
                &tab_right_old,
                &tab_right_bounds,
                &tab_right_next,
                &[],
                6.0
            )
            .is_empty()
        );

        // Hidden items (absent from old_bounds, e.g. Back/Forward on vetra://settings) must not
        // prevent visible siblings from animating when reordered within the same panel.
        let with_hidden_old = vec![k_back, k_fwd, k_menu, k_reload];
        let with_hidden_next = vec![k_back, k_fwd, k_reload, k_menu];
        let visible_only_bounds = vec![(k_menu, 8.0, 32.0), (k_reload, 46.0, 32.0)];
        assert_eq!(
            compute_toolbar_sync_slide_deltas(
                &with_hidden_old,
                &visible_only_bounds,
                &with_hidden_next,
                &[],
                6.0
            ),
            vec![(k_reload, 38.0), (k_menu, -38.0)]
        );
    }

    #[test]
    fn tab_drag_helpers_clamp_reorder_predict_and_autoscroll() {
        use super::{
            TAB_DRAG_AUTOSCROLL_EDGE_PX, TabDragState, compute_tab_drag_autoscroll_delta,
            compute_tab_drag_visual_dx, predict_tab_slot_lefts, step_tab_drag_reorder,
        };
        use vetra_core::TabId;

        let t1 = TabId(1);
        let t2 = TabId(2);
        let t3 = TabId(3);
        let vp_left = 10.0;
        let vp_right = 322.0;
        let initial_bounds = vec![(t1, 10.0, 100.0), (t2, 116.0, 100.0), (t3, 222.0, 100.0)];

        // Grab t1 at x=50 (grab_offset=40). Clamps cleanly inside [10, 322].
        let mut clamp_drag = TabDragState {
            tab_id: t1,
            start_x: 50.0,
            grab_offset_x: 40.0,
            current_x: -50.0,
            turn_anchor_left: 10.0,
            move_dir: 0,
            dragging: true,
            dirty: false,
        };
        assert!(
            (compute_tab_drag_visual_dx(clamp_drag, 10.0, 100.0, vp_left, vp_right) - 0.0).abs()
                < 1e-4
        );
        clamp_drag.current_x = 500.0;
        let clamped_dx = compute_tab_drag_visual_dx(clamp_drag, 10.0, 100.0, vp_left, vp_right);
        assert!((clamped_dx - 212.0).abs() < 1e-4);
        assert_eq!(
            step_tab_drag_reorder(
                &mut clamp_drag,
                &[t1, t2, t3],
                &initial_bounds,
                vp_left,
                vp_right
            ),
            Some(2),
            "clamped drag must still reach the last slot cleanly"
        );

        // Full round-trip simulation across arbitrary grab offsets (left edge, center, near close X):
        // forward 35% -> anti-tremor -> enter slot 1 -> reverse 35% -> anti-tremor -> enter slot 0.
        for grab_offset in [8.0_f32, 45.0, 92.0] {
            let mut order = vec![t1, t2, t3];
            let mut bounds = initial_bounds.clone();
            let mut drag = TabDragState {
                tab_id: t1,
                start_x: 10.0 + grab_offset,
                grab_offset_x: grab_offset,
                current_x: 10.0 + grab_offset,
                turn_anchor_left: 10.0,
                move_dir: 0,
                dragging: true,
                dirty: false,
            };

            // 1. Move right to 34% overlap onto t2 (t2=[116, 216], 35% threshold=151 -> left=50): no swap.
            drag.current_x = 50.0 + grab_offset;
            assert_eq!(
                step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
                None,
                "34% rightward overlap must not swap yet (grab_offset={grab_offset})"
            );

            // 2. Move right to 36% overlap onto t2 (left=52, right=152 > 151): swaps to index 1.
            drag.current_x = 52.0 + grab_offset;
            assert_eq!(
                step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
                Some(1),
                "36% rightward overlap must swap to slot 1 (grab_offset={grab_offset})"
            );
            order = vec![t2, t1, t3];
            bounds = predict_tab_slot_lefts(&order, &bounds, 6.0);

            // 3. Hand tremor 4px left right after swap (left=48): must NOT bounce back.
            drag.current_x = 48.0 + grab_offset;
            assert_eq!(
                step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
                None,
                "small 4px leftward tremor right after rightward swap must not bounce back"
            );

            // 4. Continue dragging t1 fully into slot 1 (left=116).
            drag.current_x = 116.0 + grab_offset;
            assert_eq!(
                step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
                None
            );

            // 5. Drag back left to 34% overlap onto t2 ([10, 110], 35% threshold=75 -> left=76): no swap.
            drag.current_x = 76.0 + grab_offset;
            assert_eq!(
                step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
                None,
                "34% leftward overlap must not swap yet (grab_offset={grab_offset})"
            );

            // 6. Drag back left to 36% overlap onto t2 (left=74 < 75): swaps symmetrically at 35%!
            drag.current_x = 74.0 + grab_offset;
            assert_eq!(
                step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
                Some(0),
                "36% leftward overlap after entering slot 1 must swap back symmetrically (grab_offset={grab_offset})"
            );
            order = vec![t1, t2, t3];
            bounds = predict_tab_slot_lefts(&order, &bounds, 6.0);

            // 7. Hand tremor 4px right right after leftward swap (left=78): must NOT bounce back.
            drag.current_x = 78.0 + grab_offset;
            assert_eq!(
                step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
                None,
                "small 4px rightward tremor right after leftward swap must not bounce back"
            );
        }

        // Immediate deliberate pullback (>= 6px) right after crossing 36% swaps back without
        // forcing the user to travel to the far end of the slot first.
        {
            let mut order = vec![t1, t2, t3];
            let mut bounds = initial_bounds.clone();
            let mut drag = TabDragState {
                tab_id: t1,
                start_x: 50.0,
                grab_offset_x: 40.0,
                current_x: 92.0, // visual_left = 52 (36% into t2)
                turn_anchor_left: 10.0,
                move_dir: 0,
                dragging: true,
                dirty: false,
            };
            assert_eq!(
                step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
                Some(1)
            );
            order = vec![t2, t1, t3];
            bounds = predict_tab_slot_lefts(&order, &bounds, 6.0);
            // Pull back 7px left (visual_left = 45): reverses direction and swaps back to slot 0.
            drag.current_x = 85.0;
            assert_eq!(
                step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
                Some(0)
            );
        }

        // Auto-scroll kicks in only inside edge zones.
        assert_eq!(
            compute_tab_drag_autoscroll_delta(150.0, vp_left, vp_right),
            0.0
        );
        assert!(
            compute_tab_drag_autoscroll_delta(
                vp_left + TAB_DRAG_AUTOSCROLL_EDGE_PX * 0.5,
                vp_left,
                vp_right
            ) < 0.0
        );
        assert!(
            compute_tab_drag_autoscroll_delta(
                vp_right - TAB_DRAG_AUTOSCROLL_EDGE_PX * 0.5,
                vp_left,
                vp_right
            ) > 0.0
        );
    }

    #[test]
    fn window_controls_drag_stays_glued_across_side_flip() {
        use super::{WINDOW_CONTROLS_TOTAL_WIDTH_PX, compute_window_controls_drag_dx};
        use vetra_core::WindowControlsSide;

        let vp_w = 1000.0;
        let max_left = vp_w - WINDOW_CONTROLS_TOTAL_WIDTH_PX;
        // Grab controls near their center (offset = 68px from left edge).
        let grab_offset_x = 68.0;

        // Just before crossing midpoint (side = Right, anchor = max_left).
        let cur_before = 501.0;
        let dx_before = compute_window_controls_drag_dx(
            WindowControlsSide::Right,
            vp_w,
            cur_before,
            grab_offset_x,
        );
        let visual_before = max_left + dx_before;

        // Just after crossing midpoint (side flips to Left, anchor = 0).
        let cur_after = 499.0;
        let dx_after = compute_window_controls_drag_dx(
            WindowControlsSide::Left,
            vp_w,
            cur_after,
            grab_offset_x,
        );
        let visual_after = 0.0 + dx_after;

        // Visual left tracks the cursor 1:1 across the anchor flip with zero teleport.
        assert!((visual_before - (cur_before - grab_offset_x)).abs() < 1e-4);
        assert!((visual_after - (cur_after - grab_offset_x)).abs() < 1e-4);
        assert!((visual_before - visual_after - 2.0).abs() < 1e-4);
    }

    #[test]
    fn tab_bar_vertical_padding_swaps_cleanly_when_below_url_bar() {
        use super::resolve_tab_bar_vertical_padding;
        use vetra_core::style::Edges;

        let tab_pad = Some(Edges {
            top: 8.0,
            right: 8.0,
            bottom: 0.0,
            left: 8.0,
        });
        let url_pad = Some(Edges {
            top: 6.0,
            right: 8.0,
            bottom: 6.0,
            left: 8.0,
        });

        assert_eq!(
            resolve_tab_bar_vertical_padding(tab_pad, url_pad, true),
            (8.0, 0.0)
        );
        assert_eq!(
            resolve_tab_bar_vertical_padding(tab_pad, url_pad, false),
            (0.0, 6.0)
        );
    }

    #[test]
    fn compute_toolbar_insert_index_finds_slot_across_panel_bounds() {
        use super::compute_toolbar_insert_index;
        use vetra_core::ToolbarItem;

        let items = vec![ToolbarItem::Back, ToolbarItem::TabStrip, ToolbarItem::Menu];
        let bounds = vec![
            (ToolbarItem::Back, 8.0, 32.0),
            (ToolbarItem::TabStrip, 46.0, 400.0),
            (ToolbarItem::Menu, 452.0, 32.0),
        ];

        assert_eq!(compute_toolbar_insert_index(&items, 10.0, &bounds), 0);
        assert_eq!(compute_toolbar_insert_index(&items, 100.0, &bounds), 1);
        assert_eq!(compute_toolbar_insert_index(&items, 460.0, &bounds), 2);
        assert_eq!(compute_toolbar_insert_index(&items, 600.0, &bounds), 3);
    }

    #[test]
    fn toolbar_resting_x_recovers_actual_slot_after_cross_panel_move() {
        use super::{
            ChromePanel, ToolbarDragState, compute_toolbar_drag_visual_dx,
            resolve_toolbar_item_resting_x,
        };

        // Spacer was grabbed at x=820 on the bottom bar (old slot_left=808, grab_offset=12).
        let drag = ToolbarDragState {
            panel: ChromePanel::TabBar,
            index: 0,
            grab_offset_x: 12.0,
            current_x: 820.0,
            dirty: true,
            over_palette: false,
        };
        let stale_slot_left = 808.0;
        let stale_visual_dx = compute_toolbar_drag_visual_dx(drag, stale_slot_left);
        // After transferring onto the top bar next to a flex TabStrip, GPUI placed the slot at x=612.
        let actual_slot_left = 612.0;
        let painted_x = actual_slot_left + stale_visual_dx;

        // Subtracting the exact applied offset recovers the true new slot coordinate (612),
        // so the next frame's visual_dx pins the item exactly under the cursor (808).
        let recovered_slot_left = resolve_toolbar_item_resting_x(painted_x, stale_visual_dx);
        assert!((recovered_slot_left - actual_slot_left).abs() < 1e-4);

        let corrected_visual_dx = compute_toolbar_drag_visual_dx(drag, recovered_slot_left);
        let corrected_painted_x = actual_slot_left + corrected_visual_dx;
        assert!((corrected_painted_x - (drag.current_x - drag.grab_offset_x)).abs() < 1e-4);
    }

    #[test]
    fn palette_lists_repeatable_and_removed_items_with_unique_spacer_keys() {
        use super::{ToolbarItemKey, available_palette_items, build_panel_item_keys};
        use vetra_core::ToolbarItem;

        let tab_items = vec![ToolbarItem::TabStrip, ToolbarItem::Spacer];
        let url_items = vec![
            ToolbarItem::AddressBar,
            ToolbarItem::Spacer,
            ToolbarItem::Spacer,
        ];

        let palette = available_palette_items(&tab_items, &url_items);
        assert!(palette.contains(&ToolbarItem::Spacer));
        assert!(palette.contains(&ToolbarItem::Back));
        assert!(palette.contains(&ToolbarItem::Forward));
        assert!(palette.contains(&ToolbarItem::Reload));
        assert!(palette.contains(&ToolbarItem::Menu));
        assert!(!palette.contains(&ToolbarItem::TabStrip));
        assert!(!palette.contains(&ToolbarItem::AddressBar));

        let url_keys = build_panel_item_keys(&url_items);
        assert_eq!(
            url_keys,
            vec![
                ToolbarItemKey {
                    item: ToolbarItem::AddressBar,
                    occurrence: 0,
                },
                ToolbarItemKey {
                    item: ToolbarItem::Spacer,
                    occurrence: 0,
                },
                ToolbarItemKey {
                    item: ToolbarItem::Spacer,
                    occurrence: 1,
                },
            ]
        );
    }

    #[test]
    fn window_controls_rect_excludes_clicks_from_empty_area_drag() {
        use super::{WINDOW_CONTROLS_TOTAL_WIDTH_PX, window_controls_rect_contains_point};
        use vetra_core::WindowControlsSide;

        let vp_w = 1000.0;
        let ch = 36.0;
        let right_left = vp_w - WINDOW_CONTROLS_TOTAL_WIDTH_PX;
        assert!(window_controls_rect_contains_point(
            right_left,
            0.0,
            vp_w,
            ch,
            WindowControlsSide::Right
        ));
        assert!(window_controls_rect_contains_point(
            vp_w - 1.0,
            ch - 1.0,
            vp_w,
            ch,
            WindowControlsSide::Right
        ));
        assert!(!window_controls_rect_contains_point(
            right_left - 1.0,
            10.0,
            vp_w,
            ch,
            WindowControlsSide::Right
        ));
        assert!(!window_controls_rect_contains_point(
            right_left + 10.0,
            ch,
            vp_w,
            ch,
            WindowControlsSide::Right
        ));

        assert!(window_controls_rect_contains_point(
            0.0,
            0.0,
            vp_w,
            ch,
            WindowControlsSide::Left
        ));
        assert!(window_controls_rect_contains_point(
            WINDOW_CONTROLS_TOTAL_WIDTH_PX - 1.0,
            ch - 1.0,
            vp_w,
            ch,
            WindowControlsSide::Left
        ));
        assert!(!window_controls_rect_contains_point(
            WINDOW_CONTROLS_TOTAL_WIDTH_PX,
            10.0,
            vp_w,
            ch,
            WindowControlsSide::Left
        ));
    }

    #[test]
    fn modal_scrim_geometry_insets_uniformly_inside_frameless_win11_border_and_rounds_all_corners()
    {
        use super::compute_modal_scrim_geometry;
        use crate::fullscreen_anim::PhysicalRect;

        let ext = PhysicalRect {
            left: 100,
            top: 100,
            width: 1000,
            height: 800,
        };
        // `gpui_platform_windows` `WM_NCCALCSIZE` insets left/right/bottom by 1px inside
        // `DWMWA_EXTENDED_FRAME_BOUNDS` while leaving `top == ext.top`.
        let client = PhysicalRect {
            left: 101,
            top: 100,
            width: 998,
            height: 799,
        };
        let geom = compute_modal_scrim_geometry(client, Some(ext), 1.0, false, false, false);
        assert_eq!(
            geom.rect,
            PhysicalRect {
                left: 101,
                top: 101,
                width: 998,
                height: 798,
            }
        );
        assert_eq!(geom.top_radius_px, 7.0);
        assert_eq!(geom.bottom_radius_px, 7.0);

        // At 150% DPI on Windows 11, DWM's border is still 1 physical pixel while outer corner
        // radius scales to 12px -> concentric inner radius = 11px.
        let ext_hidpi = PhysicalRect {
            left: 200,
            top: 150,
            width: 1500,
            height: 1200,
        };
        let client_hidpi = PhysicalRect {
            left: 201,
            top: 150,
            width: 1498,
            height: 1199,
        };
        let geom_hidpi =
            compute_modal_scrim_geometry(client_hidpi, Some(ext_hidpi), 1.5, false, false, false);
        assert_eq!(geom_hidpi.rect.top, 151);
        assert_eq!(geom_hidpi.top_radius_px, 11.0);
        assert_eq!(geom_hidpi.bottom_radius_px, 11.0);
    }

    #[test]
    fn modal_scrim_geometry_keeps_top_square_under_system_titlebar_and_zeros_when_maximized() {
        use super::compute_modal_scrim_geometry;
        use crate::fullscreen_anim::PhysicalRect;

        let ext = PhysicalRect {
            left: 100,
            top: 100,
            width: 1000,
            height: 800,
        };
        let client_sys = PhysicalRect {
            left: 101,
            top: 132,
            width: 998,
            height: 767,
        };
        let geom_sys = compute_modal_scrim_geometry(client_sys, Some(ext), 1.0, true, false, false);
        assert_eq!(geom_sys.rect, client_sys);
        assert_eq!(geom_sys.top_radius_px, 0.0);
        assert_eq!(geom_sys.bottom_radius_px, 7.0);

        let geom_max = compute_modal_scrim_geometry(client_sys, Some(ext), 1.0, false, true, false);
        assert_eq!(geom_max.rect, client_sys);
        assert_eq!(geom_max.top_radius_px, 0.0);
        assert_eq!(geom_max.bottom_radius_px, 0.0);
    }

    #[test]
    fn rounded_scrim_rasterizer_clears_exterior_corners_and_antialiases_symmetrically() {
        use super::fill_rounded_scrim_premultiplied_bgra;

        let (w, h) = (40usize, 30usize);
        let mut buf = vec![0u32; w * h];
        fill_rounded_scrim_premultiplied_bgra(&mut buf, w, h, 7.0, 7.0, 148);

        let alpha_at = |buf: &[u32], x: usize, y: usize| -> u8 { (buf[y * w + x] >> 24) as u8 };

        // All 4 exterior corner tips must be completely transparent.
        assert_eq!(alpha_at(&buf, 0, 0), 0);
        assert_eq!(alpha_at(&buf, w - 1, 0), 0);
        assert_eq!(alpha_at(&buf, 0, h - 1), 0);
        assert_eq!(alpha_at(&buf, w - 1, h - 1), 0);

        // Center and straight mid-edge pixels must carry full scrim alpha with zero RGB bleed.
        for &(x, y) in &[(20, 15), (0, 15), (w - 1, 15), (20, 0), (20, h - 1)] {
            assert_eq!(buf[y * w + x], 148u32 << 24);
        }

        // Subpixel arc pixels must be antialiased and 4-way symmetric.
        let aa_tl = alpha_at(&buf, 1, 2);
        assert!(
            aa_tl > 0 && aa_tl < 148,
            "expected antialiased arc alpha, got {aa_tl}"
        );
        assert_eq!(aa_tl, alpha_at(&buf, w - 2, 2));
        assert_eq!(aa_tl, alpha_at(&buf, 1, h - 3));
        assert_eq!(aa_tl, alpha_at(&buf, w - 2, h - 3));

        // System-titlebar mode: square top corners, rounded bottom corners.
        fill_rounded_scrim_premultiplied_bgra(&mut buf, w, h, 0.0, 7.0, 148);
        assert_eq!(alpha_at(&buf, 0, 0), 148);
        assert_eq!(alpha_at(&buf, w - 1, 0), 148);
        assert_eq!(alpha_at(&buf, 0, h - 1), 0);
        assert_eq!(alpha_at(&buf, w - 1, h - 1), 0);
    }

    #[test]
    fn customize_scrim_geometry_starts_below_chrome_with_square_top_and_rounded_bottom() {
        use super::{compute_customize_scrim_geometry, compute_modal_scrim_geometry};
        use crate::fullscreen_anim::PhysicalRect;

        let ext = PhysicalRect {
            left: 100,
            top: 100,
            width: 1000,
            height: 800,
        };
        let client = PhysicalRect {
            left: 101,
            top: 100,
            width: 998,
            height: 799,
        };
        let full_windowed =
            compute_modal_scrim_geometry(client, Some(ext), 1.0, false, false, false);
        let cust_windowed = compute_customize_scrim_geometry(full_windowed, 178);
        assert_eq!(
            cust_windowed.rect,
            PhysicalRect {
                left: 101,
                top: 178,
                width: 998,
                height: 721,
            }
        );
        assert_eq!(cust_windowed.top_radius_px, 0.0);
        assert_eq!(cust_windowed.bottom_radius_px, 7.0);

        let full_max = compute_modal_scrim_geometry(client, Some(ext), 1.0, false, true, false);
        let cust_max = compute_customize_scrim_geometry(full_max, 178);
        assert_eq!(cust_max.top_radius_px, 0.0);
        assert_eq!(cust_max.bottom_radius_px, 0.0);
    }

    #[test]
    fn local_utc_offset_minutes_is_bounded_and_consistent_with_civil_datetime() {
        use super::{current_unix_ms, local_utc_offset_minutes_for_unix_ms};
        use vetra_core::{civil_datetime_from_unix_ms, days_from_civil};

        let samples = [
            1_704_067_200_000_i64, // 2024-01-01T00:00:00Z (winter)
            1_719_792_000_000_i64, // 2024-07-01T00:00:00Z (summer / DST)
            current_unix_ms(),
        ];
        for ts in samples {
            let offset = local_utc_offset_minutes_for_unix_ms(ts);
            assert!(
                (-14 * 60..=14 * 60).contains(&offset),
                "expected valid UTC offset in minutes, got {offset}"
            );
            let utc = civil_datetime_from_unix_ms(ts, 0);
            let loc = civil_datetime_from_unix_ms(ts, offset);
            let utc_total =
                days_from_civil(utc.date) * 1440 + i64::from(utc.hour) * 60 + i64::from(utc.minute);
            let loc_total =
                days_from_civil(loc.date) * 1440 + i64::from(loc.hour) * 60 + i64::from(loc.minute);
            assert_eq!(loc_total - utc_total, i64::from(offset));
        }
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn dimming_scrim_hwnd_supports_zero_copy_opacity_factor_updates_and_passthrough_transition() {
        use super::{
            DimmingScrimInput, MODAL_SCRIM_ALPHA, ModalScrimGeometry, destroy_dimming_scrim_hwnd,
            ensure_dimming_scrim_hwnd, present_dimming_scrim_hwnd_with_factor,
            set_dimming_scrim_opacity_factor, set_dimming_scrim_passthrough,
        };
        use crate::fullscreen_anim::PhysicalRect;
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GetWindowLongPtrW, WS_EX_TRANSPARENT,
        };

        let scrim = ensure_dimming_scrim_hwnd(0, 0, DimmingScrimInput::Block);
        assert_ne!(scrim, 0);

        let ex_before = unsafe { GetWindowLongPtrW(scrim as HWND, GWL_EXSTYLE) };
        assert_eq!(ex_before & (WS_EX_TRANSPARENT as isize), 0);

        let geom = ModalScrimGeometry {
            rect: PhysicalRect {
                left: -30_500,
                top: -30_500,
                width: 24,
                height: 24,
            },
            top_radius_px: 7.0,
            bottom_radius_px: 7.0,
        };
        present_dimming_scrim_hwnd_with_factor(scrim, geom, MODAL_SCRIM_ALPHA, 0, false);
        assert!(set_dimming_scrim_opacity_factor(scrim, 128, false));
        assert!(set_dimming_scrim_opacity_factor(scrim, 255, false));
        assert!(set_dimming_scrim_opacity_factor(scrim, 0, false));

        set_dimming_scrim_passthrough(scrim);
        let ex_after = unsafe { GetWindowLongPtrW(scrim as HWND, GWL_EXSTYLE) };
        assert_ne!(ex_after & (WS_EX_TRANSPARENT as isize), 0);

        destroy_dimming_scrim_hwnd(scrim);
    }
}
