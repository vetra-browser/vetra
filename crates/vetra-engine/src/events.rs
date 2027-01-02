use std::path::PathBuf;
use thiserror::Error;
use vetra_core::{
    DownloadState, ExtensionActionState, ExtensionInfo, JsDialogRequest, LinkClickGesture,
    LinkOpenAction, PageContextMenuRequest, SitePermission, TabId, TabSecurityInfo,
};

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("Web engine initialization failed: {0}")]
    Init(String),
    #[error("Another Vetra instance is already using this profile")]
    AlreadyRunning,
    #[error("Web view operation failed: {0}")]
    Operation(String),
    #[error("Unsupported platform handle")]
    UnsupportedHandle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct EngineHostId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ViewportRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavigationHistoryEntry {
    /// Relative offset from the active entry (`-1` = previous page, `-2` = two back,
    /// `+1` = next page, `+2` = two forward).
    pub delta: isize,
    pub url: String,
    pub title: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PopupWindowSpec {
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenTabDisposition {
    BackgroundTab,
    ForegroundTab,
    NewWindow,
}

impl OpenTabDisposition {
    #[must_use]
    pub const fn from_link_open_action(action: LinkOpenAction) -> Self {
        match action {
            LinkOpenAction::BackgroundTab => Self::BackgroundTab,
            LinkOpenAction::ForegroundTab => Self::ForegroundTab,
            LinkOpenAction::NewWindow => Self::NewWindow,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionPromptRequest {
    pub request_id: u64,
    pub origin: String,
    pub permissions: Vec<SitePermission>,
    pub is_media_access: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionPromptResponse {
    Allow,
    Deny,
    Dismiss,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadUpdateEvent {
    pub tab_id: TabId,
    pub is_anonymous: bool,
    pub engine_download_id: u32,
    pub url: String,
    pub original_url: String,
    pub suggested_name: String,
    pub full_path: PathBuf,
    pub mime_type: String,
    pub total_bytes: i64,
    pub received_bytes: i64,
    pub current_speed_bps: i64,
    pub state: DownloadState,
    pub is_new: bool,
    pub can_resume: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineEvent {
    UrlChanged {
        tab_id: TabId,
        url: String,
    },
    TitleChanged {
        tab_id: TabId,
        title: String,
    },
    LoadingStateChanged {
        tab_id: TabId,
        is_loading: bool,
        can_go_back: bool,
        can_go_forward: bool,
    },
    HistoryEntriesReceived {
        tab_id: TabId,
        /// Entries behind the active page, ordered nearest-first (`delta = -1, -2, ...`).
        back: Vec<NavigationHistoryEntry>,
        /// Active navigation entry (`delta = 0`) if present.
        current: Option<NavigationHistoryEntry>,
        /// Entries ahead of the active page, ordered nearest-first (`delta = +1, +2, ...`).
        forward: Vec<NavigationHistoryEntry>,
    },
    FaviconChanged {
        tab_id: TabId,
        png_bytes: Option<Vec<u8>>,
    },
    StandaloneFaviconFetched {
        cache_url: String,
        image_bytes: Option<Vec<u8>>,
    },
    SearchSuggestionsFetched {
        request_id: u64,
        body: Option<Vec<u8>>,
    },
    FullscreenChanged {
        tab_id: TabId,
        fullscreen: bool,
    },
    FullscreenExitRequested {
        tab_id: TabId,
    },
    MediaPlaybackChanged {
        tab_id: TabId,
        is_playing: bool,
        is_audible: bool,
    },
    BeforeUnloadRequested {
        tab_id: TabId,
        is_reload: bool,
    },
    BeforeUnloadDismissed {
        tab_id: TabId,
    },
    TabCloseApproved {
        tab_id: TabId,
    },
    PopupCreated {
        source_tab_id: TabId,
        tab_id: TabId,
        url: String,
        activate: bool,
        gesture: Option<LinkClickGesture>,
        popup_window: Option<PopupWindowSpec>,
    },
    PopupBlocked {
        tab_id: TabId,
        source_origin: String,
        target_url: String,
        popup_window: Option<PopupWindowSpec>,
    },
    OpenUrlFromTab {
        source_tab_id: TabId,
        url: String,
        disposition: OpenTabDisposition,
        gesture: Option<LinkClickGesture>,
    },
    HotkeyIntercepted {
        shortcut: String,
    },
    WebViewFocused {
        tab_id: TabId,
    },
    ExternalFileDragEntered {
        tab_id: TabId,
    },
    ExternalFileDropped {
        source_tab_id: TabId,
        url: String,
    },
    ContextMenuRequested {
        tab_id: TabId,
        request: PageContextMenuRequest,
    },
    ClipboardImageReady {
        tab_id: TabId,
        png_bytes: Vec<u8>,
        width: u32,
        height: u32,
        bgra_bytes: Vec<u8>,
    },
    PermissionPromptRequested {
        tab_id: TabId,
        request: PermissionPromptRequest,
    },
    PermissionPromptDismissed {
        tab_id: TabId,
        request_id: u64,
    },
    JsDialogRequested {
        tab_id: TabId,
        request: JsDialogRequest,
    },
    JsDialogDismissed {
        tab_id: TabId,
        request_id: u64,
    },
    ZoomChanged {
        tab_id: TabId,
        zoom_percent: u16,
    },
    FindResult {
        tab_id: TabId,
        count: usize,
        active_match_ordinal: usize,
        selection_rect: Option<(i32, i32, i32, i32)>,
        final_update: bool,
    },
    SecurityInfoChanged {
        tab_id: TabId,
        security: TabSecurityInfo,
    },
    SiteCookiesCountReceived {
        tab_id: TabId,
        origin: String,
        count: usize,
    },
    SiteDataCleared {
        tab_id: TabId,
        origin: String,
        deleted_cookies: usize,
    },
    DownloadUpdated(DownloadUpdateEvent),
    ExtensionsListUpdated {
        extensions: Vec<ExtensionInfo>,
        bridge_available: bool,
    },
    ExtensionActionsUpdated {
        tab_id: Option<TabId>,
        actions: Vec<ExtensionActionState>,
    },
    ExtensionIconUpdated {
        extension_id: String,
        tab_id: Option<TabId>,
        png_bytes: Vec<u8>,
    },
    ExtensionActionPopupRequested {
        extension_id: String,
        tab_id: Option<TabId>,
        popup_url: String,
    },
    ExtensionInstallCompleted {
        ok: bool,
        extension_id: Option<String>,
        error: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineContextCommand {
    Print,
    InspectElement { x_dip: i32, y_dip: i32 },
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    PastePlain,
    Delete,
    SelectAll,
    ReplaceMisspelling { word: String },
    AddToDictionary { word: String },
    CopyLinkToText,
    SaveLinkAs { url: String },
    SaveImageAs { url: String },
    CopyImage { url: String },
    MediaTogglePlay,
    MediaToggleMute,
    MediaToggleLoop,
    MediaToggleControls,
    MediaTogglePictureInPicture,
    CopyVideoFrame,
    SaveVideoFrameAs,
    SaveMediaAs { url: String },
    ReloadFrame,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineBuildInfo {
    pub display_name: String,
    pub source_label: Option<String>,
    pub source_url: Option<String>,
}
