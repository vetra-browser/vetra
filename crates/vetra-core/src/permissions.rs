use crate::i18n::Language;
use crate::storage::{escape_field, unescape_field, write_atomic};
use crate::url::format_url_for_display;
use crate::zoom::{DEFAULT_PAGE_ZOOM_PERCENT, clamp_page_zoom_percent};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Logical UI groups for organizing site permissions in `vetra://settings`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SitePermissionGroup {
    DevicesAndPrivacy,
    MediaAndWindows,
    NetworkAndData,
    ContentAndAdvanced,
}

impl SitePermissionGroup {
    pub const ALL: &'static [Self] = &[
        Self::DevicesAndPrivacy,
        Self::MediaAndWindows,
        Self::NetworkAndData,
        Self::ContentAndAdvanced,
    ];

    #[must_use]
    pub const fn id_suffix(self) -> &'static str {
        match self {
            Self::DevicesAndPrivacy => "devices",
            Self::MediaAndWindows => "media",
            Self::NetworkAndData => "network",
            Self::ContentAndAdvanced => "content",
        }
    }

    #[must_use]
    pub const fn title(self, language: Language) -> &'static str {
        let s = language.strings();
        match self {
            Self::DevicesAndPrivacy => s.sites_group_devices,
            Self::MediaAndWindows => s.sites_group_media,
            Self::NetworkAndData => s.sites_group_network,
            Self::ContentAndAdvanced => s.sites_group_content,
        }
    }
}

/// Browser site permission & content-setting categories mapped from CEF
/// `PermissionRequestTypes`, `MediaAccessPermissionTypes`, and `ContentSettingTypes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SitePermission {
    // Core & devices
    Geolocation,
    Camera,
    Microphone,
    Notifications,
    Clipboard,
    ScreenCapture,
    Bluetooth,
    Usb,
    Serial,
    Hid,
    Midi,
    FileSystemAccess,
    // Media & windows
    Sound,
    Autoplay,
    Popups,
    AutomaticDownloads,
    AutoPictureInPicture,
    AutomaticFullscreen,
    WindowManagement,
    ProtectedMedia,
    // Network, data & security
    Cookies,
    StorageAccess,
    InsecureContent,
    LocalNetwork,
    LoopbackNetwork,
    BackgroundSync,
    PaymentHandler,
    ThirdPartySignIn,
    AutoVerify,
    // Content & advanced
    Images,
    JavaScript,
    JavaScriptOptimizer,
    LocalFonts,
    Sensors,
    IdleDetection,
    PointerLock,
    KeyboardLock,
    CapturedSurfaceControl,
    VrSession,
    ArSession,
}

impl SitePermission {
    pub const ALL: &'static [Self] = &[
        // Core & devices
        Self::Geolocation,
        Self::Camera,
        Self::Microphone,
        Self::Notifications,
        Self::Clipboard,
        Self::ScreenCapture,
        Self::Bluetooth,
        Self::Usb,
        Self::Serial,
        Self::Hid,
        Self::Midi,
        Self::FileSystemAccess,
        // Media & windows
        Self::Sound,
        Self::Autoplay,
        Self::Popups,
        Self::AutomaticDownloads,
        Self::AutoPictureInPicture,
        Self::AutomaticFullscreen,
        Self::WindowManagement,
        Self::ProtectedMedia,
        // Network, data & security
        Self::Cookies,
        Self::StorageAccess,
        Self::InsecureContent,
        Self::LocalNetwork,
        Self::LoopbackNetwork,
        Self::BackgroundSync,
        Self::PaymentHandler,
        Self::ThirdPartySignIn,
        Self::AutoVerify,
        // Content & advanced
        Self::Images,
        Self::JavaScript,
        Self::JavaScriptOptimizer,
        Self::LocalFonts,
        Self::Sensors,
        Self::IdleDetection,
        Self::PointerLock,
        Self::KeyboardLock,
        Self::CapturedSurfaceControl,
        Self::VrSession,
        Self::ArSession,
    ];

    #[must_use]
    pub const fn group(self) -> SitePermissionGroup {
        match self {
            Self::Geolocation
            | Self::Camera
            | Self::Microphone
            | Self::Notifications
            | Self::Clipboard
            | Self::ScreenCapture
            | Self::Bluetooth
            | Self::Usb
            | Self::Serial
            | Self::Hid
            | Self::Midi
            | Self::FileSystemAccess => SitePermissionGroup::DevicesAndPrivacy,

            Self::Sound
            | Self::Autoplay
            | Self::Popups
            | Self::AutomaticDownloads
            | Self::AutoPictureInPicture
            | Self::AutomaticFullscreen
            | Self::WindowManagement
            | Self::ProtectedMedia => SitePermissionGroup::MediaAndWindows,

            Self::Cookies
            | Self::StorageAccess
            | Self::InsecureContent
            | Self::LocalNetwork
            | Self::LoopbackNetwork
            | Self::BackgroundSync
            | Self::PaymentHandler
            | Self::ThirdPartySignIn
            | Self::AutoVerify => SitePermissionGroup::NetworkAndData,

            Self::Images
            | Self::JavaScript
            | Self::JavaScriptOptimizer
            | Self::LocalFonts
            | Self::Sensors
            | Self::IdleDetection
            | Self::PointerLock
            | Self::KeyboardLock
            | Self::CapturedSurfaceControl
            | Self::VrSession
            | Self::ArSession => SitePermissionGroup::ContentAndAdvanced,
        }
    }

    /// Chromium / Vetra factory default when the user has not customized this category.
    #[must_use]
    pub const fn factory_default(self) -> PermissionDecision {
        match self {
            Self::Sound
            | Self::Autoplay
            | Self::Cookies
            | Self::BackgroundSync
            | Self::PaymentHandler
            | Self::ThirdPartySignIn
            | Self::AutoVerify
            | Self::Images
            | Self::JavaScript
            | Self::JavaScriptOptimizer
            | Self::Sensors => PermissionDecision::Allow,

            Self::Popups | Self::InsecureContent | Self::AutomaticFullscreen => {
                PermissionDecision::Block
            }

            Self::Geolocation
            | Self::Camera
            | Self::Microphone
            | Self::Notifications
            | Self::Clipboard
            | Self::ScreenCapture
            | Self::Bluetooth
            | Self::Usb
            | Self::Serial
            | Self::Hid
            | Self::Midi
            | Self::FileSystemAccess
            | Self::AutomaticDownloads
            | Self::AutoPictureInPicture
            | Self::WindowManagement
            | Self::ProtectedMedia
            | Self::StorageAccess
            | Self::LocalNetwork
            | Self::LoopbackNetwork
            | Self::LocalFonts
            | Self::IdleDetection
            | Self::PointerLock
            | Self::KeyboardLock
            | Self::CapturedSurfaceControl
            | Self::VrSession
            | Self::ArSession => PermissionDecision::Ask,
        }
    }

    /// Valid choices for the global default policy of this category.
    #[must_use]
    pub const fn default_choices(self) -> &'static [PermissionDecision] {
        match self.factory_default() {
            PermissionDecision::Ask => &[PermissionDecision::Ask, PermissionDecision::Block],
            PermissionDecision::Allow => &[PermissionDecision::Allow, PermissionDecision::Block],
            PermissionDecision::Block => &[PermissionDecision::Block, PermissionDecision::Allow],
        }
    }

    /// Valid explicit per-site override choices (in addition to inheriting the global default).
    #[must_use]
    pub const fn site_override_choices(self) -> &'static [PermissionDecision] {
        if matches!(self, Self::ScreenCapture) {
            return &[PermissionDecision::Ask, PermissionDecision::Block];
        }
        if matches!(
            self,
            Self::Bluetooth | Self::Usb | Self::Serial | Self::Hid | Self::FileSystemAccess
        ) {
            return &[PermissionDecision::Ask, PermissionDecision::Block];
        }
        match self.factory_default() {
            PermissionDecision::Ask => &[
                PermissionDecision::Allow,
                PermissionDecision::Ask,
                PermissionDecision::Block,
            ],
            PermissionDecision::Allow | PermissionDecision::Block => {
                &[PermissionDecision::Allow, PermissionDecision::Block]
            }
        }
    }

    /// Whether a permanent per-site "Allow" rule is allowed to be persisted.
    /// Screen capture and device-chooser guards never persist blanket Allow.
    #[must_use]
    pub const fn is_persistable_allow(self) -> bool {
        !matches!(
            self,
            Self::ScreenCapture
                | Self::Bluetooth
                | Self::Usb
                | Self::Serial
                | Self::Hid
                | Self::FileSystemAccess
        )
    }

    #[must_use]
    pub const fn config_key(self) -> &'static str {
        match self {
            Self::Geolocation => "geolocation",
            Self::Camera => "camera",
            Self::Microphone => "microphone",
            Self::Notifications => "notifications",
            Self::Clipboard => "clipboard",
            Self::ScreenCapture => "screen_capture",
            Self::Bluetooth => "bluetooth",
            Self::Usb => "usb",
            Self::Serial => "serial",
            Self::Hid => "hid",
            Self::Midi => "midi",
            Self::FileSystemAccess => "file_system_access",
            Self::Sound => "sound",
            Self::Autoplay => "autoplay",
            Self::Popups => "popups",
            Self::AutomaticDownloads => "automatic_downloads",
            Self::AutoPictureInPicture => "auto_picture_in_picture",
            Self::AutomaticFullscreen => "automatic_fullscreen",
            Self::WindowManagement => "window_management",
            Self::ProtectedMedia => "protected_media",
            Self::Cookies => "cookies",
            Self::StorageAccess => "storage_access",
            Self::InsecureContent => "insecure_content",
            Self::LocalNetwork => "local_network",
            Self::LoopbackNetwork => "loopback_network",
            Self::BackgroundSync => "background_sync",
            Self::PaymentHandler => "payment_handler",
            Self::ThirdPartySignIn => "third_party_sign_in",
            Self::AutoVerify => "auto_verify",
            Self::Images => "images",
            Self::JavaScript => "javascript",
            Self::JavaScriptOptimizer => "javascript_optimizer",
            Self::LocalFonts => "local_fonts",
            Self::Sensors => "sensors",
            Self::IdleDetection => "idle_detection",
            Self::PointerLock => "pointer_lock",
            Self::KeyboardLock => "keyboard_lock",
            Self::CapturedSurfaceControl => "captured_surface_control",
            Self::VrSession => "vr_session",
            Self::ArSession => "ar_session",
        }
    }

    #[must_use]
    pub fn from_config_key(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "geolocation" | "location" => Some(Self::Geolocation),
            "camera" => Some(Self::Camera),
            "microphone" | "mic" => Some(Self::Microphone),
            "notifications" => Some(Self::Notifications),
            "clipboard" => Some(Self::Clipboard),
            "screen_capture" | "screen-capture" => Some(Self::ScreenCapture),
            "bluetooth" => Some(Self::Bluetooth),
            "usb" => Some(Self::Usb),
            "serial" => Some(Self::Serial),
            "hid" => Some(Self::Hid),
            "midi" => Some(Self::Midi),
            "file_system_access" | "file-system-access" => Some(Self::FileSystemAccess),
            "sound" => Some(Self::Sound),
            "autoplay" => Some(Self::Autoplay),
            "popups" => Some(Self::Popups),
            "automatic_downloads" | "automatic-downloads" => Some(Self::AutomaticDownloads),
            "auto_picture_in_picture" | "auto-picture-in-picture" => {
                Some(Self::AutoPictureInPicture)
            }
            "automatic_fullscreen" | "automatic-fullscreen" => Some(Self::AutomaticFullscreen),
            "window_management" | "window-management" => Some(Self::WindowManagement),
            "protected_media" | "protected-media" => Some(Self::ProtectedMedia),
            "cookies" => Some(Self::Cookies),
            "storage_access" | "storage-access" => Some(Self::StorageAccess),
            "insecure_content" | "insecure-content" => Some(Self::InsecureContent),
            "local_network" | "local-network" => Some(Self::LocalNetwork),
            "loopback_network" | "loopback-network" => Some(Self::LoopbackNetwork),
            "background_sync" | "background-sync" => Some(Self::BackgroundSync),
            "payment_handler" | "payment-handler" => Some(Self::PaymentHandler),
            "third_party_sign_in" | "third-party-sign-in" => Some(Self::ThirdPartySignIn),
            "auto_verify" | "auto-verify" => Some(Self::AutoVerify),
            "images" => Some(Self::Images),
            "javascript" | "js" => Some(Self::JavaScript),
            "javascript_optimizer" | "javascript-optimizer" => Some(Self::JavaScriptOptimizer),
            "local_fonts" | "local-fonts" => Some(Self::LocalFonts),
            "sensors" => Some(Self::Sensors),
            "idle_detection" | "idle-detection" => Some(Self::IdleDetection),
            "pointer_lock" | "pointer-lock" => Some(Self::PointerLock),
            "keyboard_lock" | "keyboard-lock" => Some(Self::KeyboardLock),
            "captured_surface_control" | "captured-surface-control" => {
                Some(Self::CapturedSurfaceControl)
            }
            "vr_session" | "vr-session" => Some(Self::VrSession),
            "ar_session" | "ar-session" => Some(Self::ArSession),
            _ => None,
        }
    }

    #[must_use]
    pub const fn label(self, language: Language) -> &'static str {
        let s = language.strings();
        match self {
            Self::Geolocation => s.permission_geolocation,
            Self::Camera => s.permission_camera,
            Self::Microphone => s.permission_microphone,
            Self::Notifications => s.permission_notifications,
            Self::Clipboard => s.permission_clipboard,
            Self::ScreenCapture => s.permission_screen_capture,
            Self::Bluetooth => s.permission_bluetooth,
            Self::Usb => s.permission_usb,
            Self::Serial => s.permission_serial,
            Self::Hid => s.permission_hid,
            Self::Midi => s.permission_midi,
            Self::FileSystemAccess => s.permission_file_system_access,
            Self::Sound => s.permission_sound,
            Self::Autoplay => s.permission_autoplay,
            Self::Popups => s.permission_popups,
            Self::AutomaticDownloads => s.permission_automatic_downloads,
            Self::AutoPictureInPicture => s.permission_auto_picture_in_picture,
            Self::AutomaticFullscreen => s.permission_automatic_fullscreen,
            Self::WindowManagement => s.permission_window_management,
            Self::ProtectedMedia => s.permission_protected_media,
            Self::Cookies => s.permission_cookies,
            Self::StorageAccess => s.permission_storage_access,
            Self::InsecureContent => s.permission_insecure_content,
            Self::LocalNetwork => s.permission_local_network,
            Self::LoopbackNetwork => s.permission_loopback_network,
            Self::BackgroundSync => s.permission_background_sync,
            Self::PaymentHandler => s.permission_payment_handler,
            Self::ThirdPartySignIn => s.permission_third_party_sign_in,
            Self::AutoVerify => s.permission_auto_verify,
            Self::Images => s.permission_images,
            Self::JavaScript => s.permission_javascript,
            Self::JavaScriptOptimizer => s.permission_javascript_optimizer,
            Self::LocalFonts => s.permission_local_fonts,
            Self::Sensors => s.permission_sensors,
            Self::IdleDetection => s.permission_idle_detection,
            Self::PointerLock => s.permission_pointer_lock,
            Self::KeyboardLock => s.permission_keyboard_lock,
            Self::CapturedSurfaceControl => s.permission_captured_surface_control,
            Self::VrSession => s.permission_vr_session,
            Self::ArSession => s.permission_ar_session,
        }
    }
}

/// Stored or effective decision for a single permission on a site.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PermissionDecision {
    #[default]
    Ask,
    Allow,
    Block,
}

impl PermissionDecision {
    #[must_use]
    pub const fn config_key(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Allow => "allow",
            Self::Block => "block",
        }
    }

    #[must_use]
    pub fn from_config_key(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "ask" | "default" => Some(Self::Ask),
            "allow" | "grant" => Some(Self::Allow),
            "block" | "deny" => Some(Self::Block),
            _ => None,
        }
    }

    #[must_use]
    pub const fn label(self, language: Language) -> &'static str {
        let s = language.strings();
        match self {
            Self::Ask => s.permission_decision_ask,
            Self::Allow => s.permission_decision_allow,
            Self::Block => s.permission_decision_block,
        }
    }
}

/// Default policy applied to all sites that do not have an explicit per-site rule.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DefaultPermissionPolicy {
    #[default]
    Ask,
    Allow,
    Block,
}

impl DefaultPermissionPolicy {
    #[must_use]
    pub const fn config_key(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Allow => "allow",
            Self::Block => "block",
        }
    }

    #[must_use]
    pub fn from_config_key(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "ask" | "default" => Some(Self::Ask),
            "allow" | "grant" => Some(Self::Allow),
            "block" | "deny" => Some(Self::Block),
            _ => None,
        }
    }

    #[must_use]
    pub const fn to_decision(self) -> PermissionDecision {
        match self {
            Self::Ask => PermissionDecision::Ask,
            Self::Allow => PermissionDecision::Allow,
            Self::Block => PermissionDecision::Block,
        }
    }

    #[must_use]
    pub const fn from_decision(decision: PermissionDecision) -> Self {
        match decision {
            PermissionDecision::Ask => Self::Ask,
            PermissionDecision::Allow => Self::Allow,
            PermissionDecision::Block => Self::Block,
        }
    }
}

/// Normalizes a requesting URL/origin to canonical `scheme://host[:port]` form
/// (lowercased scheme/host, default `:80`/`:443` stripped, path/query/fragment removed).
pub fn normalize_permission_origin(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (scheme_raw, rest) = trimmed.split_once("://")?;
    let scheme = scheme_raw.to_ascii_lowercase();
    if !matches!(scheme.as_str(), "http" | "https") {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("").trim();
    if authority.is_empty() {
        return None;
    }
    // Strip optional userinfo if ever present.
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, hp)| hp);
    if host_port.is_empty() {
        return None;
    }

    let (host, port) = if host_port.starts_with('[') {
        let close = host_port.find(']')?;
        let ipv6 = &host_port[..=close];
        let after = &host_port[close + 1..];
        if let Some(port_str) = after.strip_prefix(':') {
            (ipv6.to_ascii_lowercase(), Some(port_str))
        } else if after.is_empty() {
            (ipv6.to_ascii_lowercase(), None)
        } else {
            return None;
        }
    } else if let Some((h, p)) = host_port.rsplit_once(':') {
        if h.is_empty() {
            return None;
        }
        (h.to_ascii_lowercase(), Some(p))
    } else {
        (host_port.to_ascii_lowercase(), None)
    };

    if host.is_empty() || host.chars().any(char::is_whitespace) {
        return None;
    }
    let port_num = match port {
        Some(p) if !p.is_empty() => Some(p.parse::<u16>().ok()?),
        Some(_) | None => None,
    };
    let keep_port = match (scheme.as_str(), port_num) {
        ("http", Some(80)) | ("https", Some(443)) | (_, None) => None,
        (_, Some(p)) => Some(p),
    };
    match keep_port {
        Some(p) => Some(format!("{scheme}://{host}:{p}")),
        None => Some(format!("{scheme}://{host}")),
    }
}

/// Parses a user-entered domain or URL in Settings ("Add site") into a canonical origin.
/// Bare hostnames default to `https://`, except `localhost`, `127.0.0.1`, and `[::1]` which
/// default to `http://`.
pub fn parse_user_site_origin(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return None;
    }
    if trimmed.contains("://") {
        return normalize_permission_origin(trimmed);
    }
    let lower = trimmed.to_ascii_lowercase();
    let host_part = lower.split(['/', '?', '#']).next().unwrap_or("");
    let host_only = if host_part.starts_with('[') {
        host_part.find(']').map_or(host_part, |i| &host_part[..=i])
    } else {
        host_part.split(':').next().unwrap_or(host_part)
    };
    let is_local = matches!(host_only, "localhost" | "127.0.0.1" | "[::1]");
    if !is_local && !host_only.contains('.') {
        return None;
    }
    let scheme = if is_local { "http" } else { "https" };
    normalize_permission_origin(&format!("{scheme}://{trimmed}"))
}

/// Formats a normalized permission origin for UI display using Vetra's IDN homograph guard.
/// Standard `https://` origins display just the host (e.g. `developer.mozilla.org`), while
/// insecure `http://` origins keep their scheme visible.
#[must_use]
pub fn format_permission_origin_for_display(origin: &str) -> String {
    let normalized =
        normalize_permission_origin(origin).unwrap_or_else(|| origin.trim().to_string());
    let guarded = format_url_for_display(&normalized);
    if let Some(rest) = guarded.strip_prefix("https://") {
        rest.trim_end_matches('/').to_string()
    } else {
        guarded.trim_end_matches('/').to_string()
    }
}

/// Formats a list of requested permissions as a natural localized phrase (e.g.
/// `"Camera and Microphone"` / `"Камера и микрофон"`).
#[must_use]
pub fn format_permission_list(permissions: &[SitePermission], language: Language) -> String {
    let labels: Vec<&str> = permissions.iter().map(|p| p.label(language)).collect();
    match labels.as_slice() {
        [] => String::new(),
        [only] => (*only).to_string(),
        [a, b] => match language {
            Language::Russian => format!("{a} и {b}"),
            Language::English => format!("{a} and {b}"),
        },
        many => {
            let (head, last) = many.split_at(many.len() - 1);
            match language {
                Language::Russian => format!("{} и {}", head.join(", "), last[0]),
                Language::English => format!("{}, and {}", head.join(", "), last[0]),
            }
        }
    }
}

fn default_page_zoom_percent() -> u16 {
    DEFAULT_PAGE_ZOOM_PERCENT
}

/// Persistent (or RAM-only anonymous) store of default permission policies, default page zoom,
/// and per-origin Allow/Ask/Block & zoom overrides.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SitePermissions {
    pub defaults: BTreeMap<SitePermission, DefaultPermissionPolicy>,
    pub sites: BTreeMap<String, BTreeMap<SitePermission, PermissionDecision>>,
    #[serde(default = "default_page_zoom_percent")]
    pub default_zoom_percent: u16,
    #[serde(default)]
    pub site_zoom: BTreeMap<String, u16>,
}

impl Default for SitePermissions {
    fn default() -> Self {
        Self {
            defaults: BTreeMap::new(),
            sites: BTreeMap::new(),
            default_zoom_percent: DEFAULT_PAGE_ZOOM_PERCENT,
            site_zoom: BTreeMap::new(),
        }
    }
}

impl SitePermissions {
    #[must_use]
    pub fn default_zoom(&self) -> u16 {
        clamp_page_zoom_percent(self.default_zoom_percent)
    }

    pub fn set_default_zoom(&mut self, percent: u16) -> bool {
        let clamped = clamp_page_zoom_percent(percent);
        let prev = self.default_zoom();
        self.default_zoom_percent = clamped;
        prev != clamped
    }

    pub fn reset_default_zoom(&mut self) -> bool {
        self.set_default_zoom(DEFAULT_PAGE_ZOOM_PERCENT)
    }

    pub fn site_zoom_override(&self, origin: &str) -> Option<u16> {
        let key = normalize_permission_origin(origin)?;
        self.site_zoom
            .get(&key)
            .copied()
            .map(clamp_page_zoom_percent)
    }

    #[must_use]
    pub fn effective_zoom_percent(&self, origin: Option<&str>) -> u16 {
        origin
            .and_then(|o| self.site_zoom_override(o))
            .unwrap_or_else(|| self.default_zoom())
    }

    pub fn set_site_zoom_override(&mut self, origin: &str, zoom: Option<u16>) -> bool {
        let Some(key) = normalize_permission_origin(origin) else {
            return false;
        };
        match zoom {
            None => self.site_zoom.remove(&key).is_some(),
            Some(pct) => {
                let clamped = clamp_page_zoom_percent(pct);
                self.site_zoom.insert(key, clamped) != Some(clamped)
            }
        }
    }

    pub fn apply_interactive_site_zoom(&mut self, origin: &str, target_percent: u16) -> bool {
        let clamped = clamp_page_zoom_percent(target_percent);
        if clamped == self.default_zoom() {
            self.set_site_zoom_override(origin, None)
        } else {
            self.set_site_zoom_override(origin, Some(clamped))
        }
    }

    pub fn clear_site_zoom(&mut self, origin: &str) -> bool {
        self.set_site_zoom_override(origin, None)
    }

    #[must_use]
    pub fn has_any_site_rules(&self) -> bool {
        !self.sites.is_empty() || !self.site_zoom.is_empty()
    }

    #[must_use]
    pub fn all_site_origins(&self) -> BTreeSet<String> {
        let mut out: BTreeSet<String> = self.sites.keys().cloned().collect();
        for origin in self.site_zoom.keys() {
            out.insert(origin.clone());
        }
        out
    }

    #[must_use]
    pub fn default_policy(&self, permission: SitePermission) -> DefaultPermissionPolicy {
        self.defaults
            .get(&permission)
            .copied()
            .unwrap_or_else(|| DefaultPermissionPolicy::from_decision(permission.factory_default()))
    }

    #[must_use]
    pub fn has_custom_defaults(&self) -> bool {
        !self.defaults.is_empty() || self.default_zoom() != DEFAULT_PAGE_ZOOM_PERCENT
    }

    #[must_use]
    pub fn custom_defaults_count_in_group(&self, group: SitePermissionGroup) -> usize {
        self.defaults
            .keys()
            .filter(|perm| perm.group() == group)
            .count()
    }

    pub fn set_default_policy(
        &mut self,
        permission: SitePermission,
        policy: DefaultPermissionPolicy,
    ) -> bool {
        let decision = policy.to_decision();
        if !permission.default_choices().contains(&decision) {
            return false;
        }
        let prev = self.default_policy(permission);
        if prev == policy {
            return false;
        }
        if decision == permission.factory_default() {
            self.defaults.remove(&permission);
        } else {
            self.defaults.insert(permission, policy);
        }
        true
    }

    /// Resets all customized global defaults (permissions and default page zoom) back to factory values
    /// and returns the reset permission keys.
    pub fn reset_defaults(&mut self) -> Vec<SitePermission> {
        let reset: Vec<SitePermission> = self.defaults.keys().copied().collect();
        self.defaults.clear();
        self.default_zoom_percent = DEFAULT_PAGE_ZOOM_PERCENT;
        reset
    }

    #[must_use]
    pub fn site_override(
        &self,
        origin: &str,
        permission: SitePermission,
    ) -> Option<PermissionDecision> {
        let key = normalize_permission_origin(origin)?;
        self.sites.get(&key)?.get(&permission).copied()
    }

    #[must_use]
    pub fn effective_decision(
        &self,
        origin: &str,
        permission: SitePermission,
    ) -> PermissionDecision {
        if let Some(decision) = self.site_override(origin, permission) {
            if decision == PermissionDecision::Allow && !permission.is_persistable_allow() {
                return PermissionDecision::Ask;
            }
            return decision;
        }
        self.default_policy(permission).to_decision()
    }

    /// Evaluates whether a prompt for `permissions` on `origin` can be answered automatically
    /// from stored rules (`Some(Allow)` / `Some(Block)`), or needs user confirmation (`None`).
    #[must_use]
    pub fn resolve_prompt(
        &self,
        origin: &str,
        permissions: &[SitePermission],
    ) -> Option<PermissionDecision> {
        if permissions.is_empty() {
            return None;
        }
        let mut all_allow = true;
        for &perm in permissions {
            match self.effective_decision(origin, perm) {
                PermissionDecision::Block => return Some(PermissionDecision::Block),
                PermissionDecision::Allow if perm.is_persistable_allow() => {}
                _ => all_allow = false,
            }
        }
        if all_allow {
            Some(PermissionDecision::Allow)
        } else {
            None
        }
    }

    pub fn set_site_override(
        &mut self,
        origin: &str,
        permission: SitePermission,
        override_decision: Option<PermissionDecision>,
    ) -> bool {
        let Some(key) = normalize_permission_origin(origin) else {
            return false;
        };
        match override_decision {
            None => {
                let mut changed = false;
                if let Some(map) = self.sites.get_mut(&key) {
                    changed = map.remove(&permission).is_some();
                    if map.is_empty() {
                        self.sites.remove(&key);
                    }
                }
                changed
            }
            Some(decision) => {
                if !permission.site_override_choices().contains(&decision) {
                    return false;
                }
                if decision == PermissionDecision::Allow && !permission.is_persistable_allow() {
                    return false;
                }
                let map = self.sites.entry(key).or_default();
                let prev = map.insert(permission, decision);
                prev != Some(decision)
            }
        }
    }

    pub fn set_site_permission(
        &mut self,
        origin: &str,
        permission: SitePermission,
        decision: PermissionDecision,
    ) -> bool {
        self.set_site_override(origin, permission, Some(decision))
    }

    pub fn clear_site_permission(&mut self, origin: &str, permission: SitePermission) -> bool {
        self.set_site_override(origin, permission, None)
    }

    pub fn remove_site(&mut self, origin: &str) -> bool {
        let Some(key) = normalize_permission_origin(origin) else {
            let removed_perms = self.sites.remove(origin).is_some();
            let removed_zoom = self.site_zoom.remove(origin).is_some();
            return removed_perms || removed_zoom;
        };
        let removed_perms = self.sites.remove(&key).is_some();
        let removed_zoom = self.site_zoom.remove(&key).is_some();
        removed_perms || removed_zoom
    }

    pub fn clear_sites(&mut self) -> bool {
        if self.sites.is_empty() && self.site_zoom.is_empty() {
            return false;
        }
        self.sites.clear();
        self.site_zoom.clear();
        true
    }

    #[must_use]
    pub fn load_from_file(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(content) => Self::parse(&content),
            Err(_) => Self::default(),
        }
    }

    /// Persists site permissions and per-origin zoom settings atomically to `path`.
    ///
    /// # Errors
    ///
    /// Returns an error if writing the permissions file to `path` fails.
    pub fn save_to_file(&self, path: &Path) -> std::io::Result<()> {
        write_atomic(path, self.serialize(), "permissions.cfg.tmp")
    }

    #[must_use]
    pub fn parse(content: &str) -> Self {
        let mut out = Self::default();
        for raw_line in content.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(rest) = line.strip_prefix("default\t") {
                let mut parts = rest.splitn(2, '\t');
                let Some(perm_raw) = parts.next() else {
                    continue;
                };
                let Some(policy_raw) = parts.next() else {
                    continue;
                };
                if let (Some(perm), Some(policy)) = (
                    SitePermission::from_config_key(perm_raw),
                    DefaultPermissionPolicy::from_config_key(policy_raw),
                ) {
                    out.set_default_policy(perm, policy);
                }
            } else if let Some(rest) = line.strip_prefix("site\t") {
                let mut parts = rest.splitn(3, '\t');
                let Some(origin_raw) = parts.next() else {
                    continue;
                };
                let Some(perm_raw) = parts.next() else {
                    continue;
                };
                let Some(decision_raw) = parts.next() else {
                    continue;
                };
                let origin = unescape_field(origin_raw);
                if let (Some(perm), Some(decision)) = (
                    SitePermission::from_config_key(perm_raw),
                    PermissionDecision::from_config_key(decision_raw),
                ) {
                    out.set_site_permission(&origin, perm, decision);
                }
            } else if let Some(rest) = line.strip_prefix("default_zoom\t") {
                if let Ok(pct) = rest.trim().parse::<u16>() {
                    out.set_default_zoom(pct);
                }
            } else if let Some(rest) = line.strip_prefix("site_zoom\t") {
                let mut parts = rest.splitn(2, '\t');
                let Some(origin_raw) = parts.next() else {
                    continue;
                };
                let Some(pct_raw) = parts.next() else {
                    continue;
                };
                if let Ok(pct) = pct_raw.trim().parse::<u16>() {
                    let origin = unescape_field(origin_raw);
                    out.set_site_zoom_override(&origin, Some(pct));
                }
            }
        }
        out
    }

    #[must_use]
    pub fn serialize(&self) -> String {
        use std::fmt::Write as _;
        let mut out = String::from("# Vetra site permissions\n");
        let default_zoom = self.default_zoom();
        if default_zoom != DEFAULT_PAGE_ZOOM_PERCENT {
            let _ = writeln!(out, "default_zoom\t{default_zoom}");
        }
        for (&perm, &policy) in &self.defaults {
            if policy.to_decision() != perm.factory_default() {
                let _ = writeln!(
                    out,
                    "default\t{}\t{}",
                    perm.config_key(),
                    policy.config_key()
                );
            }
        }
        for (origin, perms) in &self.sites {
            let escaped_origin = escape_field(origin);
            for (&perm, &decision) in perms {
                let _ = writeln!(
                    out,
                    "site\t{}\t{}\t{}",
                    escaped_origin,
                    perm.config_key(),
                    decision.config_key()
                );
            }
        }
        for (origin, &pct) in &self.site_zoom {
            let _ = writeln!(
                out,
                "site_zoom\t{}\t{}",
                escape_field(origin),
                clamp_page_zoom_percent(pct)
            );
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_origin_strips_paths_default_ports_and_lowercases() {
        assert_eq!(
            normalize_permission_origin("HTTPS://Developer.Mozilla.ORG:443/en-US/docs?q=1#top"),
            Some("https://developer.mozilla.org".to_string())
        );
        assert_eq!(
            normalize_permission_origin("http://LocalHost:80/demo"),
            Some("http://localhost".to_string())
        );
        assert_eq!(
            normalize_permission_origin("http://127.0.0.1:8080/test"),
            Some("http://127.0.0.1:8080".to_string())
        );
        assert_eq!(normalize_permission_origin("vetra://settings"), None);
        assert_eq!(normalize_permission_origin("about:blank"), None);
    }

    #[test]
    fn parse_user_site_origin_accepts_domains_and_local_hosts() {
        assert_eq!(
            parse_user_site_origin("example.com"),
            Some("https://example.com".to_string())
        );
        assert_eq!(
            parse_user_site_origin("https://sub.example.com/path?x=1"),
            Some("https://sub.example.com".to_string())
        );
        assert_eq!(
            parse_user_site_origin("localhost:3000"),
            Some("http://localhost:3000".to_string())
        );
        assert_eq!(parse_user_site_origin("not a domain"), None);
        assert_eq!(parse_user_site_origin("justword"), None);
    }

    #[test]
    fn site_permissions_roundtrip_and_resolution() {
        let mut store = SitePermissions::default();
        assert!(store.set_default_policy(
            SitePermission::Notifications,
            DefaultPermissionPolicy::Block
        ));
        assert!(store.set_default_policy(SitePermission::Popups, DefaultPermissionPolicy::Allow));
        assert!(store.set_default_policy(SitePermission::Cookies, DefaultPermissionPolicy::Block));
        assert!(store.set_site_permission(
            "https://developer.mozilla.org/en-US/",
            SitePermission::Geolocation,
            PermissionDecision::Allow
        ));
        assert!(store.set_site_permission(
            "https://example.com/",
            SitePermission::Camera,
            PermissionDecision::Block
        ));
        // Explicit Ask override on a site when global default is Block.
        assert!(store.set_site_permission(
            "https://example.com/",
            SitePermission::Notifications,
            PermissionDecision::Ask
        ));
        // ScreenCapture and Bluetooth Allow are never persisted.
        assert!(!store.set_site_permission(
            "https://example.com/",
            SitePermission::ScreenCapture,
            PermissionDecision::Allow
        ));
        assert!(!store.set_site_permission(
            "https://example.com/",
            SitePermission::Bluetooth,
            PermissionDecision::Allow
        ));

        let serialized = store.serialize();
        let parsed = SitePermissions::parse(&serialized);
        assert_eq!(parsed, store);

        assert_eq!(
            parsed.resolve_prompt(
                "https://developer.mozilla.org",
                &[SitePermission::Geolocation]
            ),
            Some(PermissionDecision::Allow)
        );
        assert_eq!(
            parsed.resolve_prompt("https://other.example", &[SitePermission::Notifications]),
            Some(PermissionDecision::Block)
        );
        assert_eq!(
            parsed.resolve_prompt("https://example.com", &[SitePermission::Notifications]),
            None
        );
        assert_eq!(
            parsed.resolve_prompt("https://example.com", &[SitePermission::Geolocation]),
            None
        );
        // Combined Camera (Block) + Microphone (Ask) resolves to Block.
        assert_eq!(
            parsed.resolve_prompt(
                "https://example.com",
                &[SitePermission::Camera, SitePermission::Microphone]
            ),
            Some(PermissionDecision::Block)
        );
    }

    #[test]
    fn clearing_site_permission_removes_override_and_prunes_empty_site() {
        let mut store = SitePermissions::default();
        store.set_site_permission(
            "https://example.com",
            SitePermission::Geolocation,
            PermissionDecision::Allow,
        );
        assert_eq!(store.sites.len(), 1);
        assert!(store.clear_site_permission("https://example.com", SitePermission::Geolocation,));
        assert!(store.sites.is_empty());
    }

    #[test]
    fn format_permission_origin_applies_idn_guard_and_strips_https() {
        assert_eq!(
            format_permission_origin_for_display("https://developer.mozilla.org"),
            "developer.mozilla.org"
        );
        assert_eq!(
            format_permission_origin_for_display("http://localhost:8080"),
            "http://localhost:8080"
        );
    }

    #[test]
    fn site_zoom_and_default_zoom_roundtrip_and_ctrl_zero_removes_custom_override() {
        let mut store = SitePermissions::default();
        assert_eq!(store.default_zoom(), 100);
        assert_eq!(
            store.effective_zoom_percent(Some("https://example.com")),
            100
        );

        assert!(store.set_default_zoom(125));
        assert!(store.has_custom_defaults());
        assert_eq!(
            store.effective_zoom_percent(Some("https://example.com")),
            125
        );

        // Interactive zoom to 150% creates a custom per-site override.
        assert!(store.apply_interactive_site_zoom("https://example.com/docs", 150));
        assert_eq!(store.site_zoom_override("https://example.com"), Some(150));
        assert_eq!(
            store.effective_zoom_percent(Some("https://example.com")),
            150
        );

        // Stepping back to the active default (125%) automatically drops the redundant site override.
        assert!(store.apply_interactive_site_zoom("https://example.com", 125));
        assert_eq!(store.site_zoom_override("https://example.com"), None);

        // Explicit 100% override while default is 125% is preserved until Ctrl+0 (`clear_site_zoom`).
        assert!(store.set_site_zoom_override("https://example.com", Some(100)));
        assert_eq!(
            store.effective_zoom_percent(Some("https://example.com")),
            100
        );

        let serialized = store.serialize();
        let parsed = SitePermissions::parse(&serialized);
        assert_eq!(parsed.default_zoom(), 125);
        assert_eq!(parsed.site_zoom_override("https://example.com"), Some(100));

        // Ctrl+0 removes the custom assignment from Sites and restores default zoom (125%).
        let mut parsed = parsed;
        assert!(parsed.clear_site_zoom("https://example.com"));
        assert_eq!(parsed.site_zoom_override("https://example.com"), None);
        assert_eq!(
            parsed.effective_zoom_percent(Some("https://example.com")),
            125
        );
        assert!(!parsed.has_any_site_rules());
    }
}
