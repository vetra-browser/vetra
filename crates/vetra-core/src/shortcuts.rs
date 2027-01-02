use crate::i18n::Language;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

fn russian_char_to_qwerty(ch: char) -> Option<&'static str> {
    match ch {
        'й' | 'Й' => Some("q"),
        'ц' | 'Ц' => Some("w"),
        'у' | 'У' => Some("e"),
        'к' | 'К' => Some("r"),
        'е' | 'Е' => Some("t"),
        'н' | 'Н' => Some("y"),
        'г' | 'Г' => Some("u"),
        'ш' | 'Ш' => Some("i"),
        'щ' | 'Щ' => Some("o"),
        'з' | 'З' => Some("p"),
        'х' | 'Х' => Some("["),
        'ъ' | 'Ъ' => Some("]"),
        'ф' | 'Ф' => Some("a"),
        'ы' | 'Ы' => Some("s"),
        'в' | 'В' => Some("d"),
        'а' | 'А' => Some("f"),
        'п' | 'П' => Some("g"),
        'р' | 'Р' => Some("h"),
        'о' | 'О' => Some("j"),
        'л' | 'Л' => Some("k"),
        'д' | 'Д' => Some("l"),
        'ж' | 'Ж' => Some(";"),
        'э' | 'Э' => Some("'"),
        'я' | 'Я' => Some("z"),
        'ч' | 'Ч' => Some("x"),
        'с' | 'С' => Some("c"),
        'м' | 'М' => Some("v"),
        'и' | 'И' => Some("b"),
        'т' | 'Т' => Some("n"),
        'ь' | 'Ь' => Some("m"),
        'б' | 'Б' => Some(","),
        'ю' | 'Ю' => Some("."),
        'ё' | 'Ё' => Some("`"),
        _ => None,
    }
}

fn is_function_key(key: &str) -> bool {
    let Some(num) = key.strip_prefix('f') else {
        return false;
    };
    matches!(num.parse::<u8>(), Ok(1..=24))
}

/// Maps a key token (from GPUI `Keystroke::key`, Win32/CEF key names, or user `init.js`)
/// to a canonical lowercased US-QWERTY key identifier.
#[must_use]
pub fn map_key_to_us_qwerty(raw_key: &str) -> Option<String> {
    let trimmed = raw_key.trim();
    if trimmed.is_empty() {
        return None;
    }

    let mut chars = trimmed.chars();
    if let (Some(ch), None) = (chars.next(), chars.next()) {
        if let Some(mapped) = russian_char_to_qwerty(ch) {
            return Some(mapped.to_string());
        }
        if ch.is_ascii_graphic() {
            return Some(ch.to_ascii_lowercase().to_string());
        }
        return None;
    }

    let lower = trimmed.to_ascii_lowercase();
    match lower.as_str() {
        "esc" => Some("escape".to_string()),
        "return" => Some("enter".to_string()),
        "del" => Some("delete".to_string()),
        "ins" => Some("insert".to_string()),
        "pgup" => Some("pageup".to_string()),
        "pgdn" | "pgdown" => Some("pagedown".to_string()),
        "space" | "backspace" | "tab" | "enter" | "escape" | "up" | "down" | "left" | "right"
        | "home" | "end" | "pageup" | "pagedown" | "insert" | "delete" | "back" | "forward"
        | "menu" => Some(lower),
        _ if is_function_key(&lower) => Some(lower),
        _ => None,
    }
}

fn compose_canonical_shortcut(ctrl: bool, shift: bool, alt: bool, key: &str) -> String {
    let mut parts = Vec::with_capacity(4);
    if ctrl {
        parts.push("ctrl");
    }
    if shift {
        parts.push("shift");
    }
    if alt {
        parts.push("alt");
    }
    parts.push(key);
    parts.join("+")
}

fn is_valid_browser_shortcut_chord(
    ctrl: bool,
    shift: bool,
    alt: bool,
    canonical_key: &str,
) -> bool {
    ctrl || alt
        || is_function_key(canonical_key)
        || (shift && matches!(canonical_key, "delete" | "backspace" | "insert"))
}

fn normalize_shifted_oem_key(shift: bool, canonical_key: String) -> (bool, String) {
    if shift && canonical_key == "=" {
        (false, "+".to_string())
    } else if shift && canonical_key == "?" {
        (true, "/".to_string())
    } else {
        (shift, canonical_key)
    }
}

/// Formats a keyboard event into a canonical lowercased shortcut (e.g. `"ctrl+shift+b"`, `"f9"`).
/// Returns `None` for unmodified non-function keys so ordinary typing is never treated as a hotkey.
#[must_use]
pub fn format_shortcut(ctrl: bool, shift: bool, alt: bool, key: &str) -> Option<String> {
    let raw_canonical = map_key_to_us_qwerty(key)?;
    let (shift, canonical_key) = normalize_shifted_oem_key(shift, raw_canonical);
    if !is_valid_browser_shortcut_chord(ctrl, shift, alt, &canonical_key) {
        return None;
    }
    Some(compose_canonical_shortcut(ctrl, shift, alt, &canonical_key))
}

fn parse_shortcut_parts(raw: &str) -> Option<(bool, bool, bool, String)> {
    const MODIFIER_PREFIXES: &[(&str, u8)] = &[
        ("control", 1),
        ("ctrl", 1),
        ("command", 1),
        ("cmd", 1),
        ("meta", 1),
        ("super", 1),
        ("win", 1),
        ("shift", 2),
        ("alt", 3),
        ("option", 3),
        ("opt", 3),
    ];

    let mut rest = raw.trim();
    if rest.is_empty() {
        return None;
    }

    let mut ctrl = false;
    let mut shift = false;
    let mut alt = false;

    'outer: loop {
        let trimmed = rest.trim_start();
        for &(name, kind) in MODIFIER_PREFIXES {
            if trimmed
                .get(..name.len())
                .is_some_and(|head| head.eq_ignore_ascii_case(name))
            {
                let after_mod = trimmed[name.len()..].trim_start();
                if let Some(after_sep) = after_mod
                    .strip_prefix('+')
                    .or_else(|| after_mod.strip_prefix('-'))
                {
                    let next = after_sep.trim_start();
                    if !next.is_empty() {
                        match kind {
                            1 => ctrl = true,
                            2 => shift = true,
                            3 => alt = true,
                            _ => {}
                        }
                        rest = next;
                        continue 'outer;
                    }
                }
            }
        }
        rest = trimmed;
        break;
    }

    let raw_canonical = map_key_to_us_qwerty(rest)?;
    let (shift, canonical_key) = normalize_shifted_oem_key(shift, raw_canonical);
    Some((ctrl, shift, alt, canonical_key))
}

/// Parses a human-written or engine-emitted shortcut string (supporting `+` or `-` separators,
/// arbitrary modifier order, and Cyrillic layout keys) into canonical `"ctrl+shift+alt+<key>"`.
#[must_use]
pub fn normalize_shortcut(raw: &str) -> Option<String> {
    let (ctrl, shift, alt, canonical_key) = parse_shortcut_parts(raw)?;
    Some(compose_canonical_shortcut(ctrl, shift, alt, &canonical_key))
}

/// Parses a shortcut intended as a browser-level hotkey, rejecting unmodified typing keys
/// (such as bare `"t"` or `"Shift+T"`) while allowing `Ctrl`/`Alt` chords, `F1`–`F24`,
/// and `Shift+Delete` / `Shift+Backspace` / `Shift+Insert`.
#[must_use]
pub fn parse_browser_shortcut(raw: &str) -> Option<String> {
    let (ctrl, shift, alt, canonical_key) = parse_shortcut_parts(raw)?;
    if !is_valid_browser_shortcut_chord(ctrl, shift, alt, &canonical_key) {
        return None;
    }
    Some(compose_canonical_shortcut(ctrl, shift, alt, &canonical_key))
}

/// Formats a shortcut string into human-readable display casing (e.g. `"Ctrl+Shift+Tab"`,
/// `"Alt+Left"`, `"Ctrl+,"`, `"F11"`).
#[must_use]
pub fn format_shortcut_display(raw: &str) -> Option<String> {
    let (ctrl, shift, alt, canonical_key) = parse_shortcut_parts(raw)?;
    let mut parts: Vec<String> = Vec::with_capacity(4);
    if ctrl {
        parts.push("Ctrl".to_string());
    }
    if shift {
        parts.push("Shift".to_string());
    }
    if alt {
        parts.push("Alt".to_string());
    }
    let key_label = match canonical_key.as_str() {
        "escape" => "Esc".to_string(),
        "enter" => "Enter".to_string(),
        "tab" => "Tab".to_string(),
        "space" => "Space".to_string(),
        "backspace" => "Backspace".to_string(),
        "delete" => "Delete".to_string(),
        "insert" => "Insert".to_string(),
        "home" => "Home".to_string(),
        "end" => "End".to_string(),
        "pageup" => "PageUp".to_string(),
        "pagedown" => "PageDown".to_string(),
        "up" => "Up".to_string(),
        "down" => "Down".to_string(),
        "left" => "Left".to_string(),
        "right" => "Right".to_string(),
        "back" => "Back".to_string(),
        "forward" => "Forward".to_string(),
        "menu" => "Menu".to_string(),
        k if is_function_key(k) => k.to_ascii_uppercase(),
        k if k.len() == 1 => k.to_ascii_uppercase(),
        k => k.to_string(),
    };
    parts.push(key_label);
    Some(parts.join("+"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ShortcutGroup {
    Tabs,
    NumberedTabs,
    Pages,
    Navigation,
    Window,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ShortcutAction {
    NewTab,
    NewTabLeft,
    NewTabRight,
    CloseTab,
    ReopenClosedTab,
    NextTab,
    PreviousTab,
    MoveTabLeft,
    MoveTabRight,
    MoveTabToBeginning,
    MoveTabToEnd,
    MoveTabToNewWindow,
    ReloadTab,
    ReloadTabIgnoreCache,
    GoBack,
    GoForward,
    FocusAddressBar,
    DeleteAddressSuggestion,
    FindInPage,
    FindNext,
    FindPrevious,
    BookmarkPage,
    ZoomIn,
    ZoomOut,
    ResetZoom,
    ToggleFullscreen,
    ToggleBookmarksBar,
    ToggleSidePanels,
    ToggleLeftSidePanel,
    ToggleRightSidePanel,
    OpenFile,
    OpenBookmarks,
    OpenHistory,
    OpenDownloads,
    OpenSettings,
    NewWindow,
    NewAnonymousWindow,
    CloseWindow,
    RestartApp,
    ExitApp,
    MuteTab,
    PinTab,
    DuplicateTab,
    CopyTabAddress,
    UnloadTab,
    UnloadOtherTabs,
    CloseOtherTabs,
    CloseTabsToRight,
    SelectTab1,
    SelectTab2,
    SelectTab3,
    SelectTab4,
    SelectTab5,
    SelectTab6,
    SelectTab7,
    SelectTab8,
    SelectLastTab,
}

impl ShortcutAction {
    pub const ALL: &'static [Self] = &[
        Self::NewTab,
        Self::NewTabLeft,
        Self::NewTabRight,
        Self::CloseTab,
        Self::ReopenClosedTab,
        Self::NextTab,
        Self::PreviousTab,
        Self::MoveTabLeft,
        Self::MoveTabRight,
        Self::MoveTabToBeginning,
        Self::MoveTabToEnd,
        Self::MoveTabToNewWindow,
        Self::MuteTab,
        Self::PinTab,
        Self::DuplicateTab,
        Self::CopyTabAddress,
        Self::UnloadTab,
        Self::UnloadOtherTabs,
        Self::CloseOtherTabs,
        Self::CloseTabsToRight,
        Self::SelectTab1,
        Self::SelectTab2,
        Self::SelectTab3,
        Self::SelectTab4,
        Self::SelectTab5,
        Self::SelectTab6,
        Self::SelectTab7,
        Self::SelectTab8,
        Self::SelectLastTab,
        Self::ReloadTab,
        Self::ReloadTabIgnoreCache,
        Self::FindInPage,
        Self::FindNext,
        Self::FindPrevious,
        Self::BookmarkPage,
        Self::ZoomIn,
        Self::ZoomOut,
        Self::ResetZoom,
        Self::GoBack,
        Self::GoForward,
        Self::FocusAddressBar,
        Self::DeleteAddressSuggestion,
        Self::OpenFile,
        Self::OpenBookmarks,
        Self::OpenHistory,
        Self::OpenDownloads,
        Self::OpenSettings,
        Self::ToggleFullscreen,
        Self::ToggleBookmarksBar,
        Self::ToggleSidePanels,
        Self::ToggleLeftSidePanel,
        Self::ToggleRightSidePanel,
        Self::NewWindow,
        Self::NewAnonymousWindow,
        Self::CloseWindow,
        Self::RestartApp,
        Self::ExitApp,
    ];

    #[must_use]
    pub const fn group(self) -> ShortcutGroup {
        match self {
            Self::NewTab
            | Self::NewTabLeft
            | Self::NewTabRight
            | Self::CloseTab
            | Self::ReopenClosedTab
            | Self::NextTab
            | Self::PreviousTab
            | Self::MoveTabLeft
            | Self::MoveTabRight
            | Self::MoveTabToBeginning
            | Self::MoveTabToEnd
            | Self::MoveTabToNewWindow
            | Self::MuteTab
            | Self::PinTab
            | Self::DuplicateTab
            | Self::CopyTabAddress
            | Self::UnloadTab
            | Self::UnloadOtherTabs
            | Self::CloseOtherTabs
            | Self::CloseTabsToRight => ShortcutGroup::Tabs,
            Self::ReloadTab
            | Self::ReloadTabIgnoreCache
            | Self::FindInPage
            | Self::FindNext
            | Self::FindPrevious
            | Self::BookmarkPage
            | Self::ZoomIn
            | Self::ZoomOut
            | Self::ResetZoom => ShortcutGroup::Pages,
            Self::GoBack
            | Self::GoForward
            | Self::FocusAddressBar
            | Self::DeleteAddressSuggestion
            | Self::OpenFile
            | Self::OpenBookmarks
            | Self::OpenHistory
            | Self::OpenDownloads
            | Self::OpenSettings => ShortcutGroup::Navigation,
            Self::ToggleFullscreen
            | Self::ToggleBookmarksBar
            | Self::ToggleSidePanels
            | Self::ToggleLeftSidePanel
            | Self::ToggleRightSidePanel
            | Self::NewWindow
            | Self::NewAnonymousWindow
            | Self::CloseWindow
            | Self::RestartApp
            | Self::ExitApp => ShortcutGroup::Window,
            Self::SelectTab1
            | Self::SelectTab2
            | Self::SelectTab3
            | Self::SelectTab4
            | Self::SelectTab5
            | Self::SelectTab6
            | Self::SelectTab7
            | Self::SelectTab8
            | Self::SelectLastTab => ShortcutGroup::NumberedTabs,
        }
    }

    #[must_use]
    pub const fn config_key(self) -> &'static str {
        match self {
            Self::NewTab => "new_tab",
            Self::NewTabLeft => "new_tab_left",
            Self::NewTabRight => "new_tab_right",
            Self::CloseTab => "close_tab",
            Self::ReopenClosedTab => "reopen_closed_tab",
            Self::NextTab => "next_tab",
            Self::PreviousTab => "previous_tab",
            Self::MoveTabLeft => "move_tab_left",
            Self::MoveTabRight => "move_tab_right",
            Self::MoveTabToBeginning => "move_tab_to_beginning",
            Self::MoveTabToEnd => "move_tab_to_end",
            Self::MoveTabToNewWindow => "move_tab_to_new_window",
            Self::ReloadTab => "reload_tab",
            Self::ReloadTabIgnoreCache => "reload_tab_ignore_cache",
            Self::GoBack => "go_back",
            Self::GoForward => "go_forward",
            Self::FocusAddressBar => "focus_address_bar",
            Self::DeleteAddressSuggestion => "delete_address_suggestion",
            Self::FindInPage => "find_in_page",
            Self::FindNext => "find_next",
            Self::FindPrevious => "find_previous",
            Self::BookmarkPage => "bookmark_page",
            Self::ZoomIn => "zoom_in",
            Self::ZoomOut => "zoom_out",
            Self::ResetZoom => "reset_zoom",
            Self::ToggleFullscreen => "toggle_fullscreen",
            Self::ToggleBookmarksBar => "toggle_bookmarks_bar",
            Self::ToggleSidePanels => "toggle_side_panels",
            Self::ToggleLeftSidePanel => "toggle_left_side_panel",
            Self::ToggleRightSidePanel => "toggle_right_side_panel",
            Self::OpenFile => "open_file",
            Self::OpenBookmarks => "open_bookmarks",
            Self::OpenHistory => "open_history",
            Self::OpenDownloads => "open_downloads",
            Self::OpenSettings => "open_settings",
            Self::NewWindow => "new_window",
            Self::NewAnonymousWindow => "new_anonymous_window",
            Self::CloseWindow => "close_window",
            Self::RestartApp => "restart_app",
            Self::ExitApp => "exit_app",
            Self::MuteTab => "mute_tab",
            Self::PinTab => "pin_tab",
            Self::DuplicateTab => "duplicate_tab",
            Self::CopyTabAddress => "copy_tab_address",
            Self::UnloadTab => "unload_tab",
            Self::UnloadOtherTabs => "unload_other_tabs",
            Self::CloseOtherTabs => "close_other_tabs",
            Self::CloseTabsToRight => "close_tabs_to_right",
            Self::SelectTab1 => "select_tab_1",
            Self::SelectTab2 => "select_tab_2",
            Self::SelectTab3 => "select_tab_3",
            Self::SelectTab4 => "select_tab_4",
            Self::SelectTab5 => "select_tab_5",
            Self::SelectTab6 => "select_tab_6",
            Self::SelectTab7 => "select_tab_7",
            Self::SelectTab8 => "select_tab_8",
            Self::SelectLastTab => "select_last_tab",
        }
    }

    #[must_use]
    pub fn from_config_key(key: &str) -> Option<Self> {
        let trimmed = key.trim();
        Self::ALL
            .iter()
            .copied()
            .find(|action| action.config_key().eq_ignore_ascii_case(trimmed))
    }

    #[must_use]
    pub const fn default_shortcuts(self) -> &'static [&'static str] {
        match self {
            Self::NewTab => &["ctrl+t"],
            Self::CloseTab => &["ctrl+w", "ctrl+f4"],
            Self::ReopenClosedTab => &["ctrl+shift+t"],
            Self::NextTab => &["ctrl+tab", "ctrl+pagedown"],
            Self::PreviousTab => &["ctrl+shift+tab", "ctrl+pageup"],
            Self::MoveTabLeft => &["ctrl+shift+pageup"],
            Self::MoveTabRight => &["ctrl+shift+pagedown"],
            Self::ReloadTab => &["ctrl+r", "f5"],
            Self::ReloadTabIgnoreCache => &["ctrl+shift+r", "ctrl+f5"],
            Self::GoBack => &["alt+left"],
            Self::GoForward => &["alt+right"],
            Self::FocusAddressBar => &["ctrl+l", "alt+d", "f6"],
            Self::DeleteAddressSuggestion => &["shift+delete"],
            Self::FindInPage => &["ctrl+f"],
            Self::FindNext => &["f3", "ctrl+g"],
            Self::FindPrevious => &["shift+f3", "ctrl+shift+g"],
            Self::BookmarkPage => &["ctrl+d"],
            Self::ZoomIn => &["ctrl++", "ctrl+="],
            Self::ZoomOut => &["ctrl+-"],
            Self::ResetZoom => &["ctrl+0"],
            Self::ToggleFullscreen => &["f11"],
            Self::ToggleBookmarksBar => &["ctrl+shift+b"],
            Self::ToggleSidePanels => &["ctrl+alt+z", "ctrl+shift+/"],
            Self::OpenFile => &["ctrl+o"],
            Self::OpenBookmarks => &["ctrl+shift+o"],
            Self::OpenHistory => &["ctrl+h"],
            Self::OpenDownloads => &["ctrl+j"],
            Self::OpenSettings => &["ctrl+,"],
            Self::NewWindow => &["ctrl+n"],
            Self::NewAnonymousWindow => &["ctrl+shift+n"],
            Self::CloseWindow => &["ctrl+shift+w"],
            Self::ExitApp => &["ctrl+shift+q"],
            Self::MuteTab => &["ctrl+m"],
            Self::CopyTabAddress => &["ctrl+shift+c"],
            Self::RestartApp
            | Self::ToggleLeftSidePanel
            | Self::ToggleRightSidePanel
            | Self::NewTabLeft
            | Self::NewTabRight
            | Self::MoveTabToBeginning
            | Self::MoveTabToEnd
            | Self::MoveTabToNewWindow
            | Self::PinTab
            | Self::DuplicateTab
            | Self::UnloadTab
            | Self::UnloadOtherTabs
            | Self::CloseOtherTabs
            | Self::CloseTabsToRight => &[],
            Self::SelectTab1 => &["ctrl+1"],
            Self::SelectTab2 => &["ctrl+2"],
            Self::SelectTab3 => &["ctrl+3"],
            Self::SelectTab4 => &["ctrl+4"],
            Self::SelectTab5 => &["ctrl+5"],
            Self::SelectTab6 => &["ctrl+6"],
            Self::SelectTab7 => &["ctrl+7"],
            Self::SelectTab8 => &["ctrl+8"],
            Self::SelectLastTab => &["ctrl+9"],
        }
    }

    #[must_use]
    pub const fn intercept_in_web_pages(self) -> bool {
        !matches!(self, Self::DeleteAddressSuggestion)
    }

    #[must_use]
    pub const fn title(self, language: Language) -> &'static str {
        let s = language.strings();
        match self {
            Self::NewTab => s.shortcut_new_tab,
            Self::NewTabLeft => s.shortcut_new_tab_left,
            Self::NewTabRight => s.shortcut_new_tab_right,
            Self::CloseTab => s.shortcut_close_tab,
            Self::ReopenClosedTab => s.shortcut_reopen_closed_tab,
            Self::NextTab => s.shortcut_next_tab,
            Self::PreviousTab => s.shortcut_previous_tab,
            Self::MoveTabLeft => s.shortcut_move_tab_left,
            Self::MoveTabRight => s.shortcut_move_tab_right,
            Self::MoveTabToBeginning => s.shortcut_move_tab_to_beginning,
            Self::MoveTabToEnd => s.shortcut_move_tab_to_end,
            Self::MoveTabToNewWindow => s.shortcut_move_tab_to_new_window,
            Self::ReloadTab => s.shortcut_reload_tab,
            Self::ReloadTabIgnoreCache => s.shortcut_reload_tab_ignore_cache,
            Self::GoBack => s.shortcut_go_back,
            Self::GoForward => s.shortcut_go_forward,
            Self::FocusAddressBar => s.shortcut_focus_address_bar,
            Self::DeleteAddressSuggestion => s.shortcut_delete_address_suggestion,
            Self::FindInPage => s.shortcut_find_in_page,
            Self::FindNext => s.shortcut_find_next,
            Self::FindPrevious => s.shortcut_find_previous,
            Self::BookmarkPage => s.shortcut_bookmark_page,
            Self::ZoomIn => s.shortcut_zoom_in,
            Self::ZoomOut => s.shortcut_zoom_out,
            Self::ResetZoom => s.shortcut_reset_zoom,
            Self::ToggleFullscreen => s.shortcut_toggle_fullscreen,
            Self::ToggleBookmarksBar => s.shortcut_toggle_bookmarks_bar,
            Self::ToggleSidePanels => s.shortcut_toggle_side_panels,
            Self::ToggleLeftSidePanel => s.shortcut_toggle_left_side_panel,
            Self::ToggleRightSidePanel => s.shortcut_toggle_right_side_panel,
            Self::OpenFile => s.shortcut_open_file,
            Self::OpenBookmarks => s.shortcut_open_bookmarks,
            Self::OpenHistory => s.shortcut_open_history,
            Self::OpenDownloads => s.shortcut_open_downloads,
            Self::OpenSettings => s.shortcut_open_settings,
            Self::NewWindow => s.shortcut_new_window,
            Self::NewAnonymousWindow => s.shortcut_new_anonymous_window,
            Self::CloseWindow => s.shortcut_close_window,
            Self::RestartApp => s.shortcut_restart_app,
            Self::ExitApp => s.shortcut_exit_app,
            Self::MuteTab => s.shortcut_mute_tab,
            Self::PinTab => s.shortcut_pin_tab,
            Self::DuplicateTab => s.shortcut_duplicate_tab,
            Self::CopyTabAddress => s.shortcut_copy_tab_address,
            Self::UnloadTab => s.shortcut_unload_tab,
            Self::UnloadOtherTabs => s.shortcut_unload_other_tabs,
            Self::CloseOtherTabs => s.shortcut_close_other_tabs,
            Self::CloseTabsToRight => s.shortcut_close_tabs_to_right,
            Self::SelectTab1 => s.shortcut_select_tab_1,
            Self::SelectTab2 => s.shortcut_select_tab_2,
            Self::SelectTab3 => s.shortcut_select_tab_3,
            Self::SelectTab4 => s.shortcut_select_tab_4,
            Self::SelectTab5 => s.shortcut_select_tab_5,
            Self::SelectTab6 => s.shortcut_select_tab_6,
            Self::SelectTab7 => s.shortcut_select_tab_7,
            Self::SelectTab8 => s.shortcut_select_tab_8,
            Self::SelectLastTab => s.shortcut_select_last_tab,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShortcutBindings {
    entries: Vec<(ShortcutAction, Vec<String>)>,
}

impl Default for ShortcutBindings {
    fn default() -> Self {
        let entries = ShortcutAction::ALL
            .iter()
            .copied()
            .map(|action| {
                let defaults = action
                    .default_shortcuts()
                    .iter()
                    .map(|s| (*s).to_string())
                    .collect();
                (action, defaults)
            })
            .collect();
        Self { entries }
    }
}

pub(crate) fn split_shortcut_list(raw: &str) -> Vec<&str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
        return Vec::new();
    }
    let mut parts = Vec::new();
    let mut seg_start = 0usize;
    let mut last_non_ws: Option<char> = None;

    for (byte_idx, ch) in trimmed.char_indices() {
        if (ch == '|' || ch == ',')
            && matches!(
                last_non_ws,
                Some(prev)
                    if (prev != '+' && prev != '-')
                        || parse_shortcut_parts(trimmed[seg_start..byte_idx].trim()).is_some()
            )
        {
            let segment = trimmed[seg_start..byte_idx].trim();
            if !segment.is_empty() {
                parts.push(segment);
            }
            seg_start = byte_idx + ch.len_utf8();
            last_non_ws = None;
        } else if !ch.is_whitespace() {
            last_non_ws = Some(ch);
        }
    }

    let tail = trimmed[seg_start..].trim();
    if !tail.is_empty() {
        parts.push(tail);
    }
    parts
}

impl ShortcutBindings {
    pub(crate) fn from_explicit_overrides(overrides: &[(ShortcutAction, Vec<String>)]) -> Self {
        let mut result = Self::default();
        if overrides.is_empty() {
            return result;
        }

        let mut claimed = HashSet::new();
        let mut explicit_actions = HashSet::new();
        let mut deduped_overrides: Vec<(ShortcutAction, Vec<String>)> =
            Vec::with_capacity(overrides.len());

        for (action, list) in overrides {
            explicit_actions.insert(*action);
            let mut clean = Vec::with_capacity(list.len());
            for item in list {
                if claimed.insert(item.clone()) {
                    clean.push(item.clone());
                }
            }
            deduped_overrides.push((*action, clean));
        }

        for (action, slots) in &mut result.entries {
            if let Some((_, custom)) = deduped_overrides.iter().find(|(a, _)| a == action) {
                slots.clone_from(custom);
            } else if !explicit_actions.contains(action) {
                slots.retain(|s| !claimed.contains(s));
            }
        }
        result
    }

    fn slot_mut(&mut self, action: ShortcutAction) -> &mut Vec<String> {
        if let Some(pos) = self.entries.iter().position(|(a, _)| *a == action) {
            return &mut self.entries[pos].1;
        }
        self.entries.push((action, Vec::new()));
        &mut self.entries.last_mut().expect("pushed entry").1
    }

    #[must_use]
    pub fn shortcuts_for(&self, action: ShortcutAction) -> &[String] {
        self.entries
            .iter()
            .find(|(a, _)| *a == action)
            .map_or(&[], |(_, list)| list.as_slice())
    }

    #[must_use]
    pub fn action_for_shortcut(&self, shortcut: &str) -> Option<ShortcutAction> {
        let canonical = parse_browser_shortcut(shortcut)?;
        self.entries
            .iter()
            .find(|(_, list)| list.iter().any(|s| s == &canonical))
            .map(|(action, _)| *action)
    }

    #[must_use]
    pub fn all_canonical_shortcuts(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (_, list) in &self.entries {
            for sc in list {
                if !out.contains(sc) {
                    out.push(sc.clone());
                }
            }
        }
        out
    }

    #[must_use]
    pub fn all_intercepted_canonical_shortcuts(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (action, list) in &self.entries {
            if !action.intercept_in_web_pages() {
                continue;
            }
            for sc in list {
                if !out.contains(sc) {
                    out.push(sc.clone());
                }
            }
        }
        out
    }

    #[must_use]
    pub fn primary_display(&self, action: ShortcutAction) -> Option<String> {
        self.shortcuts_for(action)
            .first()
            .and_then(|sc| format_shortcut_display(sc))
    }

    #[must_use]
    pub fn is_action_default(&self, action: ShortcutAction) -> bool {
        let current = self.shortcuts_for(action);
        let defaults = action.default_shortcuts();
        current.len() == defaults.len() && current.iter().zip(defaults).all(|(a, b)| a == b)
    }

    #[must_use]
    pub fn is_all_default(&self) -> bool {
        ShortcutAction::ALL
            .iter()
            .copied()
            .all(|action| self.is_action_default(action))
    }

    #[must_use]
    pub fn find_conflict(
        &self,
        target_action: ShortcutAction,
        shortcut: &str,
    ) -> Option<ShortcutAction> {
        let canonical = parse_browser_shortcut(shortcut)?;
        self.entries
            .iter()
            .find(|(action, list)| {
                *action != target_action && list.iter().any(|existing| existing == &canonical)
            })
            .map(|(action, _)| *action)
    }

    /// Assigns `shortcut` to `action`, optionally replacing an existing slot.
    ///
    /// # Errors
    ///
    /// Returns `Err(conflicting)` when the normalized shortcut is already bound to another
    /// [`ShortcutAction`] and `force_steal` is `false`.
    pub fn assign_shortcut(
        &mut self,
        action: ShortcutAction,
        replace_index: Option<usize>,
        shortcut: &str,
        force_steal: bool,
    ) -> Result<(), ShortcutAction> {
        let Some(canonical) = parse_browser_shortcut(shortcut) else {
            return Ok(());
        };
        if let Some(conflicting) = self.find_conflict(action, &canonical) {
            if !force_steal {
                return Err(conflicting);
            }
            self.slot_mut(conflicting).retain(|s| s != &canonical);
        }

        let slots = self.slot_mut(action);
        if let Some(idx) = replace_index
            && idx < slots.len()
        {
            slots[idx].clone_from(&canonical);
            let mut i = 0;
            while i < slots.len() {
                if i != idx && slots[i] == canonical {
                    slots.remove(i);
                } else {
                    i += 1;
                }
            }
        } else if !slots.contains(&canonical) {
            slots.push(canonical);
        }
        Ok(())
    }

    pub fn remove_shortcut_at(&mut self, action: ShortcutAction, index: usize) -> bool {
        let slots = self.slot_mut(action);
        if index < slots.len() {
            slots.remove(index);
            true
        } else {
            false
        }
    }

    #[must_use]
    pub fn find_reset_conflict(&self, action: ShortcutAction) -> Option<(String, ShortcutAction)> {
        for &default_sc in action.default_shortcuts() {
            if let Some(other) = self.find_conflict(action, default_sc) {
                return Some((default_sc.to_string(), other));
            }
        }
        None
    }

    /// Restores `action` to its default shortcuts.
    ///
    /// # Errors
    ///
    /// Returns `Err((shortcut, conflicting))` when one of `action`'s default shortcuts is
    /// currently bound to another [`ShortcutAction`] and `force_steal` is `false`.
    pub fn reset_action(
        &mut self,
        action: ShortcutAction,
        force_steal: bool,
    ) -> Result<(), (String, ShortcutAction)> {
        if !force_steal && let Some(conflict) = self.find_reset_conflict(action) {
            return Err(conflict);
        }
        let defaults: Vec<String> = action
            .default_shortcuts()
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        for (_, slots) in &mut self.entries {
            slots.retain(|s| !defaults.contains(s));
        }
        *self.slot_mut(action) = defaults;
        Ok(())
    }

    pub fn reset_all(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_shortcuts_across_separators_modifier_order_and_russian_layout() {
        assert_eq!(normalize_shortcut("Ctrl+B").as_deref(), Some("ctrl+b"));
        assert_eq!(normalize_shortcut("Ctrl-B").as_deref(), Some("ctrl+b"));
        assert_eq!(
            normalize_shortcut("Ctrl-Shift-B").as_deref(),
            Some("ctrl+shift+b")
        );
        assert_eq!(
            normalize_shortcut("Shift+Ctrl+b").as_deref(),
            Some("ctrl+shift+b")
        );
        assert_eq!(normalize_shortcut("Ctrl+И").as_deref(), Some("ctrl+b"));
        assert_eq!(
            normalize_shortcut("Ctrl+Shift+И").as_deref(),
            Some("ctrl+shift+b")
        );
        assert_eq!(
            normalize_shortcut("Ctrl+Shift+В").as_deref(),
            Some("ctrl+shift+d")
        );
        assert_eq!(normalize_shortcut("Ctrl+-").as_deref(), Some("ctrl+-"));
        assert_eq!(
            format_shortcut(true, false, false, "И").as_deref(),
            Some("ctrl+b")
        );
        assert_eq!(
            format_shortcut(true, true, false, "и").as_deref(),
            Some("ctrl+shift+b")
        );
        assert_eq!(format_shortcut(false, false, false, "b"), None);
        assert_eq!(
            format_shortcut(false, false, false, "f9").as_deref(),
            Some("f9")
        );
    }

    #[test]
    fn browser_shortcut_parser_and_display_formatter_handle_punctuation_cyrillic_and_reject_typing_keys()
     {
        assert_eq!(parse_browser_shortcut("t"), None);
        assert_eq!(parse_browser_shortcut("Shift+T"), None);
        assert_eq!(parse_browser_shortcut("Space"), None);

        assert_eq!(parse_browser_shortcut("Ctrl+Ц"), Some("ctrl+w".to_string()));
        assert_eq!(parse_browser_shortcut("Ctrl+,"), Some("ctrl+,".to_string()));
        assert_eq!(parse_browser_shortcut("F5"), Some("f5".to_string()));
        assert_eq!(
            parse_browser_shortcut("Shift+F5"),
            Some("shift+f5".to_string())
        );
        assert_eq!(
            parse_browser_shortcut("ctrl+shift+tab"),
            Some("ctrl+shift+tab".to_string())
        );

        assert_eq!(
            format_shortcut_display("ctrl+shift+tab").as_deref(),
            Some("Ctrl+Shift+Tab")
        );
        assert_eq!(
            format_shortcut_display("alt+left").as_deref(),
            Some("Alt+Left")
        );
        assert_eq!(format_shortcut_display("ctrl+,").as_deref(), Some("Ctrl+,"));
        assert_eq!(format_shortcut_display("f11").as_deref(), Some("F11"));
        assert_eq!(
            format_shortcut_display("ctrl+pagedown").as_deref(),
            Some("Ctrl+PageDown")
        );
    }

    #[test]
    fn tab_movement_and_context_actions_expose_expected_defaults_keys_and_interception() {
        let cases: &[(ShortcutAction, &str, &[&str])] = &[
            (ShortcutAction::NewTabLeft, "new_tab_left", &[]),
            (ShortcutAction::NewTabRight, "new_tab_right", &[]),
            (
                ShortcutAction::MoveTabLeft,
                "move_tab_left",
                &["ctrl+shift+pageup"],
            ),
            (
                ShortcutAction::MoveTabRight,
                "move_tab_right",
                &["ctrl+shift+pagedown"],
            ),
            (
                ShortcutAction::MoveTabToBeginning,
                "move_tab_to_beginning",
                &[],
            ),
            (ShortcutAction::MoveTabToEnd, "move_tab_to_end", &[]),
            (
                ShortcutAction::MoveTabToNewWindow,
                "move_tab_to_new_window",
                &[],
            ),
            (
                ShortcutAction::CopyTabAddress,
                "copy_tab_address",
                &["ctrl+shift+c"],
            ),
        ];
        for &(action, key, expected_defaults) in cases {
            assert_eq!(action.config_key(), key);
            assert_eq!(action.default_shortcuts(), expected_defaults);
            assert_eq!(action.group(), ShortcutGroup::Tabs);
            assert!(action.intercept_in_web_pages());
        }

        let defaults = ShortcutBindings::default();
        assert_eq!(
            defaults.action_for_shortcut("Ctrl+Shift+PageUp"),
            Some(ShortcutAction::MoveTabLeft)
        );
        assert_eq!(
            defaults.action_for_shortcut("Ctrl+Shift+PageDown"),
            Some(ShortcutAction::MoveTabRight)
        );
        assert_eq!(
            defaults.action_for_shortcut("Ctrl-Shift-C"),
            Some(ShortcutAction::CopyTabAddress)
        );
        assert_eq!(
            defaults.action_for_shortcut("Ctrl+Shift+С"),
            Some(ShortcutAction::CopyTabAddress)
        );
        assert_eq!(
            defaults
                .primary_display(ShortcutAction::MoveTabLeft)
                .as_deref(),
            Some("Ctrl+Shift+PageUp")
        );
        assert_eq!(
            defaults
                .primary_display(ShortcutAction::MoveTabRight)
                .as_deref(),
            Some("Ctrl+Shift+PageDown")
        );
        assert_eq!(
            defaults
                .primary_display(ShortcutAction::CopyTabAddress)
                .as_deref(),
            Some("Ctrl+Shift+C")
        );
    }

    #[test]
    fn zoom_shortcuts_normalize_plus_equals_minus_zero_and_split_lists_cleanly() {
        let defaults = ShortcutBindings::default();
        assert_eq!(
            defaults.action_for_shortcut("Ctrl++"),
            Some(ShortcutAction::ZoomIn)
        );
        assert_eq!(
            defaults.action_for_shortcut("Ctrl+="),
            Some(ShortcutAction::ZoomIn)
        );
        assert_eq!(
            defaults.action_for_shortcut("Ctrl+Shift+="),
            Some(ShortcutAction::ZoomIn)
        );
        assert_eq!(
            format_shortcut(true, true, false, "=").as_deref(),
            Some("ctrl++")
        );
        assert_eq!(
            defaults.action_for_shortcut("Ctrl+-"),
            Some(ShortcutAction::ZoomOut)
        );
        assert_eq!(
            defaults.action_for_shortcut("Ctrl+0"),
            Some(ShortcutAction::ResetZoom)
        );
        assert_eq!(
            split_shortcut_list("ctrl++, ctrl+="),
            vec!["ctrl++", "ctrl+="]
        );
        assert_eq!(
            split_shortcut_list("ctrl+-, ctrl+0"),
            vec!["ctrl+-", "ctrl+0"]
        );
        assert_eq!(split_shortcut_list("ctrl+,, f10"), vec!["ctrl+,", "f10"]);
    }

    #[test]
    fn side_panel_toggle_shortcuts_have_expected_defaults_and_shifted_slash_normalization() {
        let defaults = ShortcutBindings::default();
        assert_eq!(
            ShortcutAction::ToggleSidePanels.default_shortcuts(),
            &["ctrl+alt+z", "ctrl+shift+/"]
        );
        assert_eq!(
            ShortcutAction::ToggleLeftSidePanel.default_shortcuts(),
            &[] as &[&str]
        );
        assert_eq!(
            ShortcutAction::ToggleRightSidePanel.default_shortcuts(),
            &[] as &[&str]
        );
        assert_eq!(
            ShortcutAction::ToggleSidePanels.group(),
            ShortcutGroup::Window
        );
        assert_eq!(
            defaults.action_for_shortcut("Ctrl+Alt+Z"),
            Some(ShortcutAction::ToggleSidePanels)
        );
        assert_eq!(
            defaults.action_for_shortcut("Ctrl+Alt+Я"),
            Some(ShortcutAction::ToggleSidePanels)
        );
        assert_eq!(
            defaults.action_for_shortcut("Ctrl+Shift+/"),
            Some(ShortcutAction::ToggleSidePanels)
        );
        assert_eq!(
            defaults.action_for_shortcut("Ctrl+Shift+?"),
            Some(ShortcutAction::ToggleSidePanels)
        );
        assert_eq!(
            format_shortcut(true, true, false, "?").as_deref(),
            Some("ctrl+shift+/")
        );
        assert_eq!(
            format_shortcut_display("ctrl+shift+/").as_deref(),
            Some("Ctrl+Shift+/")
        );
    }

    #[test]
    fn find_in_page_shortcuts_have_expected_defaults_keys_and_interception() {
        let defaults = ShortcutBindings::default();
        assert_eq!(ShortcutAction::FindInPage.config_key(), "find_in_page");
        assert_eq!(ShortcutAction::FindNext.config_key(), "find_next");
        assert_eq!(ShortcutAction::FindPrevious.config_key(), "find_previous");
        assert_eq!(ShortcutAction::FindInPage.group(), ShortcutGroup::Pages);
        assert_eq!(ShortcutAction::FindNext.group(), ShortcutGroup::Pages);
        assert_eq!(ShortcutAction::FindPrevious.group(), ShortcutGroup::Pages);
        assert!(ShortcutAction::FindInPage.intercept_in_web_pages());
        assert!(ShortcutAction::FindNext.intercept_in_web_pages());
        assert!(ShortcutAction::FindPrevious.intercept_in_web_pages());

        assert_eq!(
            defaults.action_for_shortcut("Ctrl+F"),
            Some(ShortcutAction::FindInPage)
        );
        assert_eq!(
            defaults.action_for_shortcut("Ctrl+А"),
            Some(ShortcutAction::FindInPage)
        );
        assert_eq!(
            defaults.action_for_shortcut("F3"),
            Some(ShortcutAction::FindNext)
        );
        assert_eq!(
            defaults.action_for_shortcut("Ctrl+G"),
            Some(ShortcutAction::FindNext)
        );
        assert_eq!(
            defaults.action_for_shortcut("Ctrl+П"),
            Some(ShortcutAction::FindNext)
        );
        assert_eq!(
            defaults.action_for_shortcut("Shift+F3"),
            Some(ShortcutAction::FindPrevious)
        );
        assert_eq!(
            defaults.action_for_shortcut("Ctrl+Shift+G"),
            Some(ShortcutAction::FindPrevious)
        );
        let intercepted = defaults.all_intercepted_canonical_shortcuts();
        for sc in ["ctrl+f", "f3", "ctrl+g", "shift+f3", "ctrl+shift+g"] {
            assert!(
                intercepted.iter().any(|s| s == sc),
                "expected {sc} to be intercepted on web pages"
            );
        }
    }

    #[test]
    fn bookmarks_bar_shortcut_defaults_and_normalization() {
        let defaults = ShortcutBindings::default();
        assert_eq!(
            ShortcutAction::ToggleBookmarksBar.config_key(),
            "toggle_bookmarks_bar"
        );
        assert_eq!(
            ShortcutAction::ToggleBookmarksBar.default_shortcuts(),
            &["ctrl+shift+b"]
        );
        assert_eq!(
            ShortcutAction::ToggleBookmarksBar.group(),
            ShortcutGroup::Window
        );
        assert!(ShortcutAction::ToggleBookmarksBar.intercept_in_web_pages());
        assert_eq!(
            defaults.action_for_shortcut("Ctrl+Shift+B"),
            Some(ShortcutAction::ToggleBookmarksBar)
        );
        assert_eq!(
            defaults.action_for_shortcut("Ctrl+Shift+И"),
            Some(ShortcutAction::ToggleBookmarksBar)
        );
    }
}
