mod address_suggestions;
mod downloads;
mod drag;
mod hub;
mod input;
mod js_dialogs;
mod lifecycle;
mod menus;
mod modals;
mod page_menu;
mod permissions;
mod render_chrome;
mod render_viewport;
mod search_engines;
mod settings;
mod startup;
mod tab_drag;
mod tabs;
#[cfg(test)]
mod tests;
mod tooltip;
mod zoom;

use address_suggestions::AddressSuggestionsState;
use downloads::{SharedDownloadsStore, downloads_file_path, flush_shared_downloads_slot};
#[cfg(test)]
use drag::CustomizeParentGeometryKey;
use hub::*;
pub use hub::{AppConfig, run_app};
use js_dialogs::{JsDialogUiState, PendingTabJsDialog};
use menus::{PopupCloseDisposition, advance_popup_close_slots};
use page_menu::PageContextMenuState;
use permissions::{BlockedPopupsUiState, PermissionPromptUiState, SitesSettingsUiState};
use search_engines::SearchEngineEditorState;
use settings::{PendingSettingsLeaveAction, SettingsTabState};
use startup::*;
use tab_drag::DetachedTabDragState;
use tabs::should_reload_button_click_ignore_cache;
use tooltip::ChromeTooltipState;
use zoom::PageZoomPopupUiState;

use crate::platform::*;
use crate::tab_layout::*;
use crate::text_input::{TextInputController, TextInputKeyOutcome};
use crate::toolbar_drag::*;
use crate::window_placement::*;

use gpui::{
    Animation, AnimationExt, AnyElement, App, Bounds, ClipboardItem, Context, FocusHandle, Hsla,
    Image as GpuiImage, ImageFormat, IntoElement, KeyDownEvent, MouseMoveEvent, Pixels, Point,
    Render, RenderImage, ScrollHandle, SharedString, TextAlign, TextRun, Window, WindowBounds,
    WindowControlArea, WindowHandle, WindowId, bounds, canvas, deferred, div, fill, point,
    prelude::*, px, rgba, size,
};
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use raw_window_handle::HasWindowHandle;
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
    AppSettings, AwakeClock, BrowserCommand, BrowserEvent, BrowserState, BrowsingHistory,
    ClosedTab, FaviconCache, HistoryClearRange, HistoryEntryId, HistoryRetention,
    IdleUnloadTimeout, InternalPage, Language, MAX_CLOSED_TABS, SavedSession, SavedWindowPlacement,
    SavedWindowSession, ScriptEngine, ScriptLogLevel, ShortcutAction, ShortcutBindings,
    SitePermissions, StyleSheet, Tab, TabAudioIconPosition, TabHistoryDeltaPlan, TabHistoryItem,
    TabId, TabLifecycle, TabUrlNavPlan, ToolbarItem, UnloadPolicy, WindowControlsSide,
    civil_datetime_from_unix_ms, days_from_civil, format_shortcut, format_wall_time,
    format_zoom_percent, is_recordable_history_url, map_key_to_us_qwerty, normalize_url,
    normalize_url_with_search_engines, parse_stylesheet,
};
use vetra_engine::{
    EngineEvent, EngineHostId, HostEngine, NavigationHistoryEntry, OpenTabDisposition,
    PumpWakeSignal, ViewportRect, WebEngine,
};

use crate::dialogs::{
    CLOSE_CONFIRM_DIALOG_HEIGHT, CLOSE_CONFIRM_DIALOG_WIDTH, CUSTOMIZE_TOOLBAR_PALETTE_WIDTH,
    CloseConfirmDialogView, CustomizeToolbarBarView, FULLSCREEN_TOAST_HEIGHT, FullscreenToastView,
    MENU_POPUP_HEIGHT, MenuButtonIconConfig, MenuPopupView, ModalConfirmActionSpec,
    ModalConfirmPlacement, ModalConfirmSpec, ModalOverlayDriver, NavHistoryDirection,
    NavHistoryMenuAction, NavHistoryMenuEntry, NavHistoryMenuView, PageContextMenuView,
    PageSubmenuEvent, SubmenuEntry, SubmenuItemSpec, SubmenuPopupView, TabContextAction,
    TabContextMenuFlags, TabContextMenuView, TabMoveWindowTarget, TabSubmenuEvent,
    ToolbarContextMenuView, ToolbarDragGhostView, ToolbarReloadActionSpec,
    ToolbarWidgetPopoverCallbacks, ToolbarWidgetPopoverView, ToolbarWidgetSettingsState,
    WIDGET_POPOVER_GAP_BELOW_ITEM_PX, clamp_context_menu_origin, clamp_submenu_origin,
    compute_customize_palette_height, compute_modal_confirm_layout,
    compute_nav_history_menu_height, fullscreen_toast_copy, measure_fullscreen_toast_width,
    measure_main_menu_width, measure_nav_history_menu_width, measure_page_context_menu_width,
    measure_submenu_popup_width, measure_tab_context_menu_width,
    measure_toolbar_context_menu_width, page_context_menu_submenu_row_top_y, page_zoom_icon_glyph,
    render_menu_button_content, render_static_menu_button_content,
    resolve_page_context_menu_box_size, resolve_page_menu_shortcut_hints,
    resolve_tab_context_menu_flags, resolve_tab_context_menu_hints, resolve_tab_move_submenu_hints,
    submenu_popup_height, tab_context_menu_height, tab_context_menu_move_row_top_y,
    toolbar_context_menu_height, toolbar_drag_ghost_size_for, toolbar_item_icon,
    toolbar_widget_popover_height, toolbar_widget_popover_width,
};
use crate::fullscreen_anim;
use crate::fullscreen_anim::{
    DwmFullscreenAnimator, DwmTransitionRequest, DwmTransitionStyle, query_window_visual_geometry,
};
use crate::motion::{
    ClosingTabGhost, CollapseMotionState, FULLSCREEN_TOAST_TOP_OFFSET_PX, ICON_SPIN_DURATION,
    ICON_SWAP_DURATION, InlineWidthSpringState, InteractiveMotion, TAB_UNLOADED_FAVICON_OPACITY,
    TabBarSlideState, TabFaviconOpacityState, TabScrollButtonsState, apply_press_tint,
    caret_blink_alpha, fullscreen_chrome_reveal_phase, is_fullscreen_toast_keep_zone,
    is_fullscreen_top_center_trigger, lerp_hsla, lerp_optional_hsla, m3_emphasized_decelerate,
    m3_standard, sample_icon_swap,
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
    MenuItemSubtitle, MenuItemSubtitleLeading, ResolvedLinkClick, SelectState, SmoothScrollHandle,
    TabStripScrollOverlay, UiLabel, UiPalette, VectorIcon, keyboard_scroll_target_top,
    new_smooth_scroll_handle, resolve_optical_baseline_delta, sync_window_hover_state,
    system_prefers_overlay_scrollbars,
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
        InternalPage::History => IconGlyph::History,
        InternalPage::Downloads => IconGlyph::Download,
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
        Some(InternalPage::NewTab) => TabLeadingVisual::Internal(IconGlyph::Plus),
        Some(InternalPage::History) => TabLeadingVisual::Internal(IconGlyph::History),
        Some(InternalPage::Downloads) => TabLeadingVisual::Internal(IconGlyph::Download),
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

struct VetraWindow {
    state: BrowserState,
    stylesheet: StyleSheet,
    script_engine: Option<ScriptEngine>,
    engine: Rc<dyn WebEngine>,
    host_attached: Rc<RefCell<bool>>,
    last_viewport: Rc<RefCell<ViewportRect>>,
    config: AppConfig,
    address: TextInputController,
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
    tab_strip_bar_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    tab_strip_viewport_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    tab_drag: Option<TabDragState>,
    tab_drag_generation: u64,
    detached_tab_drag: Option<DetachedTabDragState>,
    detached_tab_drag_generation: u64,
    tab_slide_offsets: HashMap<TabId, ToolbarSlideOffset>,
    tab_strip_extra_width: ToolbarSlideOffset,
    tab_slide_last_step: Option<Instant>,
    tab_fade_ghosts: Vec<TabFadeGhost>,
    tab_item_fade_in: HashMap<TabId, Instant>,
    opening_tabs: HashMap<TabId, Option<Instant>>,
    closing_tabs: Vec<ClosingTabVisual>,
    reload_spin_nonce: u64,
    reload_btn_was_stop: Cell<bool>,
    reload_btn_swap_nonce: Cell<u64>,
    reload_last_anim: Cell<ReloadIconAnim>,
    window_hwnd: Arc<AtomicUsize>,
    window_scale_bits: Arc<AtomicU32>,
    pending_paint_flush: Arc<AtomicBool>,
    last_observed_bounds_state: ((u32, u32), bool, bool),
    settings: AppSettings,
    settings_tabs: HashMap<TabId, SettingsTabState>,
    history_search: TextInputController,
    history_scroll: ScrollHandle,
    history_smooth_scroll: SmoothScrollHandle,
    history_clear_range: HistoryClearRange,
    history_selected_ids: HashSet<HistoryEntryId>,
    history_selection_anchor: Option<HistoryEntryId>,
    downloads_search: TextInputController,
    downloads_scroll: ScrollHandle,
    downloads_smooth_scroll: SmoothScrollHandle,
    downloads_filter: vetra_core::DownloadFilter,
    history_visible_limit: usize,
    shared_history: Arc<Mutex<SharedHistoryStore>>,
    history_path: PathBuf,
    observed_history_revision: u64,
    tab_active_visit: HashMap<TabId, (usize, HistoryEntryId, bool)>,
    prefers_overlay_scrollbars: bool,
    select_state: SelectState,
    pending_focus_address_bar: bool,
    pending_close_window: bool,
    about_scroll: ScrollHandle,
    about_smooth_scroll: SmoothScrollHandle,
    credits_scroll: ScrollHandle,
    credits_smooth_scroll: SmoothScrollHandle,
    credits_expanded: HashSet<String>,
    menu_btn_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    menu_popup_opening: bool,
    menu_popup_open_gen: u64,
    menu_window: Option<WindowHandle<MenuPopupView>>,
    closing_menu_window: Option<WindowHandle<MenuPopupView>>,
    menu_popup_hwnd: usize,
    closing_menu_hwnd: usize,
    menu_popup_closed_at: Option<Instant>,
    downloads_popup_opening: bool,
    downloads_popup_open_gen: u64,
    downloads_window: Option<WindowHandle<crate::dialogs::DownloadsPopupView>>,
    closing_downloads_window: Option<WindowHandle<crate::dialogs::DownloadsPopupView>>,
    downloads_popup_hwnd: usize,
    closing_downloads_hwnd: usize,
    downloads_popup_closed_at: Option<Instant>,
    close_confirm_opening: bool,
    close_confirm_window: Option<WindowHandle<CloseConfirmDialogView>>,
    close_confirm_hwnd: usize,
    close_confirm_scrim_hwnd: usize,
    closing_confirm_window: Option<WindowHandle<CloseConfirmDialogView>>,
    closing_confirm_hwnd: usize,
    closing_confirm_scrim_cell: Option<Rc<Cell<usize>>>,
    active_before_unload_tab: Option<TabId>,
    active_close_batch: Option<CloseBatch>,
    exit_approved_tabs: Vec<TabId>,
    confirmed_single_window_close: bool,
    popup_dismiss_watcher_gen: u64,
    active_popup_hwnds: Vec<usize>,
    right_pressed_tab: Option<TabId>,
    middle_pressed_tab: Option<TabId>,
    tab_context_menu_opening: bool,
    tab_context_menu_open_gen: u64,
    tab_context_menu_window: Option<WindowHandle<TabContextMenuView>>,
    closing_tab_context_menu_window: Option<WindowHandle<TabContextMenuView>>,
    tab_context_menu_hwnd: usize,
    closing_tab_context_menu_hwnd: usize,
    tab_context_menu_rect_px: Option<(i32, i32, i32, i32, f32)>,
    tab_context_menu_area_px: Option<(i32, i32, i32, i32)>,
    tab_context_menu_target: Option<(TabId, TabContextMenuFlags)>,
    tab_submenu_opening: bool,
    tab_submenu_window: Option<WindowHandle<SubmenuPopupView>>,
    closing_tab_submenu_window: Option<WindowHandle<SubmenuPopupView>>,
    tab_submenu_hwnd: usize,
    tab_submenu_timer_gen: u64,
    page_context_menu: PageContextMenuState,
    address_suggestions: AddressSuggestionsState,
    permission_prompt: PermissionPromptUiState,
    js_dialogs: JsDialogUiState,
    blocked_popups: BlockedPopupsUiState,
    page_zoom: PageZoomPopupUiState,
    chrome_tooltip: ChromeTooltipState,
    pending_adopt_transfer_tab: Rc<Cell<Option<TabId>>>,
    startup_load_queue: Rc<RefCell<StartupLoadQueue>>,
    is_popup_window: bool,
    nav_back_btn_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    nav_fwd_btn_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    right_pressed_nav: Option<NavHistoryDirection>,
    nav_press_state: Option<NavButtonPressState>,
    nav_press_generation: u64,
    nav_hold_task: Rc<RefCell<Option<gpui::Task<()>>>>,
    nav_history_menu_opening: bool,
    nav_history_menu_open_gen: u64,
    nav_history_menu_window: Option<WindowHandle<NavHistoryMenuView>>,
    closing_nav_history_menu_window: Option<WindowHandle<NavHistoryMenuView>>,
    nav_history_menu_hwnd: usize,
    closing_nav_history_menu_hwnd: usize,
    nav_history_menu_context: Option<(Option<TabId>, NavHistoryDirection)>,
    nav_history_menu_closed_at: Option<(NavHistoryDirection, Instant)>,
    nav_history_cache: HashMap<TabId, (Vec<NavigationHistoryEntry>, Vec<NavigationHistoryEntry>)>,
    customize_toolbar_active: bool,
    customize_toolbar_started_at: Option<Instant>,
    customize_toolbar_snapshot: Option<drag::CustomizeToolbarSnapshot>,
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
    toolbar_context_menu_open_gen: u64,
    toolbar_context_menu_window: Option<WindowHandle<ToolbarContextMenuView>>,
    closing_toolbar_context_menu_window: Option<WindowHandle<ToolbarContextMenuView>>,
    toolbar_context_menu_hwnd: usize,
    closing_toolbar_context_menu_hwnd: usize,
    widget_popover: WidgetPopoverState,
    customize_toolbar_bar_opening: bool,
    customize_toolbar_bar_window: Option<WindowHandle<CustomizeToolbarBarView>>,
    customize_toolbar_bar_hwnd: usize,
    customize_toolbar_bar_last_anchor: Option<(i32, i32, i32, i32, f32)>,
    customize_toolbar_last_parent_geom: Option<drag::CustomizeParentGeometryKey>,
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
    site_favicons: HashMap<String, Arc<RenderImage>>,
    site_favicon_fade_in: HashMap<String, Instant>,
    in_flight_standalone_favicons: HashSet<String>,
    failed_standalone_favicons: HashMap<String, Instant>,
    tab_audio_reveal: RefCell<HashMap<TabId, CollapseMotionState>>,
    favicon_cache: FaviconCache,
    decoded_favicon_cache: RefCell<DecodedFaviconCache<Arc<RenderImage>>>,
    history_query_cache: Option<HistoryQueryCache>,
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
    last_periodic_session_stage_at: Option<Instant>,
    window_hub: Rc<RefCell<WindowHub>>,
    host_id: EngineHostId,
    is_anonymous: bool,
    awake_clock: AwakeClock,
    last_sweep_awake: Duration,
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
        let (hash, bytes) = self.favicon_cache.get_with_hash(url)?;
        self.decoded_favicon_cache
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

    #[allow(clippy::too_many_arguments)]
    fn new(
        window_hub: Rc<RefCell<WindowHub>>,
        host_id: EngineHostId,
        tab_id_allocator: Arc<AtomicU64>,
        restored_window: Option<SavedWindowSession>,
        adopted_tab: Option<(Tab, bool)>,
        is_popup_window: bool,
        is_anonymous: bool,
        engine_rc: Rc<dyn WebEngine>,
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
        let mut state = BrowserState::with_tab_id_allocator(
            resolve_effective_unload_policy(settings.idle_unload_timeout),
            tab_id_allocator,
        );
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
        let (favicon_cache, pending_adopt_transfer_tab_id) =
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
                (cache, needs_transfer.then_some(adopted_id))
            } else if is_anonymous {
                let mut cache = FaviconCache::default();
                if let Some(restored) = restored_window.as_ref()
                    && !restored.tabs.is_empty()
                {
                    let mut active_id = None;
                    for (idx, saved) in restored.tabs.iter().enumerate() {
                        let is_active = idx == restored.active_index;
                        let id = state.open_tab(saved.url.clone(), is_active);
                        if let Some(tab) = state.tab_mut(id) {
                            if !saved.title.trim().is_empty() {
                                tab.title = saved.title.clone();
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
                let _ = &mut cache;
                (cache, None)
            } else {
                let cache = populate_initial_tabs_from_window(
                    &mut state,
                    &settings,
                    &config.session_path,
                    &config.initial_urls,
                    restored_window.as_ref(),
                );
                (cache, None)
            };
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
        let startup_load_queue = Rc::new(RefCell::new(StartupLoadQueue::new(startup_queued_ids)));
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
        let session_dirty_since = if !is_anonymous && initial_session != existing_disk_session {
            Some(Instant::now())
        } else {
            None
        };

        let initial_addr = state
            .active_tab()
            .map(address_bar_text_for_tab)
            .unwrap_or_default();
        let initial_focus_address_bar = state
            .active_tab()
            .is_some_and(|t| t.internal_page() == Some(InternalPage::NewTab));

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
        engine_rc.set_defer_background_tab_media(settings.defer_background_tab_media);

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
            if window.is_window_active() {
                if this.address.focused {
                    this.focus_handle.focus(window, cx);
                    let _ = this.engine.focus_host();
                }
                this.stage_unsaved_session_snapshot(Instant::now());
            } else {
                let mut changed = this.select_state.dismiss();
                if this.is_any_popup_menu_open(cx) {
                    this.dismiss_all_popup_menus(cx);
                    changed = true;
                }
                if changed {
                    cx.notify();
                }
            }
        })
        .detach();

        cx.observe_window_bounds(window, |this, window, cx| {
            this.window_scale_bits
                .store(window.scale_factor().to_bits(), Ordering::Relaxed);
            this.refresh_tracked_window_placement(window, cx);
            this.stage_unsaved_session_snapshot(Instant::now());
            let win_phys = window_physical_size(window);
            let hwnd_raw = this.window_hwnd.load(Ordering::Relaxed);
            let next_bounds_state = (win_phys, is_hwnd_minimized(hwnd_raw), window.is_maximized());
            if this.is_any_popup_menu_open(cx) {
                this.close_all_popup_menus(cx);
            }
            if this.is_permission_prompt_open(cx) {
                this.close_permission_prompt_popup(true, cx);
            }
            this.sync_js_dialog_for_active_tab(window, cx);
            if this.last_observed_bounds_state != next_bounds_state {
                this.last_observed_bounds_state = next_bounds_state;
                if !next_bounds_state.1 {
                    this.pending_paint_flush.store(true, Ordering::Release);
                }
                cx.notify();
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

        let initial_window_title = if is_anonymous {
            format_anonymous_window_title(settings.language)
        } else {
            format_window_title(state.active_tab().map(|t| t.title.as_str()))
        };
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
        let pending_paint_flush = Arc::new(AtomicBool::new(true));
        let initial_bounds_state = (
            window_physical_size(window),
            is_hwnd_minimized(window_hwnd.load(Ordering::Relaxed)),
            window.is_maximized(),
        );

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
            address: TextInputController::new(initial_addr, initial_now)
                .with_paste_sanitizer(vetra_core::sanitize_address_bar_paste),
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
            tab_strip_bar_bounds: Rc::new(Cell::new(None)),
            tab_strip_viewport_bounds: Rc::new(RefCell::new(None)),
            tab_drag: None,
            tab_drag_generation: 0,
            detached_tab_drag: None,
            detached_tab_drag_generation: 0,
            tab_slide_offsets: HashMap::new(),
            tab_strip_extra_width: ToolbarSlideOffset::default(),
            tab_slide_last_step: None,
            tab_fade_ghosts: Vec::new(),
            tab_item_fade_in: HashMap::new(),
            opening_tabs: HashMap::new(),
            closing_tabs: Vec::new(),
            reload_spin_nonce: 0,
            reload_btn_was_stop: Cell::new(false),
            reload_btn_swap_nonce: Cell::new(0),
            reload_last_anim: Cell::new(ReloadIconAnim::None),
            window_hwnd,
            window_scale_bits,
            pending_paint_flush,
            last_observed_bounds_state: initial_bounds_state,
            settings,
            settings_tabs: HashMap::new(),
            history_search: TextInputController::new("", initial_now),
            history_scroll: ScrollHandle::new(),
            history_smooth_scroll: new_smooth_scroll_handle(),
            history_clear_range: HistoryClearRange::default(),
            history_selected_ids: HashSet::new(),
            history_selection_anchor: None,
            downloads_search: TextInputController::new("", initial_now),
            downloads_scroll: ScrollHandle::new(),
            downloads_smooth_scroll: new_smooth_scroll_handle(),
            downloads_filter: vetra_core::DownloadFilter::All,
            history_visible_limit: HISTORY_PAGE_INITIAL_LIMIT,
            shared_history,
            history_path,
            observed_history_revision,
            tab_active_visit: HashMap::new(),
            prefers_overlay_scrollbars: system_prefers_overlay_scrollbars(),
            select_state: SelectState::new(),
            pending_focus_address_bar: initial_focus_address_bar,
            pending_close_window: false,
            about_scroll: ScrollHandle::new(),
            about_smooth_scroll: new_smooth_scroll_handle(),
            credits_scroll: ScrollHandle::new(),
            credits_smooth_scroll: new_smooth_scroll_handle(),
            credits_expanded: HashSet::new(),
            menu_btn_bounds: Rc::new(RefCell::new(None)),
            menu_popup_opening: false,
            menu_popup_open_gen: 0,
            menu_window: None,
            closing_menu_window: None,
            menu_popup_hwnd: 0,
            closing_menu_hwnd: 0,
            menu_popup_closed_at: None,
            downloads_popup_opening: false,
            downloads_popup_open_gen: 0,
            downloads_window: None,
            closing_downloads_window: None,
            downloads_popup_hwnd: 0,
            closing_downloads_hwnd: 0,
            downloads_popup_closed_at: None,
            close_confirm_opening: false,
            close_confirm_window: None,
            close_confirm_hwnd: 0,
            close_confirm_scrim_hwnd: 0,
            closing_confirm_window: None,
            closing_confirm_hwnd: 0,
            closing_confirm_scrim_cell: None,
            active_before_unload_tab: None,
            active_close_batch: None,
            exit_approved_tabs: Vec::new(),
            confirmed_single_window_close: false,
            popup_dismiss_watcher_gen: 0,
            active_popup_hwnds: Vec::new(),
            right_pressed_tab: None,
            middle_pressed_tab: None,
            tab_context_menu_opening: false,
            tab_context_menu_open_gen: 0,
            tab_context_menu_window: None,
            closing_tab_context_menu_window: None,
            tab_context_menu_hwnd: 0,
            closing_tab_context_menu_hwnd: 0,
            tab_context_menu_rect_px: None,
            tab_context_menu_area_px: None,
            tab_context_menu_target: None,
            tab_submenu_opening: false,
            tab_submenu_window: None,
            closing_tab_submenu_window: None,
            tab_submenu_hwnd: 0,
            tab_submenu_timer_gen: 0,
            page_context_menu: PageContextMenuState::default(),
            address_suggestions: AddressSuggestionsState::default(),
            permission_prompt: PermissionPromptUiState::default(),
            js_dialogs: JsDialogUiState::default(),
            blocked_popups: BlockedPopupsUiState::default(),
            page_zoom: PageZoomPopupUiState::default(),
            chrome_tooltip: ChromeTooltipState::default(),
            pending_adopt_transfer_tab: Rc::new(Cell::new(pending_adopt_transfer_tab_id)),
            startup_load_queue,
            is_popup_window,
            nav_back_btn_bounds: Rc::new(RefCell::new(None)),
            nav_fwd_btn_bounds: Rc::new(RefCell::new(None)),
            right_pressed_nav: None,
            nav_press_state: None,
            nav_press_generation: 0,
            nav_hold_task: Rc::new(RefCell::new(None)),
            nav_history_menu_opening: false,
            nav_history_menu_open_gen: 0,
            nav_history_menu_window: None,
            closing_nav_history_menu_window: None,
            nav_history_menu_hwnd: 0,
            closing_nav_history_menu_hwnd: 0,
            nav_history_menu_context: None,
            nav_history_menu_closed_at: None,
            nav_history_cache: HashMap::new(),
            customize_toolbar_active: false,
            customize_toolbar_started_at: None,
            customize_toolbar_snapshot: None,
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
            toolbar_context_menu_open_gen: 0,
            toolbar_context_menu_window: None,
            closing_toolbar_context_menu_window: None,
            toolbar_context_menu_hwnd: 0,
            closing_toolbar_context_menu_hwnd: 0,
            widget_popover: WidgetPopoverState::default(),
            customize_toolbar_bar_opening: false,
            customize_toolbar_bar_window: None,
            customize_toolbar_bar_hwnd: 0,
            customize_toolbar_bar_last_anchor: None,
            customize_toolbar_last_parent_geom: None,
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
            site_favicons: HashMap::new(),
            site_favicon_fade_in: HashMap::new(),
            in_flight_standalone_favicons: HashSet::new(),
            failed_standalone_favicons: HashMap::new(),
            tab_audio_reveal: RefCell::new(HashMap::new()),
            favicon_cache,
            decoded_favicon_cache: RefCell::new(DecodedFaviconCache::default()),
            history_query_cache: None,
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
            last_periodic_session_stage_at: Some(initial_now),
            window_hub,
            host_id,
            is_anonymous,
            awake_clock: AwakeClock::new(initial_now),
            last_sweep_awake: Duration::ZERO,
            last_window_title: initial_window_title,
        }
    }
}

impl Drop for VetraWindow {
    fn drop(&mut self) {
        if self.settings_slider_dragging {
            self.settings_slider_dragging = false;
            let persistence = self.window_hub.borrow().settings_persistence.clone();
            persistence.flush_now(Some(self.settings.clone()));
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
        .when(dashed, |el| el.border_dashed())
        .border_color(border_color)
        .when_some(fill, |el, bg| el.bg(bg))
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
