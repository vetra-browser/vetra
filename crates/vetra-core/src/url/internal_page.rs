use crate::bookmarks::BookmarkId;
use crate::i18n::Language;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SettingsSection {
    #[default]
    General,
    Search,
    AddressBar,
    TabsAndPanels,
    Sites,
    Shortcuts,
}

impl SettingsSection {
    pub const ALL: &'static [Self] = &[
        Self::General,
        Self::Search,
        Self::AddressBar,
        Self::TabsAndPanels,
        Self::Sites,
        Self::Shortcuts,
    ];

    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::General => 0,
            Self::Search => 1,
            Self::AddressBar => 2,
            Self::TabsAndPanels => 3,
            Self::Sites => 4,
            Self::Shortcuts => 5,
        }
    }

    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Search => "search",
            Self::AddressBar => "address-bar",
            Self::TabsAndPanels => "tabs",
            Self::Sites => "sites",
            Self::Shortcuts => "shortcuts",
        }
    }

    #[must_use]
    pub const fn id_suffix(self) -> &'static str {
        self.slug()
    }

    #[must_use]
    pub fn parse_slug(raw: &str) -> Option<Self> {
        let s = raw.trim().trim_matches('/');
        if s.eq_ignore_ascii_case("general") {
            Some(Self::General)
        } else if s.eq_ignore_ascii_case("search") {
            Some(Self::Search)
        } else if s.eq_ignore_ascii_case("address-bar") {
            Some(Self::AddressBar)
        } else if s.eq_ignore_ascii_case("tabs") {
            Some(Self::TabsAndPanels)
        } else if s.eq_ignore_ascii_case("sites") {
            Some(Self::Sites)
        } else if s.eq_ignore_ascii_case("shortcuts") {
            Some(Self::Shortcuts)
        } else {
            None
        }
    }

    #[must_use]
    pub const fn url(self) -> &'static str {
        match self {
            Self::General => "vetra://settings/general",
            Self::Search => "vetra://settings/search",
            Self::AddressBar => "vetra://settings/address-bar",
            Self::TabsAndPanels => "vetra://settings/tabs",
            Self::Sites => "vetra://settings/sites",
            Self::Shortcuts => "vetra://settings/shortcuts",
        }
    }

    #[must_use]
    pub const fn title(self, language: Language) -> &'static str {
        let s = language.strings();
        match self {
            Self::General => s.settings_section_general,
            Self::Search => s.settings_section_search,
            Self::AddressBar => s.settings_section_address_bar,
            Self::TabsAndPanels => s.settings_section_tabs,
            Self::Sites => s.settings_section_sites,
            Self::Shortcuts => s.settings_section_shortcuts,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InternalPage {
    NewTab,
    Bookmarks(BookmarkId),
    History,
    Downloads,
    Extensions,
    Settings(SettingsSection),
    About,
    Credits,
}

impl InternalPage {
    pub const BOOKMARKS_ROOT: Self = Self::Bookmarks(BookmarkId::ROOT);
    pub const SETTINGS_DEFAULT: Self = Self::Settings(SettingsSection::General);

    #[must_use]
    pub const fn is_bookmarks(self) -> bool {
        matches!(self, Self::Bookmarks(_))
    }

    #[must_use]
    pub const fn bookmarks_folder(self) -> Option<BookmarkId> {
        match self {
            Self::Bookmarks(id) => Some(id),
            _ => None,
        }
    }

    #[must_use]
    pub const fn is_settings(self) -> bool {
        matches!(self, Self::Settings(_))
    }

    #[must_use]
    pub const fn settings_section(self) -> Option<SettingsSection> {
        match self {
            Self::Settings(section) => Some(section),
            _ => None,
        }
    }

    #[must_use]
    pub fn parse(url: &str) -> Option<Self> {
        let trimmed = url.trim().trim_end_matches('/');
        if trimmed.eq_ignore_ascii_case("vetra://newtab") {
            Some(Self::NewTab)
        } else if trimmed.eq_ignore_ascii_case("vetra://bookmarks") {
            Some(Self::BOOKMARKS_ROOT)
        } else if trimmed
            .get(.."vetra://bookmarks/".len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("vetra://bookmarks/"))
        {
            let rest = trimmed["vetra://bookmarks/".len()..]
                .trim()
                .trim_matches('/');
            let folder_id = rest
                .parse::<u64>()
                .ok()
                .map_or(BookmarkId::ROOT, BookmarkId);
            Some(Self::Bookmarks(folder_id))
        } else if trimmed.eq_ignore_ascii_case("vetra://history") {
            Some(Self::History)
        } else if trimmed.eq_ignore_ascii_case("vetra://downloads") {
            Some(Self::Downloads)
        } else if trimmed.eq_ignore_ascii_case("vetra://extensions") {
            Some(Self::Extensions)
        } else if trimmed.eq_ignore_ascii_case("vetra://settings") {
            Some(Self::Settings(SettingsSection::General))
        } else if trimmed
            .get(.."vetra://settings/".len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("vetra://settings/"))
        {
            let rest = &trimmed["vetra://settings/".len()..];
            let section = SettingsSection::parse_slug(rest).unwrap_or_default();
            Some(Self::Settings(section))
        } else if trimmed.eq_ignore_ascii_case("vetra://about") {
            Some(Self::About)
        } else if trimmed.eq_ignore_ascii_case("vetra://credits")
            || trimmed.eq_ignore_ascii_case("vetra://licenses")
        {
            Some(Self::Credits)
        } else {
            None
        }
    }

    #[must_use]
    pub fn url(self) -> Cow<'static, str> {
        match self {
            Self::NewTab => Cow::Borrowed("vetra://newtab"),
            Self::Bookmarks(folder_id) if folder_id.is_root() => Cow::Borrowed("vetra://bookmarks"),
            Self::Bookmarks(folder_id) => Cow::Owned(format!("vetra://bookmarks/{}", folder_id.0)),
            Self::History => Cow::Borrowed("vetra://history"),
            Self::Downloads => Cow::Borrowed("vetra://downloads"),
            Self::Extensions => Cow::Borrowed("vetra://extensions"),
            Self::Settings(section) => Cow::Borrowed(section.url()),
            Self::About => Cow::Borrowed("vetra://about"),
            Self::Credits => Cow::Borrowed("vetra://credits"),
        }
    }

    #[must_use]
    pub fn title(self) -> String {
        self.title_in(Language::English)
    }

    #[must_use]
    pub fn title_in(self, language: Language) -> String {
        let s = language.strings();
        match self {
            Self::NewTab => s.new_tab.to_string(),
            Self::Bookmarks(_) => s.bookmarks_title.to_string(),
            Self::History => s.history_title.to_string(),
            Self::Downloads => s.downloads_title.to_string(),
            Self::Extensions => s.extensions_title.to_string(),
            Self::Settings(section) => {
                format!("{} \u{2014} {}", s.settings_title, section.title(language))
            }
            Self::About => s.menu_about.to_string(),
            Self::Credits => s.credits_tab_title.to_string(),
        }
    }
}

#[must_use]
pub fn strip_view_source_prefix(url: &str) -> Option<&str> {
    const PREFIX: &str = "view-source:";
    let trimmed = url.trim();
    trimmed
        .get(..PREFIX.len())
        .filter(|prefix| prefix.eq_ignore_ascii_case(PREFIX))
        .map(|_| &trimmed[PREFIX.len()..])
}
