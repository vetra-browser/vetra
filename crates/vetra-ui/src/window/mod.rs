mod address_suggestions;
mod bookmarks;
mod bookmarks_bar;
mod customize;
mod downloads;
mod drag;
mod extensions;
mod find_bar;
mod hub;
mod input;
mod js_dialogs;
mod lifecycle;
mod menus;
mod modals;
mod page_menu;
mod permissions;
mod popup_host;
mod render_chrome;
mod render_viewport;
mod search_engines;
mod settings;
mod site_info;
mod startup;
mod state;
mod tab_drag;
mod tabs;
#[cfg(test)]
mod tests;
mod tooltip;
mod zoom;

use address_suggestions::AddressSuggestionsState;
use bookmarks::{
    BookmarkDragState, BookmarkDropTarget, BookmarkEditorField, BookmarkInlineEditorKind,
    BookmarkInlineEditorState, BookmarkPopupUiState, BookmarksPageUiState, SharedBookmarksStore,
    bookmarks_file_path,
};
use downloads::{SharedDownloadsStore, downloads_file_path, flush_shared_downloads_slot};
use drag::CustomizeParentGeometryKey;
use find_bar::FindBarUiState;
pub use hub::{AppConfig, run_app};
use hub::{
    ExitAllBatch, OpenBrowserWindowSpec, RecentlyClosedEntry, WindowHub, cascade_window_placement,
    open_browser_window, should_stage_periodic_session_snapshot,
};
use js_dialogs::{JsDialogUiState, PendingTabJsDialog};
use menus::{PopupCloseDisposition, advance_popup_close_slots};
use page_menu::PageContextMenuState;
use permissions::{BlockedPopupsUiState, PermissionPromptUiState, SitesSettingsUiState};
use popup_host::{
    PopupAreaPx, PopupHwndStyle, PopupPresentSpec, prepare_popup_hwnd_for_enter,
    present_prepared_popup_hwnd,
};
use search_engines::SearchEngineEditorState;
use settings::{PendingSettingsLeaveAction, SettingsTabState};
use site_info::SiteInfoUiState;
use startup::{StartupLoadQueue, ordered_tabs_for_window_close};
use state::{
    ChromeMetricsState, CloseConfirmState, DownloadsPopupState,
    EXTERNAL_FILE_DRAG_HOVER_RAISE_DWELL, FaviconUiState, FullscreenUiState, InternalPagesUiState,
    MainMenuPopupState, NavHistoryMenuState, SessionPersistenceState, TabContextMenuState,
    TabStripFileDropTarget, TabStripUiState, ToolbarCustomizeState,
    compute_tab_strip_file_drop_target,
};
use tabs::should_reload_button_click_ignore_cache;
use tooltip::ChromeTooltipState;
use zoom::PageZoomPopupUiState;

use crate::platform::{
    CUSTOMIZE_SCRIM_ALPHA, ClientCursorPoll, DimmingScrimInput, HighResTimerGuard,
    MODAL_SCRIM_ALPHA, ModalScrimGeometry, SavePageDialogStrings, StagedCustomizeOverlaySync,
    activate_browser_window, align_popup_hwnd_origin_for_anchor,
    align_popup_hwnd_origin_for_cursor, any_mouse_button_down, apply_anonymous_window_privacy,
    apply_background_test_window_fullscreen, apply_hidden_test_window_bounds, apply_window_z_order,
    bring_restarted_window_to_front, capture_cursor_screen_pos,
    clear_staged_customize_overlay_sync, client_point_to_screen_px,
    compute_customize_scrim_geometry, configure_drag_ghost_hwnd,
    configure_frameless_popup_menu_hwnd_hidden, configure_owned_floating_panel_hwnd_hidden,
    configure_owned_modal_dialog_hwnd, destroy_dimming_scrim_hwnd, ensure_dimming_scrim_hwnd,
    ensure_initial_window_maximized, ensure_initial_window_minimized,
    ensure_window_controls_diag_hook, escape_key_down, finalize_win32_fullscreen_transition,
    find_visible_dock_target_hwnd, flush_staged_customize_overlay_syncs, flush_window_paint_now,
    focus_owned_modal_dialog_hwnd, focus_owner_from_modal_popup_hwnd,
    get_window_client_origin_offset_px, get_window_outer_rect_px, hide_drag_ghost_hwnd,
    hide_window_immediately_for_exit, is_app_foreground_on_current_thread, is_background_test_mode,
    is_cursor_over_window, is_hwnd_minimized, is_persist_window_test_mode,
    is_point_inside_hwnd_rect, is_window_top_normal_window, left_mouse_button_down,
    local_utc_offset_minutes_for_unix_ms, make_popup_hwnd_clickthrough, move_drag_ghost_hwnd,
    move_window_pos_no_resize, notify_windows_taskbar_fullscreen, open_path_in_os,
    poll_client_cursor_logical, prepare_modal_exit_hwnds, prepare_tab_modal_exit_hwnds,
    present_dimming_scrim_hwnd_below, query_hwnd_client_logical_size, query_modal_scrim_geometry,
    quiesce_removed_gpui_hwnd, raise_window_below, raise_window_to_top_noactivate,
    raw_window_hwnd_usize, remove_gpui_window_cleanly, remove_gpui_window_handle_cleanly,
    request_system_window_move, resize_popup_hwnd, restore_interactive_popup_hwnd_raw,
    restore_maximized_window_for_drag, screen_point_to_client_logical, set_dimming_scrim_blocking,
    set_dimming_scrim_focus_target, set_dimming_scrim_opacity_factor, set_window_cloaked,
    set_window_enabled, should_persist_window_bounds, show_and_focus_owned_modal_dialog_hwnd,
    show_file_in_os_folder, show_initial_window_at_z_order, show_noactivate_popup_hwnd,
    show_owned_tab_modal_dialog_hwnd, show_pick_folder_dialog_blocking,
    show_save_page_dialog_blocking, show_window_in_background_test_mode, sort_hwnds_by_z_order,
    spawn_detached_restart, stage_customize_overlay_sync, sync_popup_hwnd_rect,
    toggle_window_maximized, update_non_minimized_windows, update_window_controls_hit_rect,
    was_menu_recently_closed, write_image_to_clipboard,
};
#[cfg(test)]
use crate::platform::{
    compute_customize_scrim_geometry_4_edges, configure_owned_floating_panel_hwnd,
    present_dimming_scrim_hwnd, present_dimming_scrim_hwnd_with_factor,
};
use crate::tab_layout::{
    DetachedDragHoverRaise, PINNED_ICON_ONLY_TAB_WIDTH_PX, TabBarLayout, TabBarLayoutInput,
    TabDragState, TabSwitchCtx, TabWidthSpec, VERTICAL_PINNED_TILE_MIN_WIDTH_PX,
    compute_detached_tab_grab_x, compute_reveal_tab_scroll_target_for_widths,
    compute_tab_bar_layout_with_specs, compute_tab_dock_insert_index,
    compute_tab_drag_autoscroll_delta, compute_tab_drag_visual_dx, compute_tab_strip_sync_deltas,
    compute_vertical_pinned_dock_insert_index, configure_tab_motion,
    estimate_snapped_control_outer_width, exceeds_tab_drag_threshold, gpui_round_half_toward_zero,
    gpui_round_to_device_px, is_point_in_tab_strip_dock_zone, is_tab_already_active, nav_icon_slot,
    predict_tab_slot_lefts, render_static_tab_leading_visual, resolve_tab_bar_fade_color,
    resolve_tab_compact_chrome_for_controls, sanitize_scale_factor, should_detach_tab_from_strip,
    snap_stroke_to_device_px, snap_to_device_px, step_tab_drag_reorder,
    step_vertical_pinned_2d_drag_reorder, step_vertical_pinned_titled_drag_reorder,
    sync_active_tab_to_engine, tab_icon_slot, vertical_pinned_grid_columns,
};
use crate::text_input::{TextInputController, TextInputKeyOutcome};
use crate::toolbar_drag::{
    ChromePanel, CrossfadeGhost, NewPanelDropSlot, PANEL_SEAM_DRAG_MIN_DY_PX, PaletteDragState,
    TOOLBAR_CROSSFADE_DURATION, TOOLBAR_DRAG_THRESHOLD_PX, ToolbarDragDropTarget, ToolbarDragState,
    ToolbarFadeGhost, ToolbarItemKey, ToolbarSlideOffset, collect_panel_seam_positions,
    compute_toolbar_insert_index_by_key, compute_toolbar_reorder_by_key,
    compute_toolbar_sync_slide_deltas, detect_single_moved_toolbar_item, global_panel_keys_for,
    hit_test_panel_seam_slot_2d, is_redundant_new_panel_slot, is_toolbar_layout_default,
    predict_toolbar_panel_sync_lefts, predict_toolbar_slot_lefts_by_key,
    resolve_toolbar_drag_drop_target, resolve_toolbar_item_resting_x, toolbar_crossfade_progress,
    toolbar_customize_pulse,
};
#[cfg(test)]
use crate::toolbar_drag::{
    available_palette_items, available_palette_items_with_active_drag,
    detect_single_moved_strip_item, hit_test_panel_seam_slot,
};
use crate::window_placement::{
    BrowserWindowOptionsSpec, DEFAULT_WINDOW_HEIGHT, DEFAULT_WINDOW_WIDTH, PreFullscreenGeometry,
    ResolvedInitialWindow, ViewportTransitionGuard, browser_window_options,
    next_tracked_window_placement, popup_overlay_window_options, resolve_initial_window_for_app,
    sample_window_placement_state, wait_for_next_pump_turn, window_monitor_physical_size,
    window_physical_size,
};

use gpui::{
    Animation, AnimationExt, AnyElement, App, Bounds, ClipboardItem, Context, FocusHandle, Hsla,
    Image as GpuiImage, ImageFormat, IntoElement, KeyDownEvent, MouseMoveEvent, Pixels, Point,
    Render, RenderImage, ScrollHandle, SharedString, TextAlign, TextRun, Window, WindowBounds,
    WindowControlArea, WindowHandle, WindowId, bounds, canvas, deferred, div, fill, point,
    prelude::*, px, rgba, size,
};
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tracing::{debug, error, info, trace, warn};
#[cfg(test)]
use vetra_core::TextInputState;
use vetra_core::{
    AppSettings, BrowserCommand, BrowserEvent, BrowserState, BrowsingHistory, ClosedTab,
    FaviconCache, HistoryEntryId, HistoryRetention, IdleUnloadTimeout, InternalPage, Language,
    MAX_CLOSED_TABS, PanelEdge, SavedSession, SavedWindowPlacement, SavedWindowSession,
    ScriptEngine, ScriptLogLevel, ShortcutAction, ShortcutBindings, SitePermissions, StyleSheet,
    Tab, TabAudioIconPosition, TabHistoryItem, TabId, TabLifecycle, ToolbarItem, UnloadPolicy,
    WindowControlsSide, civil_datetime_from_unix_ms, format_shortcut, format_wall_time,
    format_zoom_percent, is_recordable_history_url, map_key_to_us_qwerty, normalize_url,
    normalize_url_with_search_engines, parse_stylesheet,
};
use vetra_engine::{
    EngineEvent, EngineHostId, HostEngine, OpenTabDisposition, PumpWakeSignal, ViewportRect,
    WebEngine,
};

use crate::dialogs::{
    CLOSE_CONFIRM_DIALOG_HEIGHT, CLOSE_CONFIRM_DIALOG_WIDTH, CloseConfirmDialogView,
    FULLSCREEN_TOAST_HEIGHT, FullscreenToastView, MenuButtonIconConfig, ModalConfirmActionSpec,
    ModalConfirmPlacement, ModalConfirmSpec, ModalOverlayDriver, NavHistoryDirection,
    PageContextMenuView, PageSubmenuEvent, SubmenuEntry, SubmenuItemSpec, SubmenuPopupView,
    TabContextAction, ToolbarDragGhostView, ToolbarWidgetPopoverView, ToolbarWidgetSettingsState,
    clamp_context_menu_origin, clamp_submenu_origin, compute_modal_confirm_layout,
    compute_nav_history_menu_height, fullscreen_toast_copy, measure_fullscreen_toast_width,
    measure_nav_history_menu_width, measure_page_context_menu_width, measure_submenu_popup_width,
    page_context_menu_submenu_row_top_y, page_zoom_icon_glyph, render_menu_button_content,
    render_static_menu_button_content, resolve_page_context_menu_box_size,
    resolve_page_menu_shortcut_hints, resolve_tab_context_menu_hints,
    resolve_tab_move_submenu_hints, submenu_popup_height, toolbar_drag_ghost_size_for,
    toolbar_item_icon,
};
#[cfg(test)]
use crate::dialogs::{
    ToolbarContextMenuKind, toolbar_context_menu_height, toolbar_widget_popover_height,
};
use crate::fullscreen_anim;
use crate::fullscreen_anim::{
    DwmTransitionRequest, DwmTransitionStyle, query_window_visual_geometry,
};
use crate::motion::{
    ClosingTabGhost, CollapseMotionState, FULLSCREEN_TOAST_TOP_OFFSET_PX, ICON_SPIN_DURATION,
    ICON_SWAP_DURATION, InlineWidthSpringState, InteractiveMotion, TAB_UNLOADED_FAVICON_OPACITY,
    TabFaviconOpacityState, apply_press_tint, caret_blink_alpha, fullscreen_chrome_reveal_phase,
    is_fullscreen_toast_keep_zone, is_fullscreen_top_center_trigger, lerp_hsla, lerp_optional_hsla,
    m3_emphasized_decelerate, m3_standard, sample_icon_swap,
};
use crate::pages::{
    APP_AUTHOR_LABEL, APP_AUTHOR_URL, AboutPageActions, AboutPageData, CreditsPageActions,
    CreditsPageData, HistoryDayGroupView, HistoryEntryRowView, HistoryPageActions, HistoryPageData,
    LinkClickEditState, NewTabPageData, PendingLinkClickOp, PendingShortcutOp,
    SearchEngineItemView, SettingsPageActions, SettingsPageData, SettingsSection,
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
    AnimatedHorizontalReveal, BoundsProbe, ButtonVariant, IconGlyph, LinkClickDisposition,
    ResolvedLinkClick, SelectState, SmoothScrollHandle, TabStripScrollOverlay, UiLabel, UiPalette,
    VectorIcon, keyboard_scroll_target_top, new_smooth_scroll_handle,
    resolve_optical_baseline_delta, sync_window_hover_state, system_prefers_overlay_scrollbars,
};

const HISTORY_PAGE_INITIAL_LIMIT: usize = 200;
const HISTORY_PAGE_LOAD_MORE_STEP: usize = 200;

fn current_unix_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| vetra_core::num::u128_to_i64(d.as_millis()))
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

    fn take_due_snapshot(&mut self, now: Instant, force: bool) -> Option<BrowsingHistory> {
        if let Some(since) = self.dirty_since
            && (force || now.saturating_duration_since(since) >= SESSION_SAVE_DEBOUNCE)
        {
            self.dirty_since = None;
            Some(self.history.clone())
        } else {
            None
        }
    }

    fn flush_if_due(&mut self, path: &Path, now: Instant, force: bool) {
        if let Some(snapshot) = self.take_due_snapshot(now, force)
            && let Err(err) = snapshot.save_to_file(path)
        {
            warn!(%err, path = %path.display(), "Failed to save browsing history");
        }
    }
}

const fn internal_page_icon(page: InternalPage) -> IconGlyph {
    match page {
        InternalPage::NewTab => IconGlyph::Plus,
        InternalPage::Bookmarks(_) => IconGlyph::Bookmark,
        InternalPage::History => IconGlyph::History,
        InternalPage::Downloads => IconGlyph::Download,
        InternalPage::Extensions => IconGlyph::Puzzle,
        InternalPage::Settings(_) => IconGlyph::Settings,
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
pub(crate) const WINDOW_CONTROLS_TOTAL_WIDTH_PX: f32 = WINDOW_CONTROL_BTN_WIDTH_PX * 3.0;
const WINDOW_DRAG_HANDLE_MIN_WIDTH_PX: f32 = 28.0;
const TAB_OPEN_ANIM_DURATION: Duration = Duration::from_millis(165);
const TAB_OPEN_PRUNE_AFTER: Duration = Duration::from_millis(240);
const MAX_CLOSING_TAB_GHOSTS: usize = 8;
pub(crate) const TAB_CONTROL_INNER_HEIGHT_PX: f32 = 18.0;
pub(crate) const TAB_FAVICON_SIZE_PX: f32 = 16.0;
const DEFAULT_TAB_INNER_GAP_PX: f32 = 6.0;
const DEFAULT_TAB_FONT_SIZE_PX: f32 = 13.0;
const TAB_SCROLL_BTN_WIDTH_PX: f32 = 24.0;
const TAB_SCROLL_HOLD_INITIAL_DELAY: Duration = Duration::from_millis(300);
const TAB_SCROLL_HOLD_REPEAT_INTERVAL: Duration = Duration::from_millis(60);
pub(crate) const TAB_SPINNER_PERIOD_MS: u64 = 800;
pub(crate) const NAV_CONTROL_INNER_HEIGHT_PX: f32 = 18.0;
const NAV_HISTORY_HOLD_DELAY: Duration = Duration::from_millis(380);
const NAV_HISTORY_DRAG_DOWN_THRESHOLD_PX: f32 = 6.0;
pub(crate) const NAV_HISTORY_TOGGLE_DEBOUNCE: Duration = Duration::from_millis(250);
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

fn resolve_new_tab_btn_style(
    stylesheet: &StyleSheet,
    is_anonymous: bool,
) -> ResolvedInteractiveStyle {
    let classes: &[&str] = if is_anonymous {
        &["nav-btn", "anonymous"]
    } else {
        &["nav-btn"]
    };
    let mut resolved = resolve_interactive_style(stylesheet, Some("new-tab-btn"), classes);
    if !stylesheet_has_base_id_rule(stylesheet, "new-tab-btn") {
        let tab_classes: &[&str] = if is_anonymous {
            &["tab", "anonymous"]
        } else {
            &["tab"]
        };
        let tab_base = stylesheet.resolve(None, tab_classes);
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

pub(super) const STANDALONE_FAVICON_FADE_DURATION: Duration = Duration::from_millis(160);
pub(super) const STANDALONE_FAVICON_RETRY_COOLDOWN: Duration = Duration::from_secs(30);

pub(super) fn detect_favicon_image_format(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.is_empty() {
        return None;
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(ImageFormat::Png);
    }
    if bytes.starts_with(b"\x00\x00\x01\x00") {
        return Some(ImageFormat::Ico);
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(ImageFormat::Webp);
    }
    if bytes.starts_with(b"\xff\xd8\xff") {
        return Some(ImageFormat::Jpeg);
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some(ImageFormat::Gif);
    }
    if bytes.starts_with(b"BM") {
        return Some(ImageFormat::Bmp);
    }
    let mut trimmed = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    while let Some((&first, rest)) = trimmed.split_first() {
        if first.is_ascii_whitespace() {
            trimmed = rest;
        } else {
            break;
        }
    }
    if trimmed.starts_with(b"<") {
        let head_len = trimmed.len().min(512);
        let lower: Vec<u8> = trimmed[..head_len]
            .iter()
            .map(u8::to_ascii_lowercase)
            .collect();
        if !lower.starts_with(b"<!doctype html")
            && !lower.starts_with(b"<html")
            && lower.windows(4).any(|w| w == b"<svg")
        {
            return Some(ImageFormat::Svg);
        }
    }
    None
}

const MAX_DECODED_FAVICON_CACHE: usize = 512;

/// Bounded content-hash cache for decoded site favicons so hot `render()` paths
/// (such as `vetra://history` and `vetra://settings`) never re-decode PNGs every frame.
struct DecodedFaviconCache<T> {
    entries: HashMap<u128, Option<T>>,
    order: std::collections::VecDeque<u128>,
    max_entries: usize,
}

impl<T> Default for DecodedFaviconCache<T> {
    fn default() -> Self {
        Self::with_capacity(MAX_DECODED_FAVICON_CACHE)
    }
}

impl<T> DecodedFaviconCache<T> {
    fn with_capacity(max_entries: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: std::collections::VecDeque::new(),
            max_entries: max_entries.max(1),
        }
    }

    fn get_or_insert_with(&mut self, hash: u128, decode: impl FnOnce() -> Option<T>) -> Option<T>
    where
        T: Clone,
    {
        if let Some(cached) = self.entries.get(&hash) {
            return cached.clone();
        }
        let decoded = decode();
        if self.entries.len() >= self.max_entries
            && let Some(oldest) = self.order.pop_front()
        {
            self.entries.remove(&oldest);
        }
        self.order.push_back(hash);
        self.entries.insert(hash, decoded.clone());
        decoded
    }
}

struct HistoryQueryCache {
    revision: u64,
    search_query: String,
    language: Language,
    local_day_bucket: i64,
    total_entries_count: usize,
    groups: Vec<vetra_core::HistoryDayGroup>,
}

fn local_day_bucket(unix_ms: i64, offset_min: i32) -> i64 {
    unix_ms
        .saturating_add(i64::from(offset_min).saturating_mul(60_000))
        .div_euclid(86_400_000)
}

fn decode_favicon_render_image(favicon_bytes: &[u8], cx: &App) -> Option<Arc<RenderImage>> {
    let format = detect_favicon_image_format(favicon_bytes)?;
    let image = GpuiImage::from_bytes(format, favicon_bytes.to_vec());
    let render_image = image.to_image_data(cx.svg_renderer()).ok()?;
    (render_image.frame_count() > 0).then_some(render_image)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TabLeadingVisual {
    Internal(IconGlyph),
    LoadingSpinner,
    SiteFavicon,
    FallbackGlobe,
}

pub(crate) fn address_bar_text_for_tab(tab: &vetra_core::Tab) -> String {
    if tab.internal_page() == Some(InternalPage::NewTab) {
        String::new()
    } else {
        vetra_core::format_url_for_display(&tab.url)
    }
}

fn resolve_tab_leading_visual(
    tab: &vetra_core::Tab,
    has_decoded_favicon: bool,
) -> TabLeadingVisual {
    match tab.internal_page() {
        Some(InternalPage::NewTab) => TabLeadingVisual::Internal(IconGlyph::File),
        Some(InternalPage::Bookmarks(_)) => TabLeadingVisual::Internal(IconGlyph::Bookmark),
        Some(InternalPage::History) => TabLeadingVisual::Internal(IconGlyph::History),
        Some(InternalPage::Downloads) => TabLeadingVisual::Internal(IconGlyph::Download),
        Some(InternalPage::Extensions) => TabLeadingVisual::Internal(IconGlyph::Puzzle),
        Some(InternalPage::Settings(_)) => TabLeadingVisual::Internal(IconGlyph::Settings),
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

fn tab_css_classes(
    tab: &vetra_core::Tab,
    is_active: bool,
    is_anonymous: bool,
) -> Vec<&'static str> {
    let mut classes = vec!["tab"];
    if is_anonymous {
        classes.push("anonymous");
    }
    if tab.pinned {
        classes.push("pinned");
        if tab.is_pinned_icon_only() {
            classes.push("icon-only");
        }
    }
    if is_active {
        classes.push("active");
    }
    if tab.lifecycle == TabLifecycle::Unloaded {
        classes.push("unloaded");
    } else {
        if !tab.is_internal() && tab.is_loading {
            classes.push("loading");
        }
        if tab.shows_audio_indicator() {
            if tab.is_audible {
                classes.push("audible");
            }
            if tab.is_audio_muted {
                classes.push("muted");
            }
        }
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
    for panel in &settings.panels {
        if panel.auto_hide {
            state.set_panel_visible(&panel.id, false);
        }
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

fn permissions_file_path(session_path: &Path) -> PathBuf {
    session_path.with_file_name("permissions.cfg")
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
        if single.restore_into_with_options(state, settings.unload_background_tabs_on_startup) {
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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::window) struct EdgeHoverState {
    pub(in crate::window) near_left: bool,
    pub(in crate::window) near_right: bool,
    pub(in crate::window) near_bottom: bool,
}

#[derive(Debug, Clone, Copy)]
pub(in crate::window) struct SideAndBottomEdgeGeometry {
    pub(in crate::window) viewport_width: f32,
    pub(in crate::window) viewport_height: f32,
    pub(in crate::window) top_chrome_bottom_y: f32,
    pub(in crate::window) bottom_chrome_top_y: Option<f32>,
    pub(in crate::window) real_bottom_chrome_top_y: Option<f32>,
    pub(in crate::window) left_chrome_right_x: Option<f32>,
    pub(in crate::window) right_chrome_left_x: Option<f32>,
    pub(in crate::window) left_full_height: bool,
    pub(in crate::window) right_full_height: bool,
}

pub(in crate::window) fn compute_side_and_bottom_edge_hover(
    prev: EdgeHoverState,
    pointer: Option<(f32, f32)>,
    geom: SideAndBottomEdgeGeometry,
    menu_popup_open: bool,
) -> EdgeHoverState {
    let Some((px_x, py)) = pointer else {
        return EdgeHoverState {
            near_left: prev.near_left && menu_popup_open,
            near_right: prev.near_right && menu_popup_open,
            near_bottom: prev.near_bottom && menu_popup_open,
        };
    };
    let side_top = geom.top_chrome_bottom_y.max(0.0);
    let side_bottom = geom
        .real_bottom_chrome_top_y
        .unwrap_or(geom.viewport_height)
        .max(side_top);
    let in_full_height_band = py >= -2.0 && py <= geom.viewport_height + 2.0;
    let in_side_band = py >= side_top && py <= side_bottom;
    let in_left_band = if geom.left_full_height {
        in_full_height_band
    } else {
        in_side_band
    };
    let in_right_band = if geom.right_full_height {
        in_full_height_band
    } else {
        in_side_band
    };

    let left_threshold = geom
        .left_chrome_right_x
        .map_or(10.0, |right| (right + 4.0).max(10.0));
    let near_left = (prev.near_left && menu_popup_open)
        || (in_left_band && px_x >= -2.0 && px_x <= left_threshold);

    let right_threshold = geom
        .right_chrome_left_x
        .map_or((geom.viewport_width - 10.0).max(0.0), |left| {
            (left - 4.0).max(0.0)
        });
    let near_right = (prev.near_right && menu_popup_open)
        || (in_right_band && px_x >= right_threshold && px_x <= geom.viewport_width + 2.0);

    let bottom_threshold = geom
        .bottom_chrome_top_y
        .map_or((geom.viewport_height - 10.0).max(0.0), |top| {
            (top - 4.0).max(0.0)
        });
    let near_bottom = (prev.near_bottom && menu_popup_open)
        || (py >= bottom_threshold
            && py <= geom.viewport_height + 2.0
            && px_x >= -2.0
            && px_x <= geom.viewport_width + 2.0);

    EdgeHoverState {
        near_left,
        near_right,
        near_bottom,
    }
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
    let mut set = shortcuts.all_intercepted_canonical_shortcuts();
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

fn reconcile_settings_tab_section(
    last_section: &mut SettingsSection,
    active_section: SettingsSection,
    select_state: &mut SelectState,
    shortcut_edit: &mut ShortcutEditState,
    scroll_handle: &ScrollHandle,
    smooth_scroll: &SmoothScrollHandle,
) -> bool {
    if *last_section == active_section {
        return false;
    }
    *last_section = active_section;
    select_state.dismiss();
    if matches!(shortcut_edit, ShortcutEditState::Recording { .. }) {
        *shortcut_edit = ShortcutEditState::Idle;
    }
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LinkClickSelectOutcome {
    NoChange,
    SavedAndChanged,
    ConflictPending,
}

fn select_link_click_gesture(
    edit_state: &mut LinkClickEditState,
    bindings: &mut vetra_core::LinkClickBindings,
    action: vetra_core::LinkOpenAction,
    replace_index: Option<usize>,
    gesture: vetra_core::LinkClickGesture,
) -> LinkClickSelectOutcome {
    let assigned = bindings.gestures_for(action);
    let already_same = match replace_index {
        Some(idx) => assigned.get(idx).copied() == Some(gesture),
        None => assigned.contains(&gesture),
    };
    if already_same {
        *edit_state = LinkClickEditState::Idle;
        return LinkClickSelectOutcome::NoChange;
    }

    match bindings.assign_gesture(action, replace_index, gesture, false) {
        Ok(()) => {
            *edit_state = LinkClickEditState::Idle;
            LinkClickSelectOutcome::SavedAndChanged
        }
        Err(conflicting_action) => {
            *edit_state = LinkClickEditState::Conflict {
                action,
                conflicting_action,
                pending: PendingLinkClickOp::Assign {
                    replace_index,
                    gesture,
                },
            };
            LinkClickSelectOutcome::ConflictPending
        }
    }
}

fn reset_link_click_action(
    edit_state: &mut LinkClickEditState,
    bindings: &mut vetra_core::LinkClickBindings,
    action: vetra_core::LinkOpenAction,
) -> LinkClickSelectOutcome {
    if bindings.is_action_default(action) {
        *edit_state = LinkClickEditState::Idle;
        return LinkClickSelectOutcome::NoChange;
    }
    match bindings.reset_action(action, false) {
        Ok(()) => {
            *edit_state = LinkClickEditState::Idle;
            LinkClickSelectOutcome::SavedAndChanged
        }
        Err((conflicting_gesture, conflicting_action)) => {
            *edit_state = LinkClickEditState::Conflict {
                action,
                conflicting_action,
                pending: PendingLinkClickOp::ResetAction {
                    conflicting_gesture,
                },
            };
            LinkClickSelectOutcome::ConflictPending
        }
    }
}

fn confirm_pending_link_click_conflict(
    edit_state: &mut LinkClickEditState,
    bindings: &mut vetra_core::LinkClickBindings,
) -> bool {
    let current = std::mem::take(edit_state);
    match current {
        LinkClickEditState::Conflict {
            action, pending, ..
        } => match pending {
            PendingLinkClickOp::Assign {
                replace_index,
                gesture,
            } => {
                let _ = bindings.assign_gesture(action, replace_index, gesture, true);
                true
            }
            PendingLinkClickOp::ResetAction { .. } => {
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

fn are_all_shortcuts_and_link_clicks_default(
    shortcuts: &ShortcutBindings,
    link_clicks: &vetra_core::LinkClickBindings,
) -> bool {
    shortcuts.is_all_default() && link_clicks.is_all_default()
}

fn format_window_title(active_tab_title: Option<&str>) -> String {
    match active_tab_title.map(str::trim) {
        Some(title) if !title.is_empty() && title != APP_NAME => {
            format!("{title} • {APP_NAME}")
        }
        _ => APP_NAME.to_string(),
    }
}

fn format_anonymous_window_title(language: Language) -> String {
    format!("{} • {APP_NAME}", language.strings().anonymous_window_title)
}

#[derive(Clone)]
pub(super) struct TabVisualSnapshot {
    pub(super) id: TabId,
    pub(super) title: String,
    pub(super) is_pinned: bool,
    pub(super) is_pinned_icon_only: bool,
    pub(super) classes: Vec<&'static str>,
    pub(super) favicon_opacity: f32,
    pub(super) leading: TabLeadingVisual,
    pub(super) favicon: Option<Arc<RenderImage>>,
    pub(super) audio_glyph: Option<IconGlyph>,
    pub(super) audio_position: TabAudioIconPosition,
}

pub(super) type TabFadeGhost = CrossfadeGhost<TabVisualSnapshot>;

#[derive(Clone)]
struct ClosingTabVisual {
    ghost: ClosingTabGhost,
    snapshot: TabVisualSnapshot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CloseBatchKind {
    /// Close only the targeted tabs (closing the window if the last tab is closed).
    TabsOnly,
    /// Unload only the targeted tabs once every tab has approved leaving.
    UnloadTabs,
    /// Background automatic idle/scripted tab unload: runs the same `request_close_tab` check,
    /// silently declining and skipping any tab that triggers `beforeunload` without opening a modal.
    AutoUnloadIdleTabs,
    /// Close the window once every tab has approved closing; keep all tabs intact on cancel.
    CloseWindow,
    /// Approve every tab in this window for a multi-window exit/restart; keep all tabs alive
    /// until every open window approves (or release them all on cancel).
    ExitApproval,
}

#[derive(Debug, Clone)]
pub(super) struct CloseBatch {
    pub(super) kind: CloseBatchKind,
    pub(super) waiting_tab: Option<TabId>,
    pub(super) remaining: std::collections::VecDeque<TabId>,
    pub(super) approved: Vec<TabId>,
    /// Active tab before the batch began; restored after `UnloadTabs` finishes if still loaded.
    pub(super) restore_active_tab: Option<TabId>,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "root browser window holds independent mode, frame, and pending-action flags"
)]
struct VetraWindow {
    state: BrowserState,
    stylesheet: StyleSheet,
    script_engine: Option<ScriptEngine>,
    engine: Rc<dyn WebEngine>,
    host_attached: Rc<RefCell<bool>>,
    last_viewport: Rc<RefCell<ViewportRect>>,
    config: AppConfig,
    address: TextInputController,
    address_url_reveal: Rc<RefCell<crate::motion::AddressUrlRevealState>>,
    focus_handle: FocusHandle,
    theme_dirty: Arc<AtomicBool>,
    script_dirty: Arc<AtomicBool>,
    last_script_source: String,
    settings_dirty: Arc<AtomicBool>,
    _watcher: Option<RecommendedWatcher>,
    startup_system_window_frame: bool,
    restart_requested: Arc<AtomicBool>,
    window_hwnd: Arc<AtomicUsize>,
    window_scale_bits: Arc<AtomicU32>,
    pending_paint_flush: Arc<AtomicBool>,
    last_observed_bounds_state: ((i32, i32), (u32, u32), bool, bool),
    settings: AppSettings,
    shared_history: Arc<Mutex<SharedHistoryStore>>,
    shared_bookmarks: Arc<Mutex<SharedBookmarksStore>>,
    history_path: PathBuf,
    observed_history_revision: u64,
    prefers_overlay_scrollbars: bool,
    select_state: SelectState,
    pending_focus_address_bar: bool,
    pending_close_window: bool,
    main_menu: MainMenuPopupState,
    downloads_popup: DownloadsPopupState,
    extensions: extensions::ExtensionsUiState,
    close_confirm: CloseConfirmState,
    tab_context_menu: TabContextMenuState,
    page_context_menu: PageContextMenuState,
    address_suggestions: AddressSuggestionsState,
    permission_prompt: PermissionPromptUiState,
    js_dialogs: JsDialogUiState,
    find_bar: FindBarUiState,
    blocked_popups: BlockedPopupsUiState,
    page_zoom: PageZoomPopupUiState,
    bookmark_popup: BookmarkPopupUiState,
    bookmarks_bar: bookmarks_bar::BookmarksBarUiState,
    site_info: SiteInfoUiState,
    chrome_tooltip: ChromeTooltipState,
    pending_adopt_transfer_tab: Rc<Cell<Option<TabId>>>,
    startup_load_queue: Rc<RefCell<StartupLoadQueue>>,
    is_popup_window: bool,
    nav_history: NavHistoryMenuState,
    toolbar: ToolbarCustomizeState,
    widget_popover: WidgetPopoverState,
    fullscreen_ui: FullscreenUiState,
    favicons: FaviconUiState,
    tab_strip: TabStripUiState,
    chrome_metrics: ChromeMetricsState,
    internal_pages: InternalPagesUiState,
    viewport_guard: Rc<RefCell<ViewportTransitionGuard>>,
    session: SessionPersistenceState,
    window_hub: Rc<RefCell<WindowHub>>,
    host_id: EngineHostId,
    is_anonymous: bool,
    last_window_title: String,
}

pub(super) const DEFAULT_IDLE_UNLOAD_SWEEP_INTERVAL: Duration = Duration::from_secs(60);

pub(super) fn resolve_effective_unload_policy(timeout: IdleUnloadTimeout) -> UnloadPolicy {
    let mut policy = UnloadPolicy::from_timeout(timeout);
    if policy.enabled
        && let Some(ms) = std::env::var("VETRA_TEST_IDLE_UNLOAD_MS")
            .ok()
            .and_then(|raw| raw.trim().parse::<u64>().ok())
            .filter(|&ms| ms > 0)
    {
        policy.idle_unload_after = Duration::from_millis(ms);
    }
    policy
}

pub(super) fn idle_unload_sweep_interval() -> Duration {
    if let Some(ms) = std::env::var("VETRA_TEST_IDLE_SWEEP_MS")
        .ok()
        .and_then(|raw| raw.trim().parse::<u64>().ok())
        .filter(|&ms| ms > 0)
    {
        return Duration::from_millis(ms);
    }
    DEFAULT_IDLE_UNLOAD_SWEEP_INTERVAL
}

impl VetraWindow {
    pub(super) fn resolve_cached_favicon_image(
        &self,
        url: &str,
        cx: &App,
    ) -> Option<Arc<RenderImage>> {
        let (hash, bytes) = self.favicons.cache.get_with_hash(url)?;
        self.favicons
            .decoded_cache
            .borrow_mut()
            .get_or_insert_with(hash, || decode_favicon_render_image(&bytes, cx))
    }

    pub(super) fn ui_palette(&self) -> UiPalette {
        UiPalette::from_stylesheet_for_mode(&self.stylesheet, self.is_anonymous)
    }

    pub(super) fn resolve_chrome_style(
        &self,
        id: Option<&str>,
        classes: &[&str],
    ) -> vetra_core::style::StyleDeclaration {
        if self.is_anonymous {
            let mut ext = Vec::with_capacity(classes.len() + 1);
            ext.extend_from_slice(classes);
            ext.push("anonymous");
            self.stylesheet.resolve(id, &ext)
        } else {
            self.stylesheet.resolve(id, classes)
        }
    }

    pub(super) fn resolve_chrome_interactive(
        &self,
        id: Option<&str>,
        classes: &[&str],
    ) -> ResolvedInteractiveStyle {
        if self.is_anonymous {
            let mut ext = Vec::with_capacity(classes.len() + 1);
            ext.extend_from_slice(classes);
            ext.push("anonymous");
            resolve_interactive_style(&self.stylesheet, id, &ext)
        } else {
            resolve_interactive_style(&self.stylesheet, id, classes)
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "VetraWindow constructor wires hub handles, profile state, and engine bindings"
    )]
    fn new(
        window_hub: Rc<RefCell<WindowHub>>,
        host_id: EngineHostId,
        tab_id_allocator: Arc<AtomicU64>,
        restored_window: Option<&SavedWindowSession>,
        adopted_tab: Option<(Tab, bool)>,
        is_popup_window: bool,
        is_anonymous: bool,
        engine_rc: Rc<dyn WebEngine>,
        restart_requested: Arc<AtomicBool>,
        unsaved_favicons: Arc<Mutex<Option<FaviconCache>>>,
        shared_history: Arc<Mutex<SharedHistoryStore>>,
        shared_bookmarks: Arc<Mutex<SharedBookmarksStore>>,
        config: AppConfig,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let now = Instant::now();
        let init = init_window_bootstrap(
            WindowBootstrapArgs {
                tab_id_allocator,
                restored_window,
                adopted_tab,
                is_anonymous,
                engine_rc: &engine_rc,
                unsaved_favicons,
                config: &config,
                now,
            },
            window,
            cx,
        );

        Self {
            state: init.state,
            stylesheet: init.stylesheet,
            script_engine: init.script_engine,
            extensions: extensions::ExtensionsUiState::new(engine_rc.extensions_bridge_available()),
            engine: engine_rc,
            host_attached: Rc::new(RefCell::new(false)),
            last_viewport: Rc::new(RefCell::new(ViewportRect::default())),
            address: TextInputController::new(init.initial_addr, now)
                .with_paste_sanitizer(vetra_core::sanitize_address_bar_paste),
            address_url_reveal: Rc::new(RefCell::new(crate::motion::AddressUrlRevealState::new(
                now,
            ))),
            focus_handle: init.focus_handle,
            theme_dirty: init.theme_dirty,
            script_dirty: init.script_dirty,
            last_script_source: init.last_script_source,
            settings_dirty: init.settings_dirty,
            _watcher: init.watcher,
            startup_system_window_frame: init.startup_system_window_frame,
            restart_requested,
            window_hwnd: init.window_hwnd,
            window_scale_bits: init.window_scale_bits,
            pending_paint_flush: Arc::new(AtomicBool::new(true)),
            last_observed_bounds_state: init.last_observed_bounds_state,
            settings: init.settings,
            observed_history_revision: shared_history.lock().map_or(1, |g| g.revision),
            shared_history,
            shared_bookmarks,
            history_path: history_file_path(&config.session_path),
            config,
            prefers_overlay_scrollbars: system_prefers_overlay_scrollbars(),
            select_state: SelectState::new(),
            pending_focus_address_bar: init.pending_focus_address_bar,
            pending_close_window: false,
            main_menu: MainMenuPopupState::default(),
            downloads_popup: DownloadsPopupState::default(),
            close_confirm: CloseConfirmState::default(),
            tab_context_menu: TabContextMenuState::default(),
            page_context_menu: PageContextMenuState::default(),
            address_suggestions: AddressSuggestionsState::default(),
            permission_prompt: PermissionPromptUiState::default(),
            js_dialogs: JsDialogUiState::default(),
            find_bar: FindBarUiState::default(),
            blocked_popups: BlockedPopupsUiState::default(),
            page_zoom: PageZoomPopupUiState::default(),
            bookmark_popup: BookmarkPopupUiState::default(),
            bookmarks_bar: bookmarks_bar::BookmarksBarUiState::default(),
            site_info: SiteInfoUiState::default(),
            chrome_tooltip: ChromeTooltipState::default(),
            pending_adopt_transfer_tab: Rc::new(Cell::new(init.pending_adopt_id)),
            startup_load_queue: init.startup_load_queue,
            is_popup_window,
            nav_history: NavHistoryMenuState::default(),
            toolbar: ToolbarCustomizeState::default(),
            widget_popover: WidgetPopoverState::default(),
            fullscreen_ui: FullscreenUiState::new(!is_background_test_mode()),
            favicons: init.favicons,
            tab_strip: init.tab_strip,
            chrome_metrics: ChromeMetricsState::default(),
            internal_pages: InternalPagesUiState::new(now),
            viewport_guard: Rc::new(RefCell::new(ViewportTransitionGuard::default())),
            session: init.session,
            window_hub,
            host_id,
            is_anonymous,
            last_window_title: init.window_title,
        }
    }
}

struct WindowBootstrapArgs<'a> {
    tab_id_allocator: Arc<AtomicU64>,
    restored_window: Option<&'a SavedWindowSession>,
    adopted_tab: Option<(Tab, bool)>,
    is_anonymous: bool,
    engine_rc: &'a Rc<dyn WebEngine>,
    unsaved_favicons: Arc<Mutex<Option<FaviconCache>>>,
    config: &'a AppConfig,
    now: Instant,
}

struct WindowBootstrapResult {
    stylesheet: StyleSheet,
    settings: AppSettings,
    startup_system_window_frame: bool,
    state: BrowserState,
    pending_adopt_id: Option<TabId>,
    startup_load_queue: Rc<RefCell<StartupLoadQueue>>,
    favicons: FaviconUiState,
    session: SessionPersistenceState,
    tab_strip: TabStripUiState,
    initial_addr: String,
    pending_focus_address_bar: bool,
    window_title: String,
    script_engine: Option<ScriptEngine>,
    last_script_source: String,
    theme_dirty: Arc<AtomicBool>,
    script_dirty: Arc<AtomicBool>,
    settings_dirty: Arc<AtomicBool>,
    watcher: Option<RecommendedWatcher>,
    focus_handle: FocusHandle,
    window_hwnd: Arc<AtomicUsize>,
    window_scale_bits: Arc<AtomicU32>,
    last_observed_bounds_state: ((i32, i32), (u32, u32), bool, bool),
}

fn init_window_bootstrap(
    args: WindowBootstrapArgs<'_>,
    window: &mut Window,
    cx: &mut Context<VetraWindow>,
) -> WindowBootstrapResult {
    let stylesheet = load_stylesheet_file(&args.config.theme_path);
    let settings = AppSettings::load_from_file(&args.config.settings_path);
    let startup_system_window_frame = settings.system_window_frame;
    cx.set_reduce_motion(should_reduce_motion(&settings));
    let browser = init_window_browser_state(
        &settings,
        args.config,
        args.tab_id_allocator,
        args.restored_window,
        args.adopted_tab,
        args.is_anonymous,
        args.now,
    );
    let favicons = FaviconUiState::from_tabs(
        &browser.state.tabs,
        browser.favicon_cache,
        args.unsaved_favicons,
        args.now,
        cx,
    );
    let session = SessionPersistenceState::load_and_init(
        &browser.state,
        &settings,
        &args.config.session_path,
        args.restored_window,
        args.is_anonymous,
        window,
        cx,
    );
    let (script_engine, last_script_source) =
        init_window_script_engine(args.config, &settings, args.engine_rc);
    let (theme_dirty, script_dirty, settings_dirty, watcher) = init_window_watchers(args.config);
    let host = init_window_host_and_observers(
        window,
        &browser.window_title,
        startup_system_window_frame,
        cx,
    );
    WindowBootstrapResult {
        stylesheet,
        settings,
        startup_system_window_frame,
        state: browser.state,
        pending_adopt_id: browser.pending_adopt_id,
        startup_load_queue: browser.startup_load_queue,
        favicons,
        session,
        tab_strip: browser.tab_strip,
        initial_addr: browser.initial_addr,
        pending_focus_address_bar: browser.pending_focus_address_bar,
        window_title: browser.window_title,
        script_engine,
        last_script_source,
        theme_dirty,
        script_dirty,
        settings_dirty,
        watcher,
        focus_handle: host.focus_handle,
        window_hwnd: host.window_hwnd,
        window_scale_bits: host.window_scale_bits,
        last_observed_bounds_state: host.last_observed_bounds_state,
    }
}

struct InitialWindowBrowserState {
    state: BrowserState,
    favicon_cache: FaviconCache,
    pending_adopt_id: Option<TabId>,
    startup_load_queue: Rc<RefCell<StartupLoadQueue>>,
    tab_strip: TabStripUiState,
    initial_addr: String,
    pending_focus_address_bar: bool,
    window_title: String,
}

fn init_window_browser_state(
    settings: &AppSettings,
    config: &AppConfig,
    tab_id_allocator: Arc<AtomicU64>,
    restored_window: Option<&SavedWindowSession>,
    adopted_tab: Option<(Tab, bool)>,
    is_anonymous: bool,
    now: Instant,
) -> InitialWindowBrowserState {
    let mut state = BrowserState::with_tab_id_allocator(
        resolve_effective_unload_policy(settings.idle_unload_timeout),
        tab_id_allocator,
    );
    state.set_language(settings.language);
    let (favicon_cache, pending_adopt_id) = populate_window_initial_tabs(
        &mut state,
        settings,
        config,
        restored_window,
        adopted_tab,
        is_anonymous,
    );
    let startup_load_queue = build_startup_load_queue(&mut state, pending_adopt_id);
    apply_initial_auto_hide(&mut state, settings);
    let tab_strip = TabStripUiState::new(state.is_panel_visible("tab-bar"), state.active_tab, now);
    let initial_addr = state.active_tab().map_or_default(address_bar_text_for_tab);
    let pending_focus_address_bar = state
        .active_tab()
        .is_some_and(|t| t.internal_page() == Some(InternalPage::NewTab));
    let window_title = if is_anonymous {
        format_anonymous_window_title(settings.language)
    } else {
        format_window_title(state.active_tab().map(|t| t.title.as_str()))
    };
    InitialWindowBrowserState {
        state,
        favicon_cache,
        pending_adopt_id,
        startup_load_queue,
        tab_strip,
        initial_addr,
        pending_focus_address_bar,
        window_title,
    }
}

fn init_window_watchers(
    config: &AppConfig,
) -> (
    Arc<AtomicBool>,
    Arc<AtomicBool>,
    Arc<AtomicBool>,
    Option<RecommendedWatcher>,
) {
    let theme_dirty = Arc::new(AtomicBool::new(false));
    let script_dirty = Arc::new(AtomicBool::new(false));
    let settings_dirty = Arc::new(AtomicBool::new(false));
    let watcher = start_file_watcher(
        &config.theme_path,
        &config.script_path,
        &config.settings_path,
        theme_dirty.clone(),
        script_dirty.clone(),
        settings_dirty.clone(),
    );
    (theme_dirty, script_dirty, settings_dirty, watcher)
}

struct WindowHostBootstrap {
    focus_handle: FocusHandle,
    window_hwnd: Arc<AtomicUsize>,
    window_scale_bits: Arc<AtomicU32>,
    last_observed_bounds_state: ((i32, i32), (u32, u32), bool, bool),
}

fn init_window_host_and_observers(
    window: &mut Window,
    window_title: &str,
    _startup_system_window_frame: bool,
    cx: &mut Context<VetraWindow>,
) -> WindowHostBootstrap {
    let focus_handle = cx.focus_handle();
    focus_handle.focus(window, cx);
    install_window_observers(window, cx);
    window.set_window_title(window_title);
    let hwnd_raw = raw_window_hwnd_usize(window);
    ensure_window_controls_diag_hook(hwnd_raw);
    let sf = window.scale_factor();
    let b = window.bounds();
    let client_origin_px = client_point_to_screen_px(hwnd_raw, 0.0, 0.0, sf).unwrap_or((
        vetra_core::num::f32_to_i32((f32::from(b.origin.x) * sf).round()),
        vetra_core::num::f32_to_i32((f32::from(b.origin.y) * sf).round()),
    ));
    let last_observed_bounds_state = (
        client_origin_px,
        window_physical_size(window),
        is_hwnd_minimized(hwnd_raw),
        window.is_maximized(),
    );
    WindowHostBootstrap {
        focus_handle,
        window_hwnd: Arc::new(AtomicUsize::new(hwnd_raw)),
        window_scale_bits: Arc::new(AtomicU32::new(window.scale_factor().to_bits())),
        last_observed_bounds_state,
    }
}

fn resolve_initial_tracked_window_placement(
    restored_window: Option<&SavedWindowSession>,
    existing_disk_session: &SavedSession,
    window: &Window,
    cx: &App,
) -> Option<SavedWindowPlacement> {
    let initial_window_hint = restored_window
        .and_then(|w| w.window.clone())
        .or_else(|| existing_disk_session.window.clone());
    if initial_window_hint.is_some() || !should_persist_window_bounds() || is_background_test_mode()
    {
        return initial_window_hint;
    }
    let sampled = sample_window_placement_state(window, false);
    let display_uuid = window
        .display(cx)
        .and_then(|d| d.uuid().ok())
        .map(|u| u.to_string());
    next_tracked_window_placement(None, sampled, display_uuid.as_deref())
}

fn populate_window_initial_tabs(
    state: &mut BrowserState,
    settings: &AppSettings,
    config: &AppConfig,
    restored_window: Option<&SavedWindowSession>,
    adopted_tab: Option<(Tab, bool)>,
    is_anonymous: bool,
) -> (FaviconCache, Option<TabId>) {
    let favicons_path = favicons_cache_path(&config.session_path);
    if let Some((tab, live_in_engine)) = adopted_tab {
        let adopted_id = tab.id;
        let needs_transfer =
            live_in_engine && !tab.is_internal() && tab.lifecycle != TabLifecycle::Unloaded;
        state.tabs.push(tab);
        state.active_tab = Some(adopted_id);
        let cache = if is_anonymous {
            FaviconCache::default()
        } else {
            FaviconCache::load_from_file(&favicons_path)
        };
        return (cache, needs_transfer.then_some(adopted_id));
    }
    if is_anonymous {
        if let Some(restored) = restored_window
            && !restored.tabs.is_empty()
        {
            let mut active_id = None;
            for (idx, saved) in restored.tabs.iter().enumerate() {
                let is_active = idx == restored.active_index;
                let id = state.open_tab(saved.url.clone(), is_active);
                if let Some(tab) = state.tab_mut(id) {
                    if !saved.title.trim().is_empty() {
                        tab.title.clone_from(&saved.title);
                    }
                    tab.restore_nav_history(
                        saved.history.clone(),
                        saved.history_index,
                        settings.language,
                    );
                    if !is_active && !tab.is_internal() {
                        tab.lifecycle = TabLifecycle::Unloaded;
                    }
                }
                if is_active {
                    active_id = Some(id);
                }
            }
            if let Some(id) = active_id {
                state.active_tab = Some(id);
            }
        } else {
            let urls = if config.initial_urls.is_empty() {
                vec![InternalPage::NewTab.url().to_string()]
            } else {
                config.initial_urls.clone()
            };
            for (idx, url) in urls.into_iter().enumerate() {
                state.open_tab(url, idx == 0);
            }
        }
        return (FaviconCache::default(), None);
    }
    let cache = populate_initial_tabs_from_window(
        state,
        settings,
        &config.session_path,
        &config.initial_urls,
        restored_window,
    );
    (cache, None)
}

fn build_startup_load_queue(
    state: &mut BrowserState,
    pending_adopt_transfer_tab_id: Option<TabId>,
) -> Rc<RefCell<StartupLoadQueue>> {
    let active_id_init = state.active_tab;
    let startup_queued_ids: Vec<TabId> = state
        .tabs
        .iter()
        .filter(|t| {
            !t.is_internal()
                && !t.url.trim().is_empty()
                && t.lifecycle != TabLifecycle::Unloaded
                && Some(t.id) != active_id_init
                && Some(t.id) != pending_adopt_transfer_tab_id
        })
        .map(|t| t.id)
        .collect();
    if let Some(active_id) = active_id_init
        && Some(active_id) != pending_adopt_transfer_tab_id
        && let Some(active_tab) = state.tab_mut(active_id)
        && !active_tab.is_internal()
        && !active_tab.url.trim().is_empty()
        && active_tab.lifecycle != TabLifecycle::Unloaded
    {
        active_tab.begin_engine_session();
    }
    Rc::new(RefCell::new(StartupLoadQueue::new(startup_queued_ids)))
}

fn decode_initial_tab_favicons(
    tabs: &[Tab],
    now: Instant,
    cx: &App,
) -> (
    HashMap<TabId, Arc<RenderImage>>,
    HashMap<TabId, TabFaviconOpacityState>,
) {
    let mut initial_tab_favicons = HashMap::new();
    let mut initial_favicon_opacity = HashMap::new();
    for tab in tabs {
        if let Some(ref png) = tab.favicon_png
            && let Some(render_img) = decode_favicon_render_image(png, cx)
        {
            let is_unloaded = tab.lifecycle == TabLifecycle::Unloaded;
            initial_tab_favicons.insert(tab.id, render_img);
            initial_favicon_opacity.insert(
                tab.id,
                TabFaviconOpacityState::new_settled(is_unloaded, now),
            );
        }
    }
    (initial_tab_favicons, initial_favicon_opacity)
}

fn init_window_script_engine(
    config: &AppConfig,
    settings: &AppSettings,
    engine_rc: &Rc<dyn WebEngine>,
) -> (Option<ScriptEngine>, String) {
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
    engine_rc.set_defer_background_tab_media(settings.defer_background_tab_media);
    engine_rc.set_animations_enabled(settings.animations);
    (script_engine, last_script_source)
}

fn install_window_observers(window: &mut Window, cx: &mut Context<VetraWindow>) {
    cx.observe_window_activation(window, |this, window, cx| {
        if window.is_window_active() {
            if this.address.focused {
                this.focus_handle.focus(window, cx);
                let _ = this.engine.focus_host();
            }
            this.stage_unsaved_session_snapshot(Instant::now());
        } else {
            let mut changed = this.select_state.dismiss();
            if this.dismiss_popup_menus_on_owner_deactivation(cx) {
                changed = true;
            }
            if changed {
                cx.notify();
            }
        }
    })
    .detach();

    cx.observe_window_bounds(window, |this, window, cx| {
        let sf = window.scale_factor();
        this.window_scale_bits
            .store(sf.to_bits(), Ordering::Relaxed);
        this.refresh_tracked_window_placement(window, cx);
        this.stage_unsaved_session_snapshot(Instant::now());
        let win_phys = window_physical_size(window);
        let hwnd_raw = this.window_hwnd.load(Ordering::Relaxed);
        let b = window.bounds();
        let client_origin_px = client_point_to_screen_px(hwnd_raw, 0.0, 0.0, sf).unwrap_or((
            vetra_core::num::f32_to_i32((f32::from(b.origin.x) * sf).round()),
            vetra_core::num::f32_to_i32((f32::from(b.origin.y) * sf).round()),
        ));
        let next_bounds_state = (
            client_origin_px,
            win_phys,
            is_hwnd_minimized(hwnd_raw),
            window.is_maximized(),
        );
        let bounds_changed = this.last_observed_bounds_state != next_bounds_state;
        if bounds_changed {
            this.last_observed_bounds_state = next_bounds_state;
            if this.is_any_popup_menu_open(cx) {
                this.close_all_popup_menus(cx);
            }
            if this.is_permission_prompt_open(cx) {
                this.close_permission_prompt_popup(true, cx);
            }
            if !next_bounds_state.2 {
                this.pending_paint_flush.store(true, Ordering::Release);
            }
            cx.notify();
        }
        this.sync_js_dialog_for_active_tab(window, cx);
        this.sync_find_bar_for_active_tab(window, cx);
        if !this.visual_fullscreen() {
            this.sync_customize_toolbar_bar_window(window, cx);
        }
        if *this.host_attached.borrow() && this.is_fullscreen() {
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
        weak_for_close
            .update(cx, |this, cx| {
                this.handle_window_close_requested(window, cx)
            })
            .unwrap_or(true)
    });
}

impl Drop for VetraWindow {
    fn drop(&mut self) {
        if self.internal_pages.settings_slider_dragging {
            self.internal_pages.settings_slider_dragging = false;
            let persistence = self.window_hub.borrow().settings_persistence.clone();
            persistence.flush_now(Some(self.settings.clone()));
        }
        self.sync_session_persistence(Instant::now(), true);
        let _ = self.sync_history_persistence(Instant::now(), true);
    }
}

fn style_border_widths(decl: &vetra_core::style::StyleDeclaration) -> (f32, f32, f32, f32) {
    let base = decl.border.map_or(0.0, |b| b.width.max(0.0));
    let top = decl.border_top.map_or(base, |b| b.width.max(0.0));
    let right = decl.border_right.map_or(base, |b| b.width.max(0.0));
    let bottom = decl.border_bottom.map_or(base, |b| b.width.max(0.0));
    let left = decl.border_left.map_or(base, |b| b.width.max(0.0));
    (top, right, bottom, left)
}

#[derive(Default)]
pub(super) struct WidgetPopoverState {
    pub(super) opening: bool,
    pub(super) open_gen: u64,
    pub(super) window: Option<WindowHandle<ToolbarWidgetPopoverView>>,
    pub(super) closing_window: Option<WindowHandle<ToolbarWidgetPopoverView>>,
    pub(super) hwnd: usize,
    pub(super) closing_hwnd: usize,
    pub(super) target: Option<(ChromePanel, usize, ToolbarItem)>,
    pub(super) pending_open_target: Option<(ChromePanel, usize)>,
    pub(super) closed_at: Option<(ChromePanel, usize, Instant)>,
    pub(super) last_parent_context: Option<(Bounds<Pixels>, Bounds<Pixels>, f32)>,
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
        .when(dashed, gpui::Styled::border_dashed)
        .border_color(border_color)
        .when_some(fill, gpui::Styled::bg)
}

fn customize_settings_badge_overlay(
    border_insets: (f32, f32, f32, f32),
    icon_color: Hsla,
    bg_color: Hsla,
) -> gpui::Div {
    let (bt, br, _, _) = border_insets;
    div()
        .absolute()
        .top(px(-bt + 1.0))
        .right(px(-br + 1.0))
        .w(px(12.0))
        .h(px(12.0))
        .rounded(px(6.0))
        .bg(bg_color)
        .flex()
        .items_center()
        .justify_center()
        .text_color(icon_color)
        .child(VectorIcon::new(IconGlyph::Settings).size(8.5))
}

fn style_horizontal_pad_and_border(decl: &vetra_core::style::StyleDeclaration) -> f32 {
    let pad_x = decl
        .padding
        .map_or(0.0, |p| p.left.max(0.0) + p.right.max(0.0));
    let border_l = decl
        .border_left
        .or(decl.border)
        .map_or(0.0, |b| b.width.max(0.0));
    let border_r = decl
        .border_right
        .or(decl.border)
        .map_or(0.0, |b| b.width.max(0.0));
    pad_x + border_l + border_r
}

fn style_vertical_pad_and_border(decl: &vetra_core::style::StyleDeclaration) -> f32 {
    let pad_y = decl
        .padding
        .map_or(0.0, |p| p.top.max(0.0) + p.bottom.max(0.0));
    let border_t = decl
        .border_top
        .or(decl.border)
        .map_or(0.0, |b| b.width.max(0.0));
    let border_b = decl
        .border_bottom
        .or(decl.border)
        .map_or(0.0, |b| b.width.max(0.0));
    pad_y + border_t + border_b
}

fn style_horizontal_pad_and_max_border(style: &ResolvedInteractiveStyle) -> f32 {
    let base_pad_border = style_horizontal_pad_and_border(&style.base);
    if let Some(hover_b) = style.hover.border {
        let pad_x = style
            .base
            .padding
            .map_or(0.0, |p| p.left.max(0.0) + p.right.max(0.0));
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
    let mut required_px = f32::from(vetra_core::TAB_MIN_WIDTH_LOWER_PX);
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
    vetra_core::num::f32_to_u16(required_px.ceil()).clamp(
        vetra_core::TAB_MIN_WIDTH_LOWER_PX,
        vetra_core::TAB_MAX_WIDTH_UPPER_PX,
    )
}

fn style_horizontal_margin(decl: &vetra_core::style::StyleDeclaration) -> f32 {
    decl.margin.map_or(0.0, |m| m.left + m.right)
}

fn style_horizontal_outer_insets(decl: &vetra_core::style::StyleDeclaration) -> f32 {
    style_horizontal_pad_and_border(decl) + style_horizontal_margin(decl)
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
    theme_path: &Path,
    script_path: &Path,
    settings_path: &Path,
    theme_dirty: Arc<AtomicBool>,
    script_dirty: Arc<AtomicBool>,
    settings_dirty: Arc<AtomicBool>,
) -> Option<RecommendedWatcher> {
    let watch_dir = theme_path
        .parent()
        .or_else(|| settings_path.parent())?
        .to_path_buf();
    let theme_name = theme_path.file_name().map(std::ffi::OsStr::to_os_string);
    let script_name = script_path.file_name().map(std::ffi::OsStr::to_os_string);
    let settings_name = settings_path.file_name().map(std::ffi::OsStr::to_os_string);

    let mut watcher = notify::recommended_watcher(move |res: Result<Event, notify::Error>| {
        if let Ok(event) = res {
            for p in event.paths {
                let name = p.file_name().map(std::ffi::OsStr::to_os_string);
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
