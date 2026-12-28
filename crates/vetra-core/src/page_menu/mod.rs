mod sanitize;
mod snapshot;

pub use sanitize::{PageSaveFormat, sanitize_download_filename, suggest_page_save_filename};
pub use snapshot::extract_cdp_snapshot_data;

use crate::i18n::Language;
use crate::url::strip_view_source_prefix;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PageContextMediaKind {
    #[default]
    None,
    Image,
    Video,
    Audio,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "flat mirror of Chromium media context-menu capability and state flags"
)]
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

#[expect(
    clippy::struct_excessive_bools,
    reason = "flat mirror of Chromium editable context-menu capability flags"
)]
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

#[expect(
    clippy::struct_excessive_bools,
    reason = "flat snapshot of independent Chromium context-menu hit-test flags"
)]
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

#[expect(
    clippy::struct_excessive_bools,
    reason = "flat snapshot of independent tab navigation and privacy state flags"
)]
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

#[must_use]
pub fn is_safe_openable_link_url(url: &str) -> bool {
    let trimmed = url.trim();
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return false;
    };
    !rest.trim().is_empty()
        && (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
}

#[must_use]
pub fn is_safe_openable_media_url(url: &str) -> bool {
    if is_safe_openable_link_url(url) {
        return true;
    }
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("data:image/")
        || lower.starts_with("data:video/")
        || lower.starts_with("data:audio/")
}

#[must_use]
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

fn push_section_divider(entries: &mut Vec<PageMenuEntrySpec>) {
    if !entries.is_empty() && !matches!(entries.last(), Some(PageMenuEntrySpec::Divider)) {
        entries.push(PageMenuEntrySpec::Divider);
    }
}

#[must_use]
pub fn resolve_effective_page_url(req_page_url: &str, tab_url: &str) -> String {
    let req_u = req_page_url.trim();
    let tab_u = tab_url.trim();
    if strip_view_source_prefix(tab_u).is_some() && strip_view_source_prefix(req_u).is_none() {
        if !req_u.is_empty() {
            return format!("view-source:{req_u}");
        }
        return tab_u.to_string();
    }
    if req_u.is_empty() {
        tab_u.to_string()
    } else {
        req_u.to_string()
    }
}

struct PageMenuBuilder<'a> {
    req: &'a PageContextMenuRequest,
    tab: &'a PageContextTabSnapshot,
    language: Language,
    s: &'static crate::i18n::UiStrings,
    hints: &'a PageMenuShortcutHints,
    effective_page_url: String,
    has_selection: bool,
    entries: Vec<PageMenuEntrySpec>,
}

impl<'a> PageMenuBuilder<'a> {
    fn new(
        req: &'a PageContextMenuRequest,
        tab: &'a PageContextTabSnapshot,
        language: Language,
        hints: &'a PageMenuShortcutHints,
    ) -> Self {
        Self {
            req,
            tab,
            language,
            s: language.strings(),
            hints,
            effective_page_url: resolve_effective_page_url(&req.page_url, &tab.tab_url),
            has_selection: !req.selection_text.trim().is_empty(),
            entries: Vec::with_capacity(16),
        }
    }

    fn push_action(
        &mut self,
        id: impl Into<String>,
        label: impl Into<String>,
        hint: Option<String>,
        enabled: bool,
        action: PageMenuAction,
    ) {
        self.entries
            .push(PageMenuEntrySpec::Item(PageMenuRowSpec::action(
                id, label, hint, enabled, action,
            )));
    }

    fn push_check(
        &mut self,
        id: impl Into<String>,
        label: impl Into<String>,
        enabled: bool,
        checked: bool,
        action: PageMenuAction,
    ) {
        self.entries
            .push(PageMenuEntrySpec::Item(PageMenuRowSpec::check_action(
                id, label, enabled, checked, action,
            )));
    }

    fn push_divider(&mut self) {
        push_section_divider(&mut self.entries);
    }

    fn build(mut self) -> Vec<PageMenuEntrySpec> {
        if self.req.is_editable {
            self.build_editable_menu();
            return self.entries;
        }
        if !self.req.link_url.trim().is_empty() {
            self.append_link_section();
        }
        if self.has_selection {
            self.append_selection_section();
        }
        if self.req.media_kind == PageContextMediaKind::Image {
            self.append_image_section();
        }
        if matches!(
            self.req.media_kind,
            PageContextMediaKind::Video | PageContextMediaKind::Audio
        ) {
            self.append_media_section();
        }
        self.append_page_navigation_section();
        if self.req.is_subframe {
            self.append_subframe_section();
        }
        self.append_developer_section();
        self.entries
    }

    fn build_editable_menu(&mut self) {
        self.append_spellcheck_section();
        self.push_action(
            "page-ctx-undo",
            self.s.page_menu_undo,
            self.hints.undo.clone(),
            self.req.edit_flags.can_undo,
            PageMenuAction::Undo,
        );
        self.push_action(
            "page-ctx-redo",
            self.s.page_menu_redo,
            self.hints.redo.clone(),
            self.req.edit_flags.can_redo,
            PageMenuAction::Redo,
        );
        self.push_divider();
        self.push_action(
            "page-ctx-cut",
            self.s.page_menu_cut,
            self.hints.cut.clone(),
            self.req.edit_flags.can_cut,
            PageMenuAction::Cut,
        );
        self.push_action(
            "page-ctx-copy",
            self.s.page_menu_copy,
            self.hints.copy.clone(),
            self.req.edit_flags.can_copy || self.has_selection,
            PageMenuAction::Copy,
        );
        self.push_action(
            "page-ctx-paste",
            self.s.page_menu_paste,
            self.hints.paste.clone(),
            self.req.edit_flags.can_paste,
            PageMenuAction::Paste,
        );
        self.push_action(
            "page-ctx-paste-plain",
            self.s.page_menu_paste_plain,
            self.hints.paste_plain.clone(),
            self.req.edit_flags.can_paste_plain || self.req.edit_flags.can_paste,
            PageMenuAction::PastePlain,
        );
        self.push_action(
            "page-ctx-delete",
            self.s.page_menu_delete,
            None,
            self.req.edit_flags.can_delete || self.has_selection,
            PageMenuAction::Delete,
        );
        self.push_divider();
        self.push_action(
            "page-ctx-select-all",
            self.s.page_menu_select_all,
            self.hints.select_all.clone(),
            self.req.edit_flags.can_select_all,
            PageMenuAction::SelectAll,
        );
        if self.has_selection {
            self.push_divider();
            self.append_selection_lookup_items();
        }
        self.push_divider();
        self.push_action(
            "page-ctx-inspect",
            self.s.page_menu_inspect,
            self.hints.inspect.clone(),
            true,
            PageMenuAction::InspectElement,
        );
    }

    fn append_spellcheck_section(&mut self) {
        if self.req.misspelled_word.trim().is_empty() {
            return;
        }
        if self.req.dictionary_suggestions.is_empty() {
            self.entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec {
                id: "page-ctx-spell-empty".to_string(),
                label: self.s.page_menu_no_spelling_suggestions.to_string(),
                hint: None,
                enabled: false,
                checked: None,
                kind: PageMenuRowKind::LabelOnly,
            }));
        } else {
            for (idx, word) in self.req.dictionary_suggestions.iter().take(5).enumerate() {
                self.push_action(
                    format!("page-ctx-spell-{idx}"),
                    word.clone(),
                    None,
                    true,
                    PageMenuAction::ReplaceMisspelling(idx),
                );
            }
        }
        self.push_action(
            "page-ctx-spell-add",
            self.s.page_menu_add_to_dictionary,
            None,
            true,
            PageMenuAction::AddToDictionary,
        );
        self.push_divider();
    }

    fn append_selection_lookup_items(&mut self) {
        if let Some(sel_url) = extract_plain_text_url(&self.req.selection_text) {
            let snippet = truncate_menu_quote(&sel_url, 32);
            self.push_action(
                "page-ctx-selection-goto",
                self.language.format_page_menu_go_to_url(&snippet),
                None,
                true,
                PageMenuAction::OpenSelectionUrlInNewTab,
            );
        }
        let snippet = truncate_menu_quote(&self.req.selection_text, 28);
        self.push_action(
            "page-ctx-selection-search",
            self.language
                .format_page_menu_search_web_entry(&self.tab.search_engine, &snippet),
            None,
            true,
            PageMenuAction::SearchSelectionInNewTab,
        );
    }

    fn append_link_section(&mut self) {
        let can_open_link = is_safe_openable_link_url(&self.req.link_url);
        let mut sub_items = vec![
            PageMenuRowSpec::action(
                "page-ctx-open-link-new-tab",
                self.s.page_menu_open_link_new_tab,
                None,
                can_open_link,
                PageMenuAction::OpenLinkNewTab,
            ),
            PageMenuRowSpec::action(
                "page-ctx-open-link-bg-tab",
                self.s.page_menu_open_link_bg_tab,
                None,
                can_open_link,
                PageMenuAction::OpenLinkBackgroundTab,
            ),
        ];
        if !self.tab.is_anonymous {
            sub_items.push(PageMenuRowSpec::action(
                "page-ctx-open-link-new-window",
                self.s.page_menu_open_link_new_window,
                None,
                can_open_link,
                PageMenuAction::OpenLinkNewWindow,
            ));
        }
        sub_items.push(PageMenuRowSpec::action(
            "page-ctx-open-link-anon-window",
            self.s.page_menu_open_link_anon_window,
            None,
            can_open_link,
            PageMenuAction::OpenLinkAnonymousWindow,
        ));

        self.entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec {
            id: "page-ctx-open-link".to_string(),
            label: self.s.page_menu_open_link.to_string(),
            hint: None,
            enabled: can_open_link,
            checked: None,
            kind: PageMenuRowKind::Submenu {
                kind: PageMenuSubmenuKind::OpenLink,
                items: sub_items,
            },
        }));
        self.push_action(
            "page-ctx-copy-link-url",
            self.s.page_menu_copy_link_url,
            None,
            true,
            PageMenuAction::CopyLinkUrl,
        );
        if !self.req.link_text.trim().is_empty() {
            self.push_action(
                "page-ctx-copy-link-text",
                self.s.page_menu_copy_link_text,
                None,
                true,
                PageMenuAction::CopyLinkText,
            );
        }
        self.push_action(
            "page-ctx-save-link-as",
            self.s.page_menu_save_link_as,
            None,
            can_open_link,
            PageMenuAction::SaveLinkAs,
        );
    }

    fn append_selection_section(&mut self) {
        self.push_divider();
        self.push_action(
            "page-ctx-copy",
            self.s.page_menu_copy,
            self.hints.copy.clone(),
            true,
            PageMenuAction::Copy,
        );
        if self.req.can_copy_link_to_text {
            self.push_action(
                "page-ctx-copy-link-to-text",
                self.s.page_menu_copy_link_to_text,
                None,
                true,
                PageMenuAction::CopyLinkToText,
            );
        }
        self.append_selection_lookup_items();
    }

    fn append_image_section(&mut self) {
        self.push_divider();
        let has_src = !self.req.source_url.trim().is_empty();
        let can_open_img = is_safe_openable_media_url(&self.req.source_url);
        self.push_action(
            "page-ctx-open-image-new-tab",
            self.s.page_menu_open_image_new_tab,
            None,
            can_open_img,
            PageMenuAction::OpenImageInNewTab,
        );
        self.push_action(
            "page-ctx-copy-image",
            self.s.page_menu_copy_image,
            None,
            self.req.has_image_contents,
            PageMenuAction::CopyImage,
        );
        self.push_action(
            "page-ctx-copy-image-url",
            self.s.page_menu_copy_image_url,
            None,
            has_src,
            PageMenuAction::CopyImageUrl,
        );
        self.push_action(
            "page-ctx-save-image-as",
            self.s.page_menu_save_image_as,
            None,
            self.req.has_image_contents || can_open_img,
            PageMenuAction::SaveImageAs,
        );
    }

    fn append_media_section(&mut self) {
        self.push_divider();
        let mf = self.req.media_flags;
        let is_video = self.req.media_kind == PageContextMediaKind::Video;
        let play_label = if mf.paused {
            self.s.page_menu_media_play
        } else {
            self.s.page_menu_media_pause
        };
        self.push_action(
            "page-ctx-media-play",
            play_label,
            None,
            !mf.in_error,
            PageMenuAction::MediaTogglePlay,
        );
        let mute_label = if mf.muted {
            self.s.page_menu_media_unmute
        } else {
            self.s.page_menu_media_mute
        };
        self.push_action(
            "page-ctx-media-mute",
            mute_label,
            None,
            !mf.in_error && (mf.has_audio || mf.muted),
            PageMenuAction::MediaToggleMute,
        );
        self.push_check(
            "page-ctx-media-loop",
            self.s.page_menu_media_loop,
            !mf.in_error && mf.can_loop,
            mf.looping,
            PageMenuAction::MediaToggleLoop,
        );
        self.push_check(
            "page-ctx-media-controls",
            self.s.page_menu_media_controls,
            !mf.in_error && mf.can_toggle_controls,
            mf.controls_visible,
            PageMenuAction::MediaToggleControls,
        );
        if is_video {
            self.push_check(
                "page-ctx-media-pip",
                self.s.page_menu_media_pip,
                !mf.in_error && (mf.can_picture_in_picture || mf.in_picture_in_picture),
                mf.in_picture_in_picture,
                PageMenuAction::MediaTogglePictureInPicture,
            );
            self.push_divider();
            self.push_action(
                "page-ctx-copy-video-frame",
                self.s.page_menu_copy_video_frame,
                None,
                !mf.in_error && mf.can_copy_video_frame,
                PageMenuAction::CopyVideoFrame,
            );
            self.push_action(
                "page-ctx-save-video-frame-as",
                self.s.page_menu_save_video_frame_as,
                None,
                !mf.in_error && mf.can_save_video_frame,
                PageMenuAction::SaveVideoFrameAs,
            );
        }
        self.append_media_source_section(is_video);
    }

    fn append_media_source_section(&mut self, is_video: bool) {
        let mf = self.req.media_flags;
        let has_media_src = !self.req.source_url.trim().is_empty()
            && !self.req.source_url.trim_start().starts_with("blob:");
        let can_open_media = has_media_src && is_safe_openable_media_url(&self.req.source_url);
        if !(has_media_src || mf.can_save) {
            return;
        }
        self.push_divider();
        let (open_lbl, copy_lbl, save_lbl) = if is_video {
            (
                self.s.page_menu_open_video_new_tab,
                self.s.page_menu_copy_video_url,
                self.s.page_menu_save_video_as,
            )
        } else {
            (
                self.s.page_menu_open_audio_new_tab,
                self.s.page_menu_copy_audio_url,
                self.s.page_menu_save_audio_as,
            )
        };
        self.push_action(
            "page-ctx-open-media-new-tab",
            open_lbl,
            None,
            can_open_media,
            PageMenuAction::OpenMediaInNewTab,
        );
        self.push_action(
            "page-ctx-copy-media-url",
            copy_lbl,
            None,
            has_media_src,
            PageMenuAction::CopyMediaUrl,
        );
        self.push_action(
            "page-ctx-save-media-as",
            save_lbl,
            None,
            mf.can_save && can_open_media,
            PageMenuAction::SaveMediaAs,
        );
    }

    fn append_page_navigation_section(&mut self) {
        // Always kept below element-specific sections on non-editable content so users
        // never have to hunt for blank background pixels.
        self.push_divider();
        self.push_action(
            "page-ctx-back",
            self.s.page_menu_back,
            self.hints.back.clone(),
            self.tab.can_go_back,
            PageMenuAction::GoBack,
        );
        self.push_action(
            "page-ctx-forward",
            self.s.page_menu_forward,
            self.hints.forward.clone(),
            self.tab.can_go_forward,
            PageMenuAction::GoForward,
        );
        if self.tab.is_loading {
            self.push_action(
                "page-ctx-stop",
                self.s.page_menu_stop,
                None,
                true,
                PageMenuAction::Stop,
            );
        } else {
            self.push_action(
                "page-ctx-reload",
                self.s.page_menu_reload,
                self.hints.reload.clone(),
                true,
                PageMenuAction::Reload,
            );
        }
        self.push_divider();
        let has_url = !self.effective_page_url.is_empty();
        self.push_action(
            "page-ctx-copy-page-url",
            self.s.page_menu_copy_page_url,
            None,
            has_url,
            PageMenuAction::CopyPageUrl,
        );
        self.push_action(
            "page-ctx-save-as",
            self.s.page_menu_save_as,
            self.hints.save_as.clone(),
            has_url,
            PageMenuAction::SavePageAs,
        );
        self.push_action(
            "page-ctx-print",
            self.s.page_menu_print,
            self.hints.print.clone(),
            true,
            PageMenuAction::Print,
        );
        self.push_action(
            "page-ctx-select-all",
            self.s.page_menu_select_all,
            self.hints.select_all.clone(),
            self.req.edit_flags.can_select_all,
            PageMenuAction::SelectAll,
        );
    }

    fn append_subframe_section(&mut self) {
        self.push_divider();
        let can_open_frame = is_safe_openable_link_url(&self.req.frame_url);
        let can_view_frame_source =
            can_open_frame && strip_view_source_prefix(&self.req.frame_url).is_none();
        let frame_items = vec![
            PageMenuRowSpec::action(
                "page-ctx-frame-reload",
                self.s.page_menu_reload_frame,
                None,
                true,
                PageMenuAction::ReloadFrame,
            ),
            PageMenuRowSpec::action(
                "page-ctx-frame-open-new-tab",
                self.s.page_menu_open_frame_new_tab,
                None,
                can_open_frame,
                PageMenuAction::OpenFrameInNewTab,
            ),
            PageMenuRowSpec::action(
                "page-ctx-frame-copy-url",
                self.s.page_menu_copy_frame_url,
                None,
                can_open_frame,
                PageMenuAction::CopyFrameUrl,
            ),
            PageMenuRowSpec::action(
                "page-ctx-frame-view-source",
                self.s.page_menu_view_frame_source,
                None,
                can_view_frame_source,
                PageMenuAction::ViewFrameSource,
            ),
        ];
        self.entries.push(PageMenuEntrySpec::Item(PageMenuRowSpec {
            id: "page-ctx-this-frame".to_string(),
            label: self.s.page_menu_this_frame.to_string(),
            hint: None,
            enabled: true,
            checked: None,
            kind: PageMenuRowKind::Submenu {
                kind: PageMenuSubmenuKind::ThisFrame,
                items: frame_items,
            },
        }));
    }

    fn append_developer_section(&mut self) {
        self.push_divider();
        let can_view_source = strip_view_source_prefix(&self.effective_page_url).is_none()
            && is_safe_openable_link_url(&self.effective_page_url);
        self.push_action(
            "page-ctx-view-source",
            self.s.page_menu_view_source,
            self.hints.view_source.clone(),
            can_view_source,
            PageMenuAction::ViewPageSource,
        );
        self.push_action(
            "page-ctx-inspect",
            self.s.page_menu_inspect,
            self.hints.inspect.clone(),
            true,
            PageMenuAction::InspectElement,
        );
    }
}

#[must_use]
pub fn build_page_context_menu(
    req: &PageContextMenuRequest,
    tab: &PageContextTabSnapshot,
    language: Language,
    hints: &PageMenuShortcutHints,
) -> Vec<PageMenuEntrySpec> {
    PageMenuBuilder::new(req, tab, language, hints).build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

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

    fn assert_contains_actions(
        entries: &[PageMenuEntrySpec],
        expected: &[PageMenuAction],
        ctx: &str,
    ) {
        let actions = collect_actions(entries);
        for action in expected {
            assert!(actions.contains(action), "{ctx} missing {action:?}");
        }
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
        assert_contains_actions(
            &entries_idle,
            &[
                PageMenuAction::GoBack,
                PageMenuAction::GoForward,
                PageMenuAction::Reload,
                PageMenuAction::SavePageAs,
                PageMenuAction::Print,
                PageMenuAction::CopyPageUrl,
                PageMenuAction::SelectAll,
                PageMenuAction::ViewPageSource,
                PageMenuAction::InspectElement,
            ],
            "idle page menu",
        );
        assert!(!collect_actions(&entries_idle).contains(&PageMenuAction::Stop));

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
            ..idle_tab
        };
        let entries_loading =
            build_page_context_menu(&req, &loading_tab, Language::Russian, &hints);
        let stop_row = find_row(&entries_loading, "page-ctx-stop").expect("stop row");
        assert_eq!(stop_row.label, "Остановить");
        assert!(find_row(&entries_loading, "page-ctx-reload").is_none());
    }

    #[test]
    fn subframe_submenu_hidden_on_main_frame_and_restricted_on_srcdoc() {
        let idle_tab = PageContextTabSnapshot {
            tab_url: "https://example.com/docs".to_string(),
            ..Default::default()
        };
        let hints = PageMenuShortcutHints::default();

        let main_frame_req = PageContextMenuRequest {
            menu_id: 1,
            page_url: "https://example.com/docs".to_string(),
            frame_url: "https://example.com/docs".to_string(),
            is_subframe: false,
            ..Default::default()
        };
        let main_entries =
            build_page_context_menu(&main_frame_req, &idle_tab, Language::Russian, &hints);
        assert!(
            find_row(&main_entries, "page-ctx-this-frame").is_none(),
            "main frame must never include 'This frame' submenu"
        );

        let srcdoc_req = PageContextMenuRequest {
            is_subframe: true,
            frame_url: "about:srcdoc".to_string(),
            ..main_frame_req
        };
        let srcdoc_entries =
            build_page_context_menu(&srcdoc_req, &idle_tab, Language::Russian, &hints);
        let srcdoc_frame_row =
            find_row(&srcdoc_entries, "page-ctx-this-frame").expect("srcdoc frame submenu");
        if let PageMenuRowKind::Submenu { items, .. } = &srcdoc_frame_row.kind {
            assert!(items[0].enabled, "Reload frame must stay enabled on srcdoc");
            assert!(!items[1].enabled, "Open frame must be disabled on srcdoc");
            assert!(
                !items[2].enabled,
                "Copy frame URL must be disabled on srcdoc"
            );
            assert!(
                !items[3].enabled,
                "View frame source must be disabled on srcdoc"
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
        let entries = build_page_context_menu(
            &req,
            &regular_tab,
            Language::Russian,
            &PageMenuShortcutHints::default(),
        );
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
        let anon_entries = build_page_context_menu(
            &req,
            &anon_tab,
            Language::Russian,
            &PageMenuShortcutHints::default(),
        );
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
        let hints = PageMenuShortcutHints::default();
        let tab = PageContextTabSnapshot::default();
        let entries = build_page_context_menu(&req, &tab, Language::English, &hints);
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
        let ru_entries = build_page_context_menu(&req, &yandex_tab, Language::Russian, &hints);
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
        let custom_entries = build_page_context_menu(&req, &custom_tab, Language::Russian, &hints);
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
        assert_contains_actions(
            &img_entries,
            &[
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
            ],
            "image menu",
        );
        assert!(
            find_row(&img_entries, "page-ctx-this-frame").is_some(),
            "image inside an <iframe> must still offer 'This frame' submenu"
        );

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
        assert_contains_actions(
            &link_entries,
            &[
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
            ],
            "link menu while loading",
        );
    }

    #[test]
    fn video_element_menu_keeps_general_page_items() {
        let tab = PageContextTabSnapshot {
            is_loading: false,
            can_go_back: true,
            can_go_forward: true,
            is_anonymous: false,
            tab_url: "https://example.com/gallery".to_string(),
            ..Default::default()
        };
        let hints = PageMenuShortcutHints::default();
        let video_req = PageContextMenuRequest {
            menu_id: 12,
            page_url: "https://example.com/watch".to_string(),
            source_url: "https://cdn.example.com/bg.mp4".to_string(),
            media_kind: PageContextMediaKind::Video,
            ..Default::default()
        };
        let video_entries = build_page_context_menu(&video_req, &tab, Language::English, &hints);
        assert_contains_actions(
            &video_entries,
            &[
                PageMenuAction::MediaTogglePlay,
                PageMenuAction::GoBack,
                PageMenuAction::Reload,
                PageMenuAction::SavePageAs,
                PageMenuAction::Print,
                PageMenuAction::CopyPageUrl,
                PageMenuAction::ViewPageSource,
                PageMenuAction::InspectElement,
            ],
            "video menu",
        );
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
            &PageMenuShortcutHints::default(),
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
            &PageMenuShortcutHints::default(),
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
