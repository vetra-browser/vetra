use crate::i18n::Language;
use crate::url::strip_view_source_prefix;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PageSaveFormat {
    Mhtml,
    HtmlOnly,
    Pdf,
}

impl PageSaveFormat {
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Mhtml => "mhtml",
            Self::HtmlOnly => "html",
            Self::Pdf => "pdf",
        }
    }

    /// Maps 1-based OS file-dialog filter indices (`1 = MHTML`, `2 = HTML`, `3 = PDF`).
    pub const fn from_filter_index(index: u32) -> Self {
        match index {
            2 => Self::HtmlOnly,
            3 => Self::Pdf,
            _ => Self::Mhtml,
        }
    }

    pub fn matches_extension(self, ext: &str) -> bool {
        match self {
            Self::Mhtml => ext.eq_ignore_ascii_case("mhtml") || ext.eq_ignore_ascii_case("mht"),
            Self::HtmlOnly => ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm"),
            Self::Pdf => ext.eq_ignore_ascii_case("pdf"),
        }
    }

    pub fn ensure_path_extension(self, path: &Path) -> PathBuf {
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| self.matches_extension(ext))
        {
            return path.to_path_buf();
        }
        let mut raw = path.as_os_str().to_os_string();
        raw.push(".");
        raw.push(self.extension());
        PathBuf::from(raw)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PageContextMediaKind {
    #[default]
    None,
    Image,
    Video,
    Audio,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PageContextMediaFlags {
    pub in_error: bool,
    pub paused: bool,
    pub muted: bool,
    pub looping: bool,
    pub can_save: bool,
    pub has_audio: bool,
    pub can_toggle_controls: bool,
    pub controls_visible: bool,
    pub can_picture_in_picture: bool,
    pub in_picture_in_picture: bool,
    pub can_loop: bool,
    pub can_copy_video_frame: bool,
    pub can_save_video_frame: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PageContextEditFlags {
    pub can_undo: bool,
    pub can_redo: bool,
    pub can_cut: bool,
    pub can_copy: bool,
    pub can_paste: bool,
    pub can_paste_plain: bool,
    pub can_delete: bool,
    pub can_select_all: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageContextMenuRequest {
    pub menu_id: u64,
    pub x_dip: i32,
    pub y_dip: i32,
    pub page_url: String,
    pub frame_url: String,
    pub is_subframe: bool,
    pub link_url: String,
    pub link_text: String,
    pub source_url: String,
    pub has_image_contents: bool,
    pub media_kind: PageContextMediaKind,
    pub media_flags: PageContextMediaFlags,
    pub selection_text: String,
    pub can_copy_link_to_text: bool,
    pub is_editable: bool,
    pub edit_flags: PageContextEditFlags,
    pub misspelled_word: String,
    pub dictionary_suggestions: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageContextTabSnapshot {
    pub is_loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub is_anonymous: bool,
    pub tab_url: String,
    pub search_engine: crate::SearchEngineEntry,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PageMenuSubmenuKind {
    OpenLink,
    ThisFrame,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageMenuAction {
    GoBack,
    GoForward,
    Reload,
    Stop,
    SavePageAs,
    Print,
    CopyPageUrl,
    ViewPageSource,
    InspectElement,
    OpenLinkNewTab,
    OpenLinkBackgroundTab,
    OpenLinkNewWindow,
    OpenLinkAnonymousWindow,
    CopyLinkUrl,
    CopyLinkText,
    SaveLinkAs,
    ReplaceMisspelling(usize),
    AddToDictionary,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    PastePlain,
    Delete,
    SelectAll,
    CopyLinkToText,
    SearchSelectionInNewTab,
    OpenSelectionUrlInNewTab,
    OpenImageInNewTab,
    SaveImageAs,
    CopyImage,
    CopyImageUrl,
    MediaTogglePlay,
    MediaToggleMute,
    MediaToggleLoop,
    MediaToggleControls,
    MediaTogglePictureInPicture,
    CopyVideoFrame,
    SaveVideoFrameAs,
    OpenMediaInNewTab,
    SaveMediaAs,
    CopyMediaUrl,
    ReloadFrame,
    OpenFrameInNewTab,
    CopyFrameUrl,
    ViewFrameSource,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageMenuShortcutHints {
    pub back: Option<String>,
    pub forward: Option<String>,
    pub reload: Option<String>,
    pub save_as: Option<String>,
    pub print: Option<String>,
    pub view_source: Option<String>,
    pub inspect: Option<String>,
    pub undo: Option<String>,
    pub redo: Option<String>,
    pub cut: Option<String>,
    pub copy: Option<String>,
    pub paste: Option<String>,
    pub paste_plain: Option<String>,
    pub select_all: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageMenuRowKind {
    Action(PageMenuAction),
    Submenu {
        kind: PageMenuSubmenuKind,
        items: Vec<PageMenuRowSpec>,
    },
    LabelOnly,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageMenuRowSpec {
    pub id: String,
    pub label: String,
    pub hint: Option<String>,
    pub enabled: bool,
    pub checked: Option<bool>,
    pub kind: PageMenuRowKind,
}

impl PageMenuRowSpec {
    fn action(
        id: impl Into<String>,
        label: impl Into<String>,
        hint: Option<String>,
        enabled: bool,
        action: PageMenuAction,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            hint,
            enabled,
            checked: None,
            kind: PageMenuRowKind::Action(action),
        }
    }

    fn check_action(
        id: impl Into<String>,
        label: impl Into<String>,
        enabled: bool,
        checked: bool,
        action: PageMenuAction,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            hint: None,
            enabled,
            checked: Some(checked),
            kind: PageMenuRowKind::Action(action),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageMenuEntrySpec {
    Item(PageMenuRowSpec),
    Divider,
}

pub fn is_safe_openable_link_url(url: &str) -> bool {
    let trimmed = url.trim();
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return false;
    };
    !rest.trim().is_empty()
        && (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
}

pub fn is_safe_openable_media_url(url: &str) -> bool {
    if is_safe_openable_link_url(url) {
        return true;
    }
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("data:image/")
        || lower.starts_with("data:video/")
        || lower.starts_with("data:audio/")
}

pub fn truncate_menu_quote(text: &str, max_chars: usize) -> String {
    let collapsed: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let limit = max_chars.max(4);
    let mut chars = collapsed.chars();
    let prefix: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() {
        format!("{}…", prefix.trim_end())
    } else {
        prefix
    }
}

pub fn extract_plain_text_url(selection: &str) -> Option<String> {
    let trimmed = selection
        .trim()
        .trim_matches(|c: char| matches!(c, '"' | '\'' | '«' | '»' | '<' | '>' | '(' | ')'));
    if trimmed.is_empty() || trimmed.len() > 2048 || trimmed.chars().any(char::is_whitespace) {
        return None;
    }
    if let Some((scheme, rest)) = trimmed.split_once("://") {
        if (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
            && !rest.is_empty()
            && rest.contains('.')
        {
            return Some(trimmed.to_string());
        }
        return None;
    }
    if trimmed.contains(':') {
        return None;
    }
    let host_end = trimmed.find(['/', '?', '#']).unwrap_or(trimmed.len());
    let host = &trimmed[..host_end];
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2
        || labels.iter().any(|l| {
            l.is_empty()
                || l.starts_with('-')
                || l.ends_with('-')
                || !l.chars().all(|c| c.is_alphanumeric() || c == '-')
        })
    {
        return None;
    }
    let tld = labels.last().copied().unwrap_or_default();
    if tld.chars().count() < 2 || !tld.chars().all(char::is_alphabetic) {
        return None;
    }
    Some(format!("https://{trimmed}"))
}

fn is_windows_reserved_device_stem(stem: &str) -> bool {
    let base = stem
        .split('.')
        .next()
        .unwrap_or(stem)
        .trim()
        .to_ascii_uppercase();
    matches!(
        base.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

fn clean_filename_token(raw: &str) -> String {
    let leaf = raw
        .rsplit(['/', '\\'])
        .find(|seg| !seg.trim().is_empty())
        .unwrap_or(raw);
    let mapped: String = leaf
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            other => other,
        })
        .collect();
    mapped
        .trim_matches(char::is_whitespace)
        .trim_end_matches(['.', ' '])
        .trim_start_matches(' ')
        .to_string()
}

fn clean_page_title_stem(raw: &str) -> String {
    let mapped: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            other => other,
        })
        .collect();
    mapped
        .trim_matches(char::is_whitespace)
        .trim_end_matches(['.', ' '])
        .trim_start_matches(' ')
        .to_string()
}

pub fn sanitize_download_filename(
    raw: &str,
    fallback_stem: &str,
    forced_ext: Option<&str>,
) -> String {
    sanitize_filename_inner(raw, fallback_stem, forced_ext, false)
}

fn sanitize_filename_inner(
    raw: &str,
    fallback_stem: &str,
    forced_ext: Option<&str>,
    preserve_slashes_as_underscores: bool,
) -> String {
    let mut cleaned = if preserve_slashes_as_underscores {
        clean_page_title_stem(raw)
    } else {
        clean_filename_token(raw)
    };
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        let fb = clean_page_title_stem(fallback_stem);
        cleaned = if fb.is_empty() || fb == "." || fb == ".." {
            "download".to_string()
        } else {
            fb
        };
    }

    let (mut stem, ext) = if let Some(fext) = forced_ext {
        let clean_ext = fext.trim_start_matches('.');
        let suffix = format!(".{clean_ext}");
        let stripped = if let Some(prefix_len) = cleaned.len().checked_sub(suffix.len())
            && prefix_len > 0
            && cleaned.is_char_boundary(prefix_len)
            && cleaned[prefix_len..].eq_ignore_ascii_case(&suffix)
        {
            cleaned[..prefix_len].to_string()
        } else {
            cleaned
        };
        (
            stripped,
            (!clean_ext.is_empty()).then(|| clean_ext.to_string()),
        )
    } else if let Some((left, right)) = cleaned.rsplit_once('.')
        && !left.trim_matches('.').is_empty()
        && !right.is_empty()
        && right.len() <= 16
        && right
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
    {
        (left.to_string(), Some(right.to_string()))
    } else {
        (cleaned, None)
    };

    stem = stem.chars().take(120).collect::<String>();
    stem = stem.trim_end_matches(['.', ' ']).to_string();
    if stem.is_empty() {
        stem = "download".to_string();
    }
    if is_windows_reserved_device_stem(&stem) {
        stem.insert(0, '_');
    }

    match ext {
        Some(e) if !e.is_empty() => format!("{stem}.{e}"),
        _ => stem,
    }
}

fn extract_url_host_stem(url: &str) -> String {
    let trimmed = url.trim();
    let inner = strip_view_source_prefix(trimmed)
        .map(str::trim)
        .unwrap_or(trimmed);
    let Some((_, rest)) = inner.split_once("://") else {
        return "page".to_string();
    };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, hp)| hp);
    let host = match host_port.rsplit_once(':') {
        Some((h, p)) if !h.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => h,
        _ => host_port,
    };
    let clean = clean_page_title_stem(host);
    if clean.is_empty() {
        "page".to_string()
    } else {
        clean
    }
}

pub fn suggest_page_save_filename(title: &str, url: &str, format: PageSaveFormat) -> String {
    let fallback = extract_url_host_stem(url);
    let source = if title.trim().is_empty() {
        fallback.as_str()
    } else {
        title.trim()
    };
    sanitize_filename_inner(source, &fallback, Some(format.extension()), true)
}

fn parse_json_hex4(bytes: &[u8], pos: usize) -> Option<u16> {
    let slice = bytes.get(pos..pos + 4)?;
    let s = std::str::from_utf8(slice).ok()?;
    u16::from_str_radix(s, 16).ok()
}

fn parse_json_string_at(src: &str, start_quote: usize) -> Option<(String, usize)> {
    let bytes = src.as_bytes();
    if bytes.get(start_quote).copied() != Some(b'"') {
        return None;
    }
    let mut out = String::new();
    let mut i = start_quote + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => return Some((out, i + 1)),
            b'\\' => {
                i += 1;
                let esc = *bytes.get(i)?;
                i += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let code = parse_json_hex4(bytes, i)?;
                        i += 4;
                        if (0xD800..=0xDBFF).contains(&code) {
                            if bytes.get(i..i + 2) == Some(b"\\u")
                                && let Some(low) = parse_json_hex4(bytes, i + 2)
                                && (0xDC00..=0xDFFF).contains(&low)
                            {
                                i += 6;
                                let combined = 0x1_0000
                                    + (((u32::from(code) - 0xD800) << 10)
                                        | (u32::from(low) - 0xDC00));
                                out.push(char::from_u32(combined)?);
                            } else {
                                out.push(char::REPLACEMENT_CHARACTER);
                            }
                        } else {
                            out.push(
                                char::from_u32(u32::from(code))
                                    .unwrap_or(char::REPLACEMENT_CHARACTER),
                            );
                        }
                    }
                    _ => return None,
                }
            }
            _ => {
                let ch = src[i..].chars().next()?;
                out.push(ch);
                i += ch.len_utf8();
            }
        }
    }
    None
}

/// Extracts the `"data"` string field from a Chromium DevTools Protocol `Page.captureSnapshot`
/// JSON result object (`{"data":"From: <Saved by Blink>\r\n..."}`).
pub fn extract_cdp_snapshot_data(json_bytes: &[u8]) -> Option<String> {
    let src = std::str::from_utf8(json_bytes).ok()?;
    let bytes = src.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if bytes.get(i).copied() != Some(b'{') {
        return None;
    }
    i += 1;
    loop {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b',') {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] == b'}' {
            return None;
        }
        let (key, next_i) = parse_json_string_at(src, i)?;
        i = next_i;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if bytes.get(i).copied() != Some(b':') {
            return None;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if key == "data" {
            let (val, _) = parse_json_string_at(src, i)?;
            return Some(val);
        }
        // Skip non-"data" JSON value (string, primitive, or nested container).
        match *bytes.get(i)? {
            b'"' => {
                let (_, after_str) = parse_json_string_at(src, i)?;
                i = after_str;
            }
            b'{' | b'[' => {
                let mut depth = 0usize;
                while i < bytes.len() {
                    match bytes[i] {
                        b'"' => {
                            let (_, after_str) = parse_json_string_at(src, i)?;
                            i = after_str;
                            continue;
                        }
                        b'{' | b'[' => depth += 1,
                        b'}' | b']' => {
                            depth = depth.saturating_sub(1);
                            if depth == 0 {
                                i += 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                    i += 1;
                }
            }
            _ => {
                while i < bytes.len() && !matches!(bytes[i], b',' | b'}') {
                    i += 1;
                }
            }
        }
    }
}

fn push_section_divider(entries: &mut Vec<PageMenuEntrySpec>) {
    if !entries.is_empty() && !matches!(entries.last(), Some(PageMenuEntrySpec::Divider)) {
        entries.push(PageMenuEntrySpec::Divider);
    }
}

pub fn resolve_effective_page_url(req_page_url: &str, tab_url: &str) -> String {
    let req_u = req_page_url.trim();
    let tab_u = tab_url.trim();
    if strip_view_source_prefix(tab_u).is_some() && strip_view_source_prefix(req_u).is_none() {
        if !req_u.is_empty() {
            return format!("view-source:{req_u}");
        }
        return tab_u.to_string();
    }
    if !req_u.is_empty() {
        req_u.to_string()
    } else {
        tab_u.to_string()
    }
}

pub fn build_page_context_menu(
    req: &PageContextMenuRequest,
    tab: &PageContextTabSnapshot,
    language: Language,
    hints: &PageMenuShortcutHints,
) -> Vec<PageMenuEntrySpec> {
    let s = language.strings();
    let mut entries: Vec<PageMenuEntrySpec> = Vec::with_capacity(16);

    let effective_page_url_owned = resolve_effective_page_url(&req.page_url, &tab.tab_url);
    let effective_page_url = effective_page_url_owned.as_str();
    let has_selection = !req.selection_text.trim().is_empty();

    if req.is_editable {
        let misspelled = req.misspelled_word.trim();
        if !misspelled.is_empty() {
            if req.dictionary_suggestions.is_empty() {
                entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec {
                    id: "page-ctx-spell-empty".to_string(),
                    label: s.page_menu_no_spelling_suggestions.to_string(),
                    hint: None,
                    enabled: false,
                    checked: None,
                    kind: PageMenuRowKind::LabelOnly,
                }));
            } else {
                for (idx, word) in req.dictionary_suggestions.iter().take(5).enumerate() {
                    entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
                        format!("page-ctx-spell-{idx}"),
                        word.clone(),
                        None,
                        true,
                        PageMenuAction::ReplaceMisspelling(idx),
                    )));
                }
            }
            entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
                "page-ctx-spell-add",
                s.page_menu_add_to_dictionary,
                None,
                true,
                PageMenuAction::AddToDictionary,
            )));
            push_section_divider(&mut entries);
        }

        entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
            "page-ctx-undo",
            s.page_menu_undo,
            hints.undo.clone(),
            req.edit_flags.can_undo,
            PageMenuAction::Undo,
        )));
        entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
            "page-ctx-redo",
            s.page_menu_redo,
            hints.redo.clone(),
            req.edit_flags.can_redo,
            PageMenuAction::Redo,
        )));
        push_section_divider(&mut entries);

        entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
            "page-ctx-cut",
            s.page_menu_cut,
            hints.cut.clone(),
            req.edit_flags.can_cut,
            PageMenuAction::Cut,
        )));
        entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
            "page-ctx-copy",
            s.page_menu_copy,
            hints.copy.clone(),
            req.edit_flags.can_copy || has_selection,
            PageMenuAction::Copy,
        )));
        entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
            "page-ctx-paste",
            s.page_menu_paste,
            hints.paste.clone(),
            req.edit_flags.can_paste,
            PageMenuAction::Paste,
        )));
        entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
            "page-ctx-paste-plain",
            s.page_menu_paste_plain,
            hints.paste_plain.clone(),
            req.edit_flags.can_paste_plain || req.edit_flags.can_paste,
            PageMenuAction::PastePlain,
        )));
        entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
            "page-ctx-delete",
            s.page_menu_delete,
            None,
            req.edit_flags.can_delete || has_selection,
            PageMenuAction::Delete,
        )));
        push_section_divider(&mut entries);

        entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
            "page-ctx-select-all",
            s.page_menu_select_all,
            hints.select_all.clone(),
            req.edit_flags.can_select_all,
            PageMenuAction::SelectAll,
        )));

        if has_selection {
            push_section_divider(&mut entries);
            if let Some(sel_url) = extract_plain_text_url(&req.selection_text) {
                let snippet = truncate_menu_quote(&sel_url, 32);
                entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
                    "page-ctx-selection-goto",
                    language.format_page_menu_go_to_url(&snippet),
                    None,
                    true,
                    PageMenuAction::OpenSelectionUrlInNewTab,
                )));
            }
            let snippet = truncate_menu_quote(&req.selection_text, 28);
            entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
                "page-ctx-selection-search",
                language.format_page_menu_search_web_entry(&tab.search_engine, &snippet),
                None,
                true,
                PageMenuAction::SearchSelectionInNewTab,
            )));
        }

        push_section_divider(&mut entries);
        entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
            "page-ctx-inspect",
            s.page_menu_inspect,
            hints.inspect.clone(),
            true,
            PageMenuAction::InspectElement,
        )));
        return entries;
    }

    let has_link = !req.link_url.trim().is_empty();
    let has_image = req.media_kind == PageContextMediaKind::Image;
    let has_av = matches!(
        req.media_kind,
        PageContextMediaKind::Video | PageContextMediaKind::Audio
    );

    // 1. Link section
    if has_link {
        let can_open_link = is_safe_openable_link_url(&req.link_url);
        let mut sub_items = vec![
            PageMenuRowSpec::action(
                "page-ctx-open-link-new-tab",
                s.page_menu_open_link_new_tab,
                None,
                can_open_link,
                PageMenuAction::OpenLinkNewTab,
            ),
            PageMenuRowSpec::action(
                "page-ctx-open-link-bg-tab",
                s.page_menu_open_link_bg_tab,
                None,
                can_open_link,
                PageMenuAction::OpenLinkBackgroundTab,
            ),
        ];
        if !tab.is_anonymous {
            sub_items.push(PageMenuRowSpec::action(
                "page-ctx-open-link-new-window",
                s.page_menu_open_link_new_window,
                None,
                can_open_link,
                PageMenuAction::OpenLinkNewWindow,
            ));
        }
        sub_items.push(PageMenuRowSpec::action(
            "page-ctx-open-link-anon-window",
            s.page_menu_open_link_anon_window,
            None,
            can_open_link,
            PageMenuAction::OpenLinkAnonymousWindow,
        ));

        entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec {
            id: "page-ctx-open-link".to_string(),
            label: s.page_menu_open_link.to_string(),
            hint: None,
            enabled: can_open_link,
            checked: None,
            kind: PageMenuRowKind::Submenu {
                kind: PageMenuSubmenuKind::OpenLink,
                items: sub_items,
            },
        }));
        entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
            "page-ctx-copy-link-url",
            s.page_menu_copy_link_url,
            None,
            true,
            PageMenuAction::CopyLinkUrl,
        )));
        if !req.link_text.trim().is_empty() {
            entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
                "page-ctx-copy-link-text",
                s.page_menu_copy_link_text,
                None,
                true,
                PageMenuAction::CopyLinkText,
            )));
        }
        entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
            "page-ctx-save-link-as",
            s.page_menu_save_link_as,
            None,
            can_open_link,
            PageMenuAction::SaveLinkAs,
        )));
    }

    // 2. Selected text section
    if has_selection {
        push_section_divider(&mut entries);
        entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
            "page-ctx-copy",
            s.page_menu_copy,
            hints.copy.clone(),
            true,
            PageMenuAction::Copy,
        )));
        if req.can_copy_link_to_text {
            entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
                "page-ctx-copy-link-to-text",
                s.page_menu_copy_link_to_text,
                None,
                true,
                PageMenuAction::CopyLinkToText,
            )));
        }
        if let Some(sel_url) = extract_plain_text_url(&req.selection_text) {
            let snippet = truncate_menu_quote(&sel_url, 32);
            entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
                "page-ctx-selection-goto",
                language.format_page_menu_go_to_url(&snippet),
                None,
                true,
                PageMenuAction::OpenSelectionUrlInNewTab,
            )));
        }
        let snippet = truncate_menu_quote(&req.selection_text, 28);
        entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
            "page-ctx-selection-search",
            language.format_page_menu_search_web_entry(&tab.search_engine, &snippet),
            None,
            true,
            PageMenuAction::SearchSelectionInNewTab,
        )));
    }

    // 3. Image section
    if has_image {
        push_section_divider(&mut entries);
        let has_src = !req.source_url.trim().is_empty();
        let can_open_img = is_safe_openable_media_url(&req.source_url);
        entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
            "page-ctx-open-image-new-tab",
            s.page_menu_open_image_new_tab,
            None,
            can_open_img,
            PageMenuAction::OpenImageInNewTab,
        )));
        entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
            "page-ctx-copy-image",
            s.page_menu_copy_image,
            None,
            req.has_image_contents,
            PageMenuAction::CopyImage,
        )));
        entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
            "page-ctx-copy-image-url",
            s.page_menu_copy_image_url,
            None,
            has_src,
            PageMenuAction::CopyImageUrl,
        )));
        entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
            "page-ctx-save-image-as",
            s.page_menu_save_image_as,
            None,
            req.has_image_contents || can_open_img,
            PageMenuAction::SaveImageAs,
        )));
    }

    // 4. Video & Audio section
    if has_av {
        push_section_divider(&mut entries);
        let mf = req.media_flags;
        let is_video = req.media_kind == PageContextMediaKind::Video;
        let play_label = if mf.paused {
            s.page_menu_media_play
        } else {
            s.page_menu_media_pause
        };
        entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
            "page-ctx-media-play",
            play_label,
            None,
            !mf.in_error,
            PageMenuAction::MediaTogglePlay,
        )));
        let mute_label = if mf.muted {
            s.page_menu_media_unmute
        } else {
            s.page_menu_media_mute
        };
        entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
            "page-ctx-media-mute",
            mute_label,
            None,
            !mf.in_error && (mf.has_audio || mf.muted),
            PageMenuAction::MediaToggleMute,
        )));
        entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::check_action(
            "page-ctx-media-loop",
            s.page_menu_media_loop,
            !mf.in_error && mf.can_loop,
            mf.looping,
            PageMenuAction::MediaToggleLoop,
        )));
        entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::check_action(
            "page-ctx-media-controls",
            s.page_menu_media_controls,
            !mf.in_error && mf.can_toggle_controls,
            mf.controls_visible,
            PageMenuAction::MediaToggleControls,
        )));
        if is_video {
            entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::check_action(
                "page-ctx-media-pip",
                s.page_menu_media_pip,
                !mf.in_error && (mf.can_picture_in_picture || mf.in_picture_in_picture),
                mf.in_picture_in_picture,
                PageMenuAction::MediaTogglePictureInPicture,
            )));
            push_section_divider(&mut entries);
            entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
                "page-ctx-copy-video-frame",
                s.page_menu_copy_video_frame,
                None,
                !mf.in_error && mf.can_copy_video_frame,
                PageMenuAction::CopyVideoFrame,
            )));
            entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
                "page-ctx-save-video-frame-as",
                s.page_menu_save_video_frame_as,
                None,
                !mf.in_error && mf.can_save_video_frame,
                PageMenuAction::SaveVideoFrameAs,
            )));
        }

        let has_media_src =
            !req.source_url.trim().is_empty() && !req.source_url.trim_start().starts_with("blob:");
        let can_open_media = has_media_src && is_safe_openable_media_url(&req.source_url);
        if has_media_src || mf.can_save {
            push_section_divider(&mut entries);
            let (open_lbl, copy_lbl, save_lbl) = if is_video {
                (
                    s.page_menu_open_video_new_tab,
                    s.page_menu_copy_video_url,
                    s.page_menu_save_video_as,
                )
            } else {
                (
                    s.page_menu_open_audio_new_tab,
                    s.page_menu_copy_audio_url,
                    s.page_menu_save_audio_as,
                )
            };
            entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
                "page-ctx-open-media-new-tab",
                open_lbl,
                None,
                can_open_media,
                PageMenuAction::OpenMediaInNewTab,
            )));
            entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
                "page-ctx-copy-media-url",
                copy_lbl,
                None,
                has_media_src,
                PageMenuAction::CopyMediaUrl,
            )));
            entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
                "page-ctx-save-media-as",
                save_lbl,
                None,
                mf.can_save && can_open_media,
                PageMenuAction::SaveMediaAs,
            )));
        }
    }

    // 5. Page navigation & page-level tools (always kept below element-specific sections on
    //    non-editable content so users never have to hunt for blank background pixels).
    push_section_divider(&mut entries);
    entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
        "page-ctx-back",
        s.page_menu_back,
        hints.back.clone(),
        tab.can_go_back,
        PageMenuAction::GoBack,
    )));
    entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
        "page-ctx-forward",
        s.page_menu_forward,
        hints.forward.clone(),
        tab.can_go_forward,
        PageMenuAction::GoForward,
    )));
    if tab.is_loading {
        entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
            "page-ctx-stop",
            s.page_menu_stop,
            None,
            true,
            PageMenuAction::Stop,
        )));
    } else {
        entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
            "page-ctx-reload",
            s.page_menu_reload,
            hints.reload.clone(),
            true,
            PageMenuAction::Reload,
        )));
    }
    push_section_divider(&mut entries);

    let has_url = !effective_page_url.is_empty();
    entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
        "page-ctx-copy-page-url",
        s.page_menu_copy_page_url,
        None,
        has_url,
        PageMenuAction::CopyPageUrl,
    )));
    entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
        "page-ctx-save-as",
        s.page_menu_save_as,
        hints.save_as.clone(),
        has_url,
        PageMenuAction::SavePageAs,
    )));
    entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
        "page-ctx-print",
        s.page_menu_print,
        hints.print.clone(),
        true,
        PageMenuAction::Print,
    )));
    entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
        "page-ctx-select-all",
        s.page_menu_select_all,
        hints.select_all.clone(),
        req.edit_flags.can_select_all,
        PageMenuAction::SelectAll,
    )));

    // 6. Subframe ("This frame") submenu
    if req.is_subframe {
        push_section_divider(&mut entries);
        let can_open_frame = is_safe_openable_link_url(&req.frame_url);
        let can_view_frame_source =
            can_open_frame && strip_view_source_prefix(&req.frame_url).is_none();
        let frame_items = vec![
            PageMenuRowSpec::action(
                "page-ctx-frame-reload",
                s.page_menu_reload_frame,
                None,
                true,
                PageMenuAction::ReloadFrame,
            ),
            PageMenuRowSpec::action(
                "page-ctx-frame-open-new-tab",
                s.page_menu_open_frame_new_tab,
                None,
                can_open_frame,
                PageMenuAction::OpenFrameInNewTab,
            ),
            PageMenuRowSpec::action(
                "page-ctx-frame-copy-url",
                s.page_menu_copy_frame_url,
                None,
                can_open_frame,
                PageMenuAction::CopyFrameUrl,
            ),
            PageMenuRowSpec::action(
                "page-ctx-frame-view-source",
                s.page_menu_view_frame_source,
                None,
                can_view_frame_source,
                PageMenuAction::ViewFrameSource,
            ),
        ];
        entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec {
            id: "page-ctx-this-frame".to_string(),
            label: s.page_menu_this_frame.to_string(),
            hint: None,
            enabled: true,
            checked: None,
            kind: PageMenuRowKind::Submenu {
                kind: PageMenuSubmenuKind::ThisFrame,
                items: frame_items,
            },
        }));
    }

    // 7. Developer tools
    push_section_divider(&mut entries);
    let can_view_source = strip_view_source_prefix(effective_page_url).is_none()
        && is_safe_openable_link_url(effective_page_url);
    entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
        "page-ctx-view-source",
        s.page_menu_view_source,
        hints.view_source.clone(),
        can_view_source,
        PageMenuAction::ViewPageSource,
    )));
    entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
        "page-ctx-inspect",
        s.page_menu_inspect,
        hints.inspect.clone(),
        true,
        PageMenuAction::InspectElement,
    )));

    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect_actions(entries: &[PageMenuEntrySpec]) -> Vec<PageMenuAction> {
        let mut out = Vec::new();
        for entry in entries {
            if let PageMenuEntrySpec::Item(row) = entry
                && let PageMenuRowKind::Action(act) = row.kind
            {
                out.push(act);
            }
        }
        out
    }

    fn find_row<'a>(entries: &'a [PageMenuEntrySpec], id: &str) -> Option<&'a PageMenuRowSpec> {
        entries.iter().find_map(|entry| match entry {
            PageMenuEntrySpec::Item(row) if row.id == id => Some(row),
            _ => None,
        })
    }

    #[test]
    fn plain_page_menu_swaps_reload_and_stop_and_includes_save_print_and_frame_submenu() {
        let req = PageContextMenuRequest {
            menu_id: 1,
            page_url: "https://example.com/docs".to_string(),
            frame_url: "https://embed.example.com/widget".to_string(),
            is_subframe: true,
            edit_flags: PageContextEditFlags {
                can_select_all: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let idle_tab = PageContextTabSnapshot {
            is_loading: false,
            can_go_back: true,
            can_go_forward: false,
            is_anonymous: false,
            tab_url: "https://example.com/docs".to_string(),
            ..Default::default()
        };
        let hints = PageMenuShortcutHints::default();

        let entries_idle = build_page_context_menu(&req, &idle_tab, Language::Russian, &hints);
        let actions_idle = collect_actions(&entries_idle);
        assert!(actions_idle.contains(&PageMenuAction::GoBack));
        assert!(actions_idle.contains(&PageMenuAction::GoForward));
        assert!(actions_idle.contains(&PageMenuAction::Reload));
        assert!(!actions_idle.contains(&PageMenuAction::Stop));
        assert!(actions_idle.contains(&PageMenuAction::SavePageAs));
        assert!(actions_idle.contains(&PageMenuAction::Print));
        assert!(actions_idle.contains(&PageMenuAction::CopyPageUrl));
        assert!(actions_idle.contains(&PageMenuAction::SelectAll));
        assert!(actions_idle.contains(&PageMenuAction::ViewPageSource));
        assert!(actions_idle.contains(&PageMenuAction::InspectElement));

        let back_row = find_row(&entries_idle, "page-ctx-back").expect("back row");
        assert!(back_row.enabled);
        let fwd_row = find_row(&entries_idle, "page-ctx-forward").expect("forward row");
        assert!(!fwd_row.enabled);
        assert_eq!(fwd_row.label, "Вперёд");

        let frame_row = find_row(&entries_idle, "page-ctx-this-frame").expect("frame submenu row");
        match &frame_row.kind {
            PageMenuRowKind::Submenu { kind, items } => {
                assert_eq!(*kind, PageMenuSubmenuKind::ThisFrame);
                let sub_actions: Vec<PageMenuAction> = items
                    .iter()
                    .filter_map(|r| match r.kind {
                        PageMenuRowKind::Action(a) => Some(a),
                        _ => None,
                    })
                    .collect();
                assert_eq!(
                    sub_actions,
                    vec![
                        PageMenuAction::ReloadFrame,
                        PageMenuAction::OpenFrameInNewTab,
                        PageMenuAction::CopyFrameUrl,
                        PageMenuAction::ViewFrameSource,
                    ]
                );
            }
            other => panic!("expected Submenu, got {other:?}"),
        }

        // While loading, Reload becomes Stop ("Остановить").
        let loading_tab = PageContextTabSnapshot {
            is_loading: true,
            ..idle_tab.clone()
        };
        let entries_loading =
            build_page_context_menu(&req, &loading_tab, Language::Russian, &hints);
        let stop_row = find_row(&entries_loading, "page-ctx-stop").expect("stop row");
        assert_eq!(stop_row.label, "Остановить");
        assert!(find_row(&entries_loading, "page-ctx-reload").is_none());

        // Main frame (`is_subframe == false`) must NOT show "This frame" even when `frame_url` is populated.
        let main_frame_req = PageContextMenuRequest {
            is_subframe: false,
            frame_url: "https://example.com/docs".to_string(),
            ..req.clone()
        };
        let main_entries =
            build_page_context_menu(&main_frame_req, &idle_tab, Language::Russian, &hints);
        assert!(
            find_row(&main_entries, "page-ctx-this-frame").is_none(),
            "main frame must never include 'This frame' submenu"
        );

        // Synthetic `about:srcdoc` subframe keeps Reload Frame enabled while disabling external URL actions.
        let srcdoc_req = PageContextMenuRequest {
            is_subframe: true,
            frame_url: "about:srcdoc".to_string(),
            ..req
        };
        let srcdoc_entries =
            build_page_context_menu(&srcdoc_req, &idle_tab, Language::Russian, &hints);
        let srcdoc_frame_row =
            find_row(&srcdoc_entries, "page-ctx-this-frame").expect("srcdoc frame submenu");
        if let PageMenuRowKind::Submenu { items, .. } = &srcdoc_frame_row.kind {
            assert!(items[0].enabled, "Reload frame must stay enabled on srcdoc");
            assert!(
                !items[1].enabled,
                "Open frame in new tab must be disabled on about:srcdoc"
            );
            assert!(
                !items[2].enabled,
                "Copy frame address must be disabled on about:srcdoc"
            );
            assert!(
                !items[3].enabled,
                "View frame source must be disabled on about:srcdoc"
            );
        } else {
            panic!("expected Submenu");
        }
    }

    #[test]
    fn link_submenu_is_pure_parent_and_hides_regular_new_window_in_anonymous_mode() {
        let req = PageContextMenuRequest {
            menu_id: 2,
            page_url: "https://example.com".to_string(),
            link_url: "https://example.com/article".to_string(),
            link_text: "Read article".to_string(),
            ..Default::default()
        };
        let regular_tab = PageContextTabSnapshot {
            is_anonymous: false,
            tab_url: "https://example.com".to_string(),
            ..Default::default()
        };
        let entries =
            build_page_context_menu(&req, &regular_tab, Language::Russian, &Default::default());
        let open_row = find_row(&entries, "page-ctx-open-link").expect("open link submenu");
        match &open_row.kind {
            PageMenuRowKind::Submenu { kind, items } => {
                assert_eq!(*kind, PageMenuSubmenuKind::OpenLink);
                let sub_actions: Vec<PageMenuAction> = items
                    .iter()
                    .filter_map(|r| match r.kind {
                        PageMenuRowKind::Action(a) => Some(a),
                        _ => None,
                    })
                    .collect();
                assert_eq!(
                    sub_actions,
                    vec![
                        PageMenuAction::OpenLinkNewTab,
                        PageMenuAction::OpenLinkBackgroundTab,
                        PageMenuAction::OpenLinkNewWindow,
                        PageMenuAction::OpenLinkAnonymousWindow,
                    ]
                );
            }
            other => panic!("expected OpenLink Submenu without parent click action, got {other:?}"),
        }
        let actions = collect_actions(&entries);
        assert!(actions.contains(&PageMenuAction::CopyLinkUrl));
        assert!(actions.contains(&PageMenuAction::CopyLinkText));
        assert!(actions.contains(&PageMenuAction::SaveLinkAs));

        // Anonymous window must NOT offer opening into a regular non-anonymous window.
        let anon_tab = PageContextTabSnapshot {
            is_anonymous: true,
            ..regular_tab
        };
        let anon_entries =
            build_page_context_menu(&req, &anon_tab, Language::Russian, &Default::default());
        let anon_open = find_row(&anon_entries, "page-ctx-open-link").expect("anon open link");
        if let PageMenuRowKind::Submenu { items, .. } = &anon_open.kind {
            let sub_actions: Vec<PageMenuAction> = items
                .iter()
                .filter_map(|r| match r.kind {
                    PageMenuRowKind::Action(a) => Some(a),
                    _ => None,
                })
                .collect();
            assert_eq!(
                sub_actions,
                vec![
                    PageMenuAction::OpenLinkNewTab,
                    PageMenuAction::OpenLinkBackgroundTab,
                    PageMenuAction::OpenLinkAnonymousWindow,
                ]
            );
        } else {
            panic!("expected Submenu");
        }
    }

    #[test]
    fn combined_link_selection_and_image_preserves_all_copy_variants() {
        let req = PageContextMenuRequest {
            menu_id: 3,
            page_url: "https://example.com".to_string(),
            link_url: "https://example.com/gallery".to_string(),
            link_text: String::new(),
            source_url: "https://cdn.example.com/photo.png".to_string(),
            has_image_contents: true,
            media_kind: PageContextMediaKind::Image,
            selection_text: "https://rust-lang.org".to_string(),
            can_copy_link_to_text: true,
            ..Default::default()
        };
        let tab = PageContextTabSnapshot::default();
        let entries = build_page_context_menu(&req, &tab, Language::English, &Default::default());
        let actions = collect_actions(&entries);

        // Link actions (without CopyLinkText since link_text is empty):
        assert!(actions.contains(&PageMenuAction::CopyLinkUrl));
        assert!(!actions.contains(&PageMenuAction::CopyLinkText));
        assert!(actions.contains(&PageMenuAction::SaveLinkAs));

        // Selection actions (including plain-text URL Go To + Search + Copy + Copy link to highlight):
        assert!(actions.contains(&PageMenuAction::Copy));
        assert!(actions.contains(&PageMenuAction::CopyLinkToText));
        assert!(actions.contains(&PageMenuAction::OpenSelectionUrlInNewTab));
        assert!(actions.contains(&PageMenuAction::SearchSelectionInNewTab));
        let search_row =
            find_row(&entries, "page-ctx-selection-search").expect("selection search row");
        assert_eq!(
            search_row.label,
            "Search Google for \"https://rust-lang.org\""
        );

        let yandex_tab = PageContextTabSnapshot {
            search_engine: crate::SearchEngineEntry::from_builtin(crate::SearchEngine::Yandex),
            ..Default::default()
        };
        let ru_entries =
            build_page_context_menu(&req, &yandex_tab, Language::Russian, &Default::default());
        let ru_search_row =
            find_row(&ru_entries, "page-ctx-selection-search").expect("ru selection search row");
        assert_eq!(
            ru_search_row.label,
            "Найти «https://rust-lang.org» в Яндексе"
        );

        let custom_tab = PageContextTabSnapshot {
            search_engine: crate::SearchEngineEntry {
                id: "custom-1".to_string(),
                name: "YouTube".to_string(),
                keyword: "yt".to_string(),
                url_template: "https://www.youtube.com/results?search_query=%s".to_string(),
                suggest_url_template: None,
            },
            ..Default::default()
        };
        let custom_entries =
            build_page_context_menu(&req, &custom_tab, Language::Russian, &Default::default());
        let custom_search_row = find_row(&custom_entries, "page-ctx-selection-search")
            .expect("custom selection search row");
        assert_eq!(
            custom_search_row.label,
            "Найти «https://rust-lang.org» в YouTube"
        );

        // Image actions:
        assert!(actions.contains(&PageMenuAction::OpenImageInNewTab));
        assert!(actions.contains(&PageMenuAction::SaveImageAs));
        assert!(actions.contains(&PageMenuAction::CopyImage));
        assert!(actions.contains(&PageMenuAction::CopyImageUrl));

        // General page actions remain available below element-specific items:
        let copy_img_pos = actions
            .iter()
            .position(|a| *a == PageMenuAction::CopyImageUrl)
            .expect("CopyImageUrl position");
        let reload_pos = actions
            .iter()
            .position(|a| *a == PageMenuAction::Reload)
            .expect("Reload must remain available on combined link/selection/image menu");
        assert!(
            reload_pos > copy_img_pos,
            "general page actions must appear below element-specific actions"
        );
        for expected in [
            PageMenuAction::GoBack,
            PageMenuAction::GoForward,
            PageMenuAction::Reload,
            PageMenuAction::SavePageAs,
            PageMenuAction::Print,
            PageMenuAction::CopyPageUrl,
            PageMenuAction::SelectAll,
            PageMenuAction::ViewPageSource,
            PageMenuAction::InspectElement,
        ] {
            assert!(
                actions.contains(&expected),
                "missing general page action {expected:?} in combined menu"
            );
        }
    }

    #[test]
    fn non_editable_elements_keep_general_page_items_and_subframe_submenu() {
        let tab = PageContextTabSnapshot {
            is_loading: false,
            can_go_back: true,
            can_go_forward: true,
            is_anonymous: false,
            tab_url: "https://example.com/gallery".to_string(),
            ..Default::default()
        };
        let hints = PageMenuShortcutHints::default();

        // Image inside an embedded iframe keeps image items, general page items, and "This frame".
        let img_in_iframe_req = PageContextMenuRequest {
            menu_id: 10,
            page_url: "https://example.com/gallery".to_string(),
            frame_url: "https://embed.example.com/banner".to_string(),
            is_subframe: true,
            source_url: "https://cdn.example.com/hero.webp".to_string(),
            has_image_contents: true,
            media_kind: PageContextMediaKind::Image,
            edit_flags: PageContextEditFlags {
                can_select_all: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let img_entries =
            build_page_context_menu(&img_in_iframe_req, &tab, Language::Russian, &hints);
        let img_actions = collect_actions(&img_entries);
        for expected in [
            PageMenuAction::OpenImageInNewTab,
            PageMenuAction::SaveImageAs,
            PageMenuAction::CopyImage,
            PageMenuAction::CopyImageUrl,
            PageMenuAction::GoBack,
            PageMenuAction::GoForward,
            PageMenuAction::Reload,
            PageMenuAction::SavePageAs,
            PageMenuAction::Print,
            PageMenuAction::CopyPageUrl,
            PageMenuAction::SelectAll,
            PageMenuAction::ViewPageSource,
            PageMenuAction::InspectElement,
        ] {
            assert!(
                img_actions.contains(&expected),
                "image menu missing {expected:?}"
            );
        }
        assert!(
            find_row(&img_entries, "page-ctx-this-frame").is_some(),
            "image inside an <iframe> must still offer 'This frame' submenu"
        );

        // Link while page is loading keeps link items plus 'Stop', 'Save page as...', etc.
        let loading_tab = PageContextTabSnapshot {
            is_loading: true,
            ..tab.clone()
        };
        let link_req = PageContextMenuRequest {
            menu_id: 11,
            page_url: "https://example.com/gallery".to_string(),
            link_url: "https://example.com/item/42".to_string(),
            link_text: "Item 42".to_string(),
            ..Default::default()
        };
        let link_entries =
            build_page_context_menu(&link_req, &loading_tab, Language::Russian, &hints);
        let link_actions = collect_actions(&link_entries);
        for expected in [
            PageMenuAction::CopyLinkUrl,
            PageMenuAction::CopyLinkText,
            PageMenuAction::SaveLinkAs,
            PageMenuAction::GoBack,
            PageMenuAction::GoForward,
            PageMenuAction::Stop,
            PageMenuAction::SavePageAs,
            PageMenuAction::Print,
            PageMenuAction::CopyPageUrl,
            PageMenuAction::SelectAll,
            PageMenuAction::ViewPageSource,
            PageMenuAction::InspectElement,
        ] {
            assert!(
                link_actions.contains(&expected),
                "link menu while loading missing {expected:?}"
            );
        }

        // Video element also retains general page actions below media controls.
        let video_req = PageContextMenuRequest {
            menu_id: 12,
            page_url: "https://example.com/watch".to_string(),
            source_url: "https://cdn.example.com/bg.mp4".to_string(),
            media_kind: PageContextMediaKind::Video,
            ..Default::default()
        };
        let video_entries = build_page_context_menu(&video_req, &tab, Language::English, &hints);
        let video_actions = collect_actions(&video_entries);
        for expected in [
            PageMenuAction::MediaTogglePlay,
            PageMenuAction::GoBack,
            PageMenuAction::Reload,
            PageMenuAction::SavePageAs,
            PageMenuAction::Print,
            PageMenuAction::CopyPageUrl,
            PageMenuAction::ViewPageSource,
            PageMenuAction::InspectElement,
        ] {
            assert!(
                video_actions.contains(&expected),
                "video menu missing {expected:?}"
            );
        }
    }

    #[test]
    fn video_and_audio_menus_expose_playback_toggles_pip_and_frame_actions() {
        let video_req = PageContextMenuRequest {
            menu_id: 4,
            page_url: "https://example.com/watch".to_string(),
            source_url: "https://cdn.example.com/clip.mp4".to_string(),
            media_kind: PageContextMediaKind::Video,
            media_flags: PageContextMediaFlags {
                paused: false,
                muted: true,
                looping: true,
                can_save: true,
                has_audio: true,
                can_toggle_controls: true,
                controls_visible: false,
                can_picture_in_picture: true,
                in_picture_in_picture: false,
                can_loop: true,
                can_copy_video_frame: true,
                can_save_video_frame: true,
                in_error: false,
            },
            ..Default::default()
        };
        let entries = build_page_context_menu(
            &video_req,
            &PageContextTabSnapshot::default(),
            Language::Russian,
            &Default::default(),
        );
        let play_row = find_row(&entries, "page-ctx-media-play").expect("play/pause row");
        assert_eq!(play_row.label, "Пауза");
        let mute_row = find_row(&entries, "page-ctx-media-mute").expect("mute/unmute row");
        assert_eq!(mute_row.label, "Включить звук");
        let loop_row = find_row(&entries, "page-ctx-media-loop").expect("loop row");
        assert_eq!(loop_row.checked, Some(true));
        let pip_row = find_row(&entries, "page-ctx-media-pip").expect("pip row");
        assert_eq!(pip_row.checked, Some(false));

        let actions = collect_actions(&entries);
        assert!(actions.contains(&PageMenuAction::CopyVideoFrame));
        assert!(actions.contains(&PageMenuAction::SaveVideoFrameAs));
        assert!(actions.contains(&PageMenuAction::OpenMediaInNewTab));
        assert!(actions.contains(&PageMenuAction::SaveMediaAs));
        assert!(actions.contains(&PageMenuAction::CopyMediaUrl));
    }

    #[test]
    fn copy_actions_precede_save_actions_across_links_images_media_and_page_tools() {
        let tab = PageContextTabSnapshot {
            is_loading: false,
            can_go_back: true,
            can_go_forward: true,
            is_anonymous: false,
            tab_url: "https://example.com/gallery".to_string(),
            ..Default::default()
        };
        let hints = PageMenuShortcutHints::default();

        // 1. Image + Link + General page tools order:
        let img_link_req = PageContextMenuRequest {
            menu_id: 20,
            page_url: "https://example.com/gallery".to_string(),
            link_url: "https://example.com/full".to_string(),
            link_text: "Full resolution".to_string(),
            source_url: "https://cdn.example.com/photo.png".to_string(),
            has_image_contents: true,
            media_kind: PageContextMediaKind::Image,
            edit_flags: PageContextEditFlags {
                can_select_all: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let img_entries = build_page_context_menu(&img_link_req, &tab, Language::English, &hints);
        let img_actions = collect_actions(&img_entries);
        let pos = |act: PageMenuAction, slice: &[PageMenuAction]| -> usize {
            slice
                .iter()
                .position(|a| *a == act)
                .unwrap_or_else(|| panic!("missing {act:?} in {slice:?}"))
        };

        // Link: CopyLinkUrl -> CopyLinkText -> SaveLinkAs
        assert!(
            pos(PageMenuAction::CopyLinkUrl, &img_actions)
                < pos(PageMenuAction::CopyLinkText, &img_actions)
        );
        assert!(
            pos(PageMenuAction::CopyLinkText, &img_actions)
                < pos(PageMenuAction::SaveLinkAs, &img_actions)
        );

        // Image: OpenImageInNewTab -> CopyImage -> CopyImageUrl -> SaveImageAs
        assert!(
            pos(PageMenuAction::OpenImageInNewTab, &img_actions)
                < pos(PageMenuAction::CopyImage, &img_actions)
        );
        assert!(
            pos(PageMenuAction::CopyImage, &img_actions)
                < pos(PageMenuAction::CopyImageUrl, &img_actions)
        );
        assert!(
            pos(PageMenuAction::CopyImageUrl, &img_actions)
                < pos(PageMenuAction::SaveImageAs, &img_actions)
        );

        // Page tools: CopyPageUrl -> SavePageAs -> Print -> SelectAll
        assert!(
            pos(PageMenuAction::CopyPageUrl, &img_actions)
                < pos(PageMenuAction::SavePageAs, &img_actions)
        );
        assert!(
            pos(PageMenuAction::SavePageAs, &img_actions)
                < pos(PageMenuAction::Print, &img_actions)
        );
        assert!(
            pos(PageMenuAction::Print, &img_actions) < pos(PageMenuAction::SelectAll, &img_actions)
        );

        // 2. Video / Audio: CopyVideoFrame -> SaveVideoFrameAs, and OpenMediaInNewTab -> CopyMediaUrl -> SaveMediaAs
        let video_req = PageContextMenuRequest {
            menu_id: 21,
            page_url: "https://example.com/watch".to_string(),
            source_url: "https://cdn.example.com/clip.mp4".to_string(),
            media_kind: PageContextMediaKind::Video,
            media_flags: PageContextMediaFlags {
                can_save: true,
                can_copy_video_frame: true,
                can_save_video_frame: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let video_entries = build_page_context_menu(&video_req, &tab, Language::English, &hints);
        let video_actions = collect_actions(&video_entries);
        assert!(
            pos(PageMenuAction::CopyVideoFrame, &video_actions)
                < pos(PageMenuAction::SaveVideoFrameAs, &video_actions)
        );
        assert!(
            pos(PageMenuAction::OpenMediaInNewTab, &video_actions)
                < pos(PageMenuAction::CopyMediaUrl, &video_actions)
        );
        assert!(
            pos(PageMenuAction::CopyMediaUrl, &video_actions)
                < pos(PageMenuAction::SaveMediaAs, &video_actions)
        );
    }

    #[test]
    fn editable_input_menu_includes_spellcheck_and_clipboard_editing_actions() {
        let req = PageContextMenuRequest {
            menu_id: 5,
            is_editable: true,
            selection_text: "teh".to_string(),
            misspelled_word: "teh".to_string(),
            dictionary_suggestions: vec!["the".to_string(), "tech".to_string()],
            edit_flags: PageContextEditFlags {
                can_undo: true,
                can_redo: false,
                can_cut: true,
                can_copy: true,
                can_paste: true,
                can_paste_plain: true,
                can_delete: true,
                can_select_all: true,
            },
            ..Default::default()
        };
        let entries = build_page_context_menu(
            &req,
            &PageContextTabSnapshot::default(),
            Language::Russian,
            &Default::default(),
        );
        let actions = collect_actions(&entries);
        assert!(actions.contains(&PageMenuAction::ReplaceMisspelling(0)));
        assert!(actions.contains(&PageMenuAction::ReplaceMisspelling(1)));
        assert!(actions.contains(&PageMenuAction::AddToDictionary));
        assert!(actions.contains(&PageMenuAction::Undo));
        assert!(actions.contains(&PageMenuAction::Redo));
        assert!(actions.contains(&PageMenuAction::Cut));
        assert!(actions.contains(&PageMenuAction::Copy));
        assert!(actions.contains(&PageMenuAction::Paste));
        assert!(actions.contains(&PageMenuAction::PastePlain));
        assert!(actions.contains(&PageMenuAction::Delete));
        assert!(actions.contains(&PageMenuAction::SelectAll));
        assert!(actions.contains(&PageMenuAction::SearchSelectionInNewTab));
        assert!(!actions.contains(&PageMenuAction::SavePageAs));
    }

    #[test]
    fn sanitizes_filenames_and_suggests_page_save_names_safely() {
        assert_eq!(
            sanitize_download_filename("../../etc/passwd", "download", None),
            "passwd"
        );
        assert_eq!(
            sanitize_download_filename("CON.html", "page", None),
            "_CON.html"
        );
        assert_eq!(
            sanitize_download_filename("  bad:name*for?win<11>|test.png . ", "image", None),
            "bad_name_for_win_11__test.png"
        );
        assert_eq!(
            suggest_page_save_filename(
                "Vetra Browser / Документация",
                "https://vetra.dev/docs",
                PageSaveFormat::Mhtml
            ),
            "Vetra Browser _ Документация.mhtml"
        );
        // Titles whose byte length minus the forced extension length lands mid-UTF-8 char
        // (e.g. Cyrillic + 1-byte ASCII punctuation or 3-byte ellipsis) must never panic.
        assert_eq!(
            suggest_page_save_filename("Отчёт!", "https://example.com/", PageSaveFormat::Mhtml),
            "Отчёт!.mhtml"
        );
        assert_eq!(
            suggest_page_save_filename("Страница…", "https://example.com/", PageSaveFormat::Pdf),
            "Страница….pdf"
        );
        assert_eq!(
            suggest_page_save_filename("", "https://example.com/blog/", PageSaveFormat::HtmlOnly),
            "example.com.html"
        );
        assert_eq!(
            suggest_page_save_filename(
                "",
                "view-source:https://example.com/blog/",
                PageSaveFormat::HtmlOnly
            ),
            "example.com.html"
        );
        assert_eq!(
            Language::English.strings().page_menu_save_as,
            "Save page as..."
        );
        assert_eq!(
            Language::Russian.strings().page_menu_save_as,
            "Сохранить страницу как..."
        );

        let vs_req = PageContextMenuRequest {
            page_url: "https://example.com/docs".to_string(),
            ..Default::default()
        };
        let vs_tab = PageContextTabSnapshot {
            tab_url: "view-source:https://example.com/docs".to_string(),
            ..Default::default()
        };
        let vs_entries = build_page_context_menu(
            &vs_req,
            &vs_tab,
            Language::English,
            &PageMenuShortcutHints::default(),
        );
        let vs_row = find_row(&vs_entries, "page-ctx-view-source").expect("view-source row");
        assert!(
            !vs_row.enabled,
            "View page source must be disabled when tab is already on view-source:"
        );
        assert_eq!(
            PageSaveFormat::Mhtml.ensure_path_extension(Path::new("report")),
            PathBuf::from("report.mhtml")
        );
        assert_eq!(
            PageSaveFormat::Pdf.ensure_path_extension(Path::new("report.PDF")),
            PathBuf::from("report.PDF")
        );
    }

    #[test]
    fn extracts_plain_text_urls_and_rejects_unsafe_schemes() {
        assert_eq!(
            extract_plain_text_url("  https://example.com/path?x=1  "),
            Some("https://example.com/path?x=1".to_string())
        );
        assert_eq!(
            extract_plain_text_url("docs.rs/gpui/latest"),
            Some("https://docs.rs/gpui/latest".to_string())
        );
        assert_eq!(extract_plain_text_url("just two words"), None);
        assert_eq!(extract_plain_text_url("javascript:alert(1)"), None);
        assert_eq!(extract_plain_text_url("file:///C:/Windows/win.ini"), None);

        assert!(is_safe_openable_link_url("https://example.com"));
        assert!(is_safe_openable_link_url("http://127.0.0.1:8080/a"));
        assert!(!is_safe_openable_link_url("javascript:alert(1)"));
        assert!(!is_safe_openable_link_url("file:///C:/secret.txt"));
        assert!(!is_safe_openable_link_url("vetra://settings"));

        assert!(is_safe_openable_media_url("data:image/png;base64,iVBOR"));
        assert!(!is_safe_openable_media_url(
            "data:text/html,<script>alert(1)</script>"
        ));
    }

    #[test]
    fn decodes_cdp_mhtml_snapshot_json_payload_with_escapes_and_surrogates() {
        let payload = br#"{"data":"From: <Saved by Blink>\r\nSubject: \"Test\" \\ \u041f\u0440\u0438\u0432\u0435\u0442 \uD83D\uDE80\r\n"}"#;
        let decoded = extract_cdp_snapshot_data(payload).expect("valid CDP snapshot JSON");
        assert_eq!(
            decoded,
            "From: <Saved by Blink>\r\nSubject: \"Test\" \\ Привет 🚀\r\n"
        );
        assert_eq!(extract_cdp_snapshot_data(br#"{"error":"failed"}"#), None);
    }
}
