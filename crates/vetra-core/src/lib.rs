pub mod bookmarks;
pub mod downloads;
pub mod extensions;
pub mod favicons;
pub mod history;
pub mod i18n;
pub mod js_dialog;
pub mod link_clicks;
pub mod logging;
pub mod num;
pub mod page_menu;
pub mod paths;
pub mod permissions;
pub mod script;
pub mod search_engines;
pub mod search_suggestions;
pub mod session;
pub mod settings;
pub mod shortcuts;
pub mod site_info;
mod storage;
pub mod style;
pub mod tabs;
pub mod text_input;
pub mod url;
pub mod zoom;

pub use bookmarks::{
    BookmarkError, BookmarkFolderOption, BookmarkId, BookmarkKind, BookmarkNode, BookmarkSearchHit,
    BookmarkStore, BookmarkSuggestion, is_bookmarkable_url, normalize_bookmark_url_input,
    normalize_bookmark_url_key,
};
pub use downloads::{
    DownloadFilter, DownloadHistory, DownloadId, DownloadRecord, DownloadState,
    MAX_DOWNLOAD_HISTORY_ENTRIES, default_downloads_dir, format_byte_size, format_download_eta,
    format_download_speed, unique_download_path,
};
pub use extensions::{
    ExtensionActionClickResult, ExtensionActionState, ExtensionInfo, parse_argb_hex,
    parse_pinned_extensions_csv, serialize_pinned_extensions_csv,
};
pub use favicons::{FaviconCache, standalone_favicon_candidate_urls};
pub use history::{
    BrowsingHistory, CivilDate, CivilDateTime, DAY_MS, DEFAULT_ADDRESS_BAR_SUGGESTION_LIMIT,
    HOUR_MS, HistoryClearRange, HistoryDayGroup, HistoryEntry, HistoryEntryId, HistoryRetention,
    HistorySuggestion, InlineAutocomplete, civil_datetime_from_unix_ms, civil_from_days,
    compute_inline_autocomplete, days_from_civil, format_history_day_heading,
    format_suggestion_display_url, format_wall_time, is_recordable_history_url,
    local_day_start_unix_ms,
};
pub use i18n::{Language, UiStrings};
pub use js_dialog::{
    JS_DIALOG_FULLSCREEN_TOP_MARGIN_PX, JS_DIALOG_MAX_MESSAGE_VIEWPORT_HEIGHT_PX,
    JS_DIALOG_MAX_WIDTH_PX, JS_DIALOG_MIN_WIDTH_PX, JS_DIALOG_TOP_MARGIN_PX, JsDialogFocusTarget,
    JsDialogKeyModifiers, JsDialogKeyOutcome, JsDialogKind, JsDialogLayoutMetrics, JsDialogRequest,
    JsDialogResponse, compute_js_dialog_layout, compute_js_dialog_local_y, format_js_dialog_title,
    initial_js_dialog_focus, is_system_close_window_shortcut, js_dialog_focus_order,
    resolve_js_dialog_fallback_shortcut, resolve_js_dialog_key,
};
pub use link_clicks::{LinkClickBindings, LinkClickGesture, LinkOpenAction};
/// Checks whether a boolean environment variable is enabled (`1`, `true`, `TRUE`, `yes`).
#[must_use]
pub fn is_env_flag_enabled(name: &str) -> bool {
    matches!(
        std::env::var(name).as_deref(),
        Ok("1" | "true" | "TRUE" | "yes")
    )
}

pub use logging::{DEFAULT_LOG_FILTER, ResolvedLogFilter, resolve_log_filter};
pub use page_menu::{
    PageContextEditFlags, PageContextMediaFlags, PageContextMediaKind, PageContextMenuRequest,
    PageContextTabSnapshot, PageMenuAction, PageMenuEntrySpec, PageMenuRowKind, PageMenuRowSpec,
    PageMenuShortcutHints, PageMenuSubmenuKind, PageSaveFormat, build_page_context_menu,
    extract_cdp_snapshot_data, extract_plain_text_url, is_safe_openable_link_url,
    is_safe_openable_media_url, resolve_effective_page_url, sanitize_download_filename,
    suggest_page_save_filename, truncate_menu_quote,
};
pub use paths::{ProfileHostOs, default_profile_dir, resolve_profile_dir_from_env};
pub use permissions::{
    DefaultPermissionPolicy, PermissionDecision, SitePermission, SitePermissionGroup,
    SitePermissions, format_permission_list, format_permission_origin_for_display,
    normalize_permission_origin, parse_user_site_origin,
};
pub use script::{
    BrowserCommand, BrowserEvent, DEFAULT_INIT_JS, ScriptEngine, ScriptError, ScriptLogLevel,
    ensure_user_script_file, migrate_or_seed_user_script_js,
};
pub use search_engines::{
    SearchEngineCatalog, SearchEngineDraft, SearchEngineEntry, SearchEngineValidationError,
    normalize_url_with_search_engines,
};
pub use search_suggestions::{
    AddressBarSuggestion, MAX_SEARCH_SUGGESTION_QUERY_CHARS, SearchSuggestionItem,
    SearchSuggestionRequest, build_search_suggestion_items,
    compute_inline_autocomplete_for_suggestions, merge_address_bar_suggestions,
    parse_search_suggestions_response, resolve_search_suggestion_request,
};
pub use session::{SavedSession, SavedTab, SavedWindowPlacement, SavedWindowSession};
pub use settings::{
    AppSettings, BookmarksBarDisplayMode, ChromePanelConfig, CloseTabActivation,
    DEFAULT_TAB_MAX_WIDTH_PX, DEFAULT_TAB_MIN_WIDTH_PX, FindBarPosition, MAX_PANELS_PER_EDGE,
    MenuButtonIcon, PanelEdge, SIDE_PANEL_DEFAULT_WIDTH_PX, SIDE_PANEL_MAX_WIDTH_PX,
    SIDE_PANEL_MIN_WIDTH_PX, TAB_MAX_WIDTH_LOWER_PX, TAB_MAX_WIDTH_UPPER_PX,
    TAB_MIN_WIDTH_LOWER_PX, TAB_MIN_WIDTH_UPPER_PX, TabAudioIconPosition, TabMinWidth, ToolbarItem,
    WindowControlsSide,
};
pub use shortcuts::{
    ShortcutAction, ShortcutBindings, ShortcutGroup, format_shortcut, format_shortcut_display,
    map_key_to_us_qwerty, normalize_shortcut, parse_browser_shortcut,
};
pub use site_info::{
    CertErrorKind, CertificateInfo, SiteSecurityState, TabSecurityInfo, TlsVersion,
    cef_basetime_us_to_unix_secs, classify_url_security_fallback, format_cert_date,
    format_cookie_count, format_hex_colon, sha256_digest,
};
pub use storage::{
    ProfileShutdownGuard, ensure_private_dir, restrict_file_permissions, wait_for_profile_shutdown,
};
pub use style::{
    Color, ColorStop, DEFAULT_THEME_CSS, DisplayMode, Edges, FlexDirection, Length, LinearGradient,
    Selector, StyleDeclaration, StyleError, StyleSheet, TransitionSpec,
    default_user_theme_template, ensure_user_theme_file, migrate_or_seed_user_theme_css,
    parse_stylesheet, parse_theme_with_defaults,
};
pub use tabs::{
    AwakeClock, BrowserState, CloseTabPolicy, ClosedTab, IdleUnloadTimeout, MAX_CLOSED_TABS,
    MAX_TAB_HISTORY_ENTRIES, SLEEP_GAP_THRESHOLD, Tab, TabEngineNavBridge, TabHistoryDeltaPlan,
    TabHistoryItem, TabId, TabLifecycle, TabUrlNavPlan, UnloadPolicy,
};
pub use text_input::TextInputState;
pub use url::{
    InternalPage, SearchEngine, SettingsSection, UrlDisplaySegment, UrlDisplaySettings,
    UrlDisplayTone, UrlPart, UrlPartDisplayMode, encode_search_query, file_path_to_url,
    format_url_for_display, normalize_favicon_url_key, normalize_url,
    normalize_url_with_search_engine, sanitize_address_bar_paste, split_url_for_display_highlight,
    strip_view_source_prefix, url_origin_key,
};
pub use zoom::{
    DEFAULT_PAGE_ZOOM_PERCENT, MAX_PAGE_ZOOM_PERCENT, MIN_PAGE_ZOOM_PERCENT, PAGE_ZOOM_PRESETS,
    can_step_page_zoom_in, can_step_page_zoom_out, cef_level_to_zoom_percent,
    clamp_page_zoom_percent, format_zoom_percent, resolve_zoom_origin, step_page_zoom_in,
    step_page_zoom_out, zoom_percent_to_cef_level,
};
