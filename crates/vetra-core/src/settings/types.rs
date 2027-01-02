use serde::{Deserialize, Serialize};

pub const DEFAULT_TAB_MIN_WIDTH_PX: u16 = 80;
pub const DEFAULT_TAB_MAX_WIDTH_PX: u16 = 240;
pub const TAB_MIN_WIDTH_LOWER_PX: u16 = 34;
pub const TAB_MIN_WIDTH_UPPER_PX: u16 = TAB_MAX_WIDTH_UPPER_PX;
pub const TAB_MAX_WIDTH_LOWER_PX: u16 = 34;
pub const TAB_MAX_WIDTH_UPPER_PX: u16 = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TabMinWidth {
    Auto,
    Fixed,
    Px(u16),
}

impl Default for TabMinWidth {
    fn default() -> Self {
        Self::Px(DEFAULT_TAB_MIN_WIDTH_PX)
    }
}

impl TabMinWidth {
    #[must_use]
    pub fn resolve_px(self, theme_floor_px: u16, max_width_px: u16) -> u16 {
        let floor = theme_floor_px.clamp(TAB_MIN_WIDTH_LOWER_PX, TAB_MAX_WIDTH_UPPER_PX);
        let upper = max_width_px.clamp(floor, TAB_MIN_WIDTH_UPPER_PX.max(floor));
        match self {
            Self::Auto => floor,
            Self::Fixed => upper,
            Self::Px(px) => px.clamp(floor, upper),
        }
    }
}

pub const MAX_PANELS_PER_EDGE: usize = 4;
pub const SIDE_PANEL_DEFAULT_WIDTH_PX: u16 = 240;
pub const SIDE_PANEL_MIN_WIDTH_PX: u16 = 180;
pub const SIDE_PANEL_MAX_WIDTH_PX: u16 = 420;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum PanelEdge {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}

impl PanelEdge {
    pub const ALL: [Self; 4] = [Self::Top, Self::Bottom, Self::Left, Self::Right];

    #[must_use]
    pub const fn config_key(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Bottom => "bottom",
            Self::Left => "left",
            Self::Right => "right",
        }
    }

    #[must_use]
    pub fn parse_config_key(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "top" => Some(Self::Top),
            "bottom" => Some(Self::Bottom),
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            _ => None,
        }
    }

    #[must_use]
    pub const fn is_horizontal(self) -> bool {
        matches!(self, Self::Top | Self::Bottom)
    }

    #[must_use]
    pub const fn is_vertical(self) -> bool {
        !self.is_horizontal()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolbarItem {
    TabStrip,
    Back,
    Forward,
    Reload,
    AddressBar,
    BookmarksBar,
    Extensions,
    History,
    Downloads,
    Menu,
    WindowControls,
    Separator,
    Spacer,
    FlexibleSpacer,
}

impl ToolbarItem {
    pub const ALL_ITEMS: [Self; 14] = [
        Self::TabStrip,
        Self::Back,
        Self::Forward,
        Self::Reload,
        Self::AddressBar,
        Self::BookmarksBar,
        Self::Extensions,
        Self::History,
        Self::Downloads,
        Self::Menu,
        Self::WindowControls,
        Self::Separator,
        Self::Spacer,
        Self::FlexibleSpacer,
    ];

    pub const DEFAULT_TAB_BAR_ORDER: [Self; 2] = [Self::TabStrip, Self::WindowControls];

    pub const DEFAULT_ORDER: [Self; 8] = [
        Self::Back,
        Self::Forward,
        Self::Reload,
        Self::AddressBar,
        Self::Extensions,
        Self::Downloads,
        Self::Menu,
        Self::Spacer,
    ];

    #[must_use]
    pub const fn is_repeatable(self) -> bool {
        matches!(self, Self::Spacer | Self::FlexibleSpacer | Self::Separator)
    }

    #[must_use]
    pub const fn config_key(self) -> &'static str {
        match self {
            Self::TabStrip => "tab_strip",
            Self::Back => "back",
            Self::Forward => "forward",
            Self::Reload => "reload",
            Self::AddressBar => "address_bar",
            Self::BookmarksBar => "bookmarks_bar",
            Self::Extensions => "extensions",
            Self::History => "history",
            Self::Downloads => "downloads",
            Self::Menu => "menu",
            Self::WindowControls => "window_controls",
            Self::Separator => "separator",
            Self::Spacer => "spacer",
            Self::FlexibleSpacer => "flexible_spacer",
        }
    }

    #[must_use]
    pub fn from_config_key(key: &str) -> Option<Self> {
        match key.trim().to_ascii_lowercase().as_str() {
            "tab_strip" | "tab-strip" | "tabs" => Some(Self::TabStrip),
            "back" => Some(Self::Back),
            "forward" => Some(Self::Forward),
            "reload" => Some(Self::Reload),
            "address_bar" | "address-bar" | "address" => Some(Self::AddressBar),
            "bookmarks_bar" | "bookmarks-bar" | "bookmarks" => Some(Self::BookmarksBar),
            "extensions" | "extension" => Some(Self::Extensions),
            "history" => Some(Self::History),
            "downloads" | "download" => Some(Self::Downloads),
            "menu" => Some(Self::Menu),
            "window_controls" | "window-controls" => Some(Self::WindowControls),
            "separator" | "divider" => Some(Self::Separator),
            "spacer" | "space" => Some(Self::Spacer),
            "flexible_spacer" | "flexible-spacer" | "flex_spacer" | "flex-spacer" => {
                Some(Self::FlexibleSpacer)
            }
            _ => None,
        }
    }

    #[must_use]
    pub fn default_tab_bar_order() -> Vec<Self> {
        Self::DEFAULT_TAB_BAR_ORDER.to_vec()
    }

    #[must_use]
    pub fn default_order() -> Vec<Self> {
        Self::DEFAULT_ORDER.to_vec()
    }

    pub fn parse_raw_list(raw: &str) -> Vec<Self> {
        raw.split(',').filter_map(Self::from_config_key).collect()
    }

    /// Parses a comma-separated order list, deduplicating entries and appending
    /// any missing default url-bar items so no control can become permanently unreachable.
    #[must_use]
    pub fn parse_order(raw: &str) -> Vec<Self> {
        let mut items = Vec::with_capacity(Self::DEFAULT_ORDER.len());
        for item in Self::parse_raw_list(raw) {
            if item != Self::TabStrip && !items.contains(&item) {
                items.push(item);
            }
        }
        for &default_item in &Self::DEFAULT_ORDER {
            if !items.contains(&default_item) {
                items.push(default_item);
            }
        }
        items
    }

    #[must_use]
    pub fn format_order(items: &[Self]) -> String {
        items
            .iter()
            .map(|item| item.config_key())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChromePanelConfig {
    pub id: String,
    pub edge: PanelEdge,
    pub auto_hide: bool,
    pub items: Vec<ToolbarItem>,
    #[serde(default)]
    pub width_px: Option<u16>,
    #[serde(default)]
    pub full_height: bool,
}

impl ChromePanelConfig {
    #[must_use]
    pub fn resolved_width_px(&self) -> u16 {
        self.width_px
            .unwrap_or(SIDE_PANEL_DEFAULT_WIDTH_PX)
            .clamp(SIDE_PANEL_MIN_WIDTH_PX, SIDE_PANEL_MAX_WIDTH_PX)
    }

    pub fn set_width_px(&mut self, width: u16) {
        self.width_px = Some(width.clamp(SIDE_PANEL_MIN_WIDTH_PX, SIDE_PANEL_MAX_WIDTH_PX));
    }

    #[must_use]
    pub fn default_panels() -> Vec<Self> {
        vec![
            Self {
                id: "tab-bar".to_string(),
                edge: PanelEdge::Top,
                auto_hide: false,
                items: ToolbarItem::default_tab_bar_order(),
                width_px: None,
                full_height: false,
            },
            Self {
                id: "url-bar".to_string(),
                edge: PanelEdge::Top,
                auto_hide: false,
                items: ToolbarItem::default_order(),
                width_px: None,
                full_height: false,
            },
            Self {
                id: "bookmarks-bar".to_string(),
                edge: PanelEdge::Top,
                auto_hide: false,
                items: vec![ToolbarItem::BookmarksBar],
                width_px: None,
                full_height: false,
            },
        ]
    }

    #[must_use]
    pub fn sanitize_id(raw: &str) -> String {
        raw.trim()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .map(|c| c.to_ascii_lowercase())
            .collect()
    }

    #[must_use]
    pub fn serialize_line(&self) -> String {
        let mode = if self.auto_hide { "auto_hide" } else { "fixed" };
        let base = format!(
            "{} | {} | {} | {}",
            self.edge.config_key(),
            self.id,
            mode,
            ToolbarItem::format_order(&self.items)
        );
        if self.edge.is_vertical() {
            let mut extras: Vec<String> = Vec::new();
            if let Some(w) = self.width_px {
                let clamped = w.clamp(SIDE_PANEL_MIN_WIDTH_PX, SIDE_PANEL_MAX_WIDTH_PX);
                extras.push(format!("width={clamped}"));
            }
            if self.full_height {
                extras.push("full_height".to_string());
            }
            if !extras.is_empty() {
                return format!("{base} | {}", extras.join(", "));
            }
        }
        base
    }

    #[must_use]
    pub fn parse_line(raw: &str) -> Option<Self> {
        let mut parts = raw.splitn(5, '|').map(str::trim);
        let edge = PanelEdge::parse_config_key(parts.next()?)?;
        let id = Self::sanitize_id(parts.next()?);
        let mode_raw = parts.next()?;
        let items_raw = parts.next().unwrap_or("");
        let extra_raw = parts.next().unwrap_or("");
        let auto_hide = matches!(
            mode_raw.to_ascii_lowercase().as_str(),
            "auto_hide" | "auto-hide" | "true" | "1"
        );
        let items = ToolbarItem::parse_raw_list(items_raw);
        let mut width_px = None;
        let mut full_height = false;
        if edge.is_vertical() {
            for token in extra_raw
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                if let Some(w_raw) = token
                    .strip_prefix("width=")
                    .or_else(|| token.strip_prefix("width:"))
                {
                    if let Ok(w) = w_raw.trim().parse::<u16>() {
                        width_px = Some(w.clamp(SIDE_PANEL_MIN_WIDTH_PX, SIDE_PANEL_MAX_WIDTH_PX));
                    }
                } else if matches!(
                    token.to_ascii_lowercase().as_str(),
                    "full_height" | "full-height" | "full_height=true" | "full_height=1"
                ) {
                    full_height = true;
                }
            }
        }
        Some(Self {
            id,
            edge,
            auto_hide,
            items,
            width_px,
            full_height,
        })
    }

    /// Reconciles a panel list: enforces per-edge limits (`MAX_PANELS_PER_EDGE`),
    /// guarantees unique non-empty panel IDs, deduplicates non-repeatable toolbar
    /// items across all panels, and ensures at least one panel exists.
    pub fn reconcile_panel_list(panels: &mut Vec<Self>) {
        let mut edge_counts = [0usize; 4];
        panels.retain(|panel| {
            let slot = match panel.edge {
                PanelEdge::Top => 0,
                PanelEdge::Bottom => 1,
                PanelEdge::Left => 2,
                PanelEdge::Right => 3,
            };
            if edge_counts[slot] >= MAX_PANELS_PER_EDGE {
                false
            } else {
                edge_counts[slot] += 1;
                true
            }
        });

        let mut used_ids: Vec<String> = Vec::with_capacity(panels.len());
        let mut next_num: usize = 1;
        for panel in panels.iter_mut() {
            let clean = Self::sanitize_id(&panel.id);
            if clean.is_empty() || used_ids.contains(&clean) {
                loop {
                    let candidate = format!("panel-{next_num}");
                    next_num += 1;
                    if !used_ids.contains(&candidate) {
                        panel.id = candidate;
                        break;
                    }
                }
            } else {
                panel.id = clean;
            }
            used_ids.push(panel.id.clone());
        }

        let mut seen_items = Vec::with_capacity(ToolbarItem::ALL_ITEMS.len());
        for panel in panels.iter_mut() {
            if panel.edge.is_horizontal() {
                panel.width_px = None;
            } else if let Some(w) = panel.width_px {
                panel.width_px = Some(w.clamp(SIDE_PANEL_MIN_WIDTH_PX, SIDE_PANEL_MAX_WIDTH_PX));
            }
            panel.items.retain(|item| {
                if item.is_repeatable() {
                    return true;
                }
                if seen_items.contains(item) {
                    false
                } else {
                    seen_items.push(*item);
                    true
                }
            });
        }

        if panels.is_empty() {
            *panels = Self::default_panels();
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum WindowControlsSide {
    #[default]
    Right,
    Left,
}

impl WindowControlsSide {
    #[must_use]
    pub fn config_key(self) -> &'static str {
        match self {
            Self::Right => "right",
            Self::Left => "left",
        }
    }

    #[must_use]
    pub fn parse_config_key(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "right" => Some(Self::Right),
            "left" => Some(Self::Left),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CloseTabActivation {
    #[default]
    Right,
    Left,
    RecentlyUsed,
}

impl CloseTabActivation {
    pub const ALL: [Self; 3] = [Self::Right, Self::Left, Self::RecentlyUsed];

    #[must_use]
    pub const fn config_key(self) -> &'static str {
        match self {
            Self::Right => "right",
            Self::Left => "left",
            Self::RecentlyUsed => "recently_used",
        }
    }

    #[must_use]
    pub fn parse_config_key(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "right" | "next" | "below" => Some(Self::Right),
            "left" | "prev" | "previous" | "above" => Some(Self::Left),
            "recently_used" | "recently-used" | "mru" | "last_active" | "last-active" => {
                Some(Self::RecentlyUsed)
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TabAudioIconPosition {
    #[default]
    LeftOfCloseButton,
    RightOfSiteIcon,
}

impl TabAudioIconPosition {
    pub const ALL: [Self; 2] = [Self::LeftOfCloseButton, Self::RightOfSiteIcon];

    #[must_use]
    pub const fn config_key(self) -> &'static str {
        match self {
            Self::LeftOfCloseButton => "left_of_close",
            Self::RightOfSiteIcon => "right_of_icon",
        }
    }

    #[must_use]
    pub fn parse_config_key(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "left_of_close" | "left-of-close" | "before_close" | "before-close" => {
                Some(Self::LeftOfCloseButton)
            }
            "right_of_icon" | "right-of-icon" | "after_icon" | "after-icon" => {
                Some(Self::RightOfSiteIcon)
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FindBarPosition {
    TopLeft,
    TopCenter,
    #[default]
    TopRight,
}

impl FindBarPosition {
    pub const ALL: [Self; 3] = [Self::TopLeft, Self::TopCenter, Self::TopRight];

    #[must_use]
    pub const fn config_key(self) -> &'static str {
        match self {
            Self::TopLeft => "top_left",
            Self::TopCenter => "top_center",
            Self::TopRight => "top_right",
        }
    }

    #[must_use]
    pub fn parse_config_key(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "top_left" | "top-left" | "left" => Some(Self::TopLeft),
            "top_center" | "top-center" | "center" => Some(Self::TopCenter),
            "top_right" | "top-right" | "right" => Some(Self::TopRight),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BookmarksBarDisplayMode {
    #[default]
    IconAndTitle,
    IconOnly,
}

impl BookmarksBarDisplayMode {
    pub const ALL: [Self; 2] = [Self::IconAndTitle, Self::IconOnly];

    #[must_use]
    pub const fn config_key(self) -> &'static str {
        match self {
            Self::IconAndTitle => "icon_and_title",
            Self::IconOnly => "icon_only",
        }
    }

    #[must_use]
    pub fn parse_config_key(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "icon_and_title" | "icon-and-title" | "full" | "text" => Some(Self::IconAndTitle),
            "icon_only" | "icon-only" | "icons" | "compact" => Some(Self::IconOnly),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MenuButtonIcon {
    #[default]
    Bars,
    VerticalDots,
    HorizontalDots,
    Logo,
}

impl MenuButtonIcon {
    pub const ALL: [Self; 4] = [
        Self::Bars,
        Self::VerticalDots,
        Self::HorizontalDots,
        Self::Logo,
    ];

    #[must_use]
    pub const fn config_key(self) -> &'static str {
        match self {
            Self::Bars => "bars",
            Self::VerticalDots => "vertical_dots",
            Self::HorizontalDots => "horizontal_dots",
            Self::Logo => "logo",
        }
    }

    #[must_use]
    pub fn parse_config_key(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "bars" | "hamburger" | "lines" | "menu" => Some(Self::Bars),
            "vertical_dots" | "vertical-dots" | "dots_vertical" | "dots-vertical" | "kebab" => {
                Some(Self::VerticalDots)
            }
            "horizontal_dots" | "horizontal-dots" | "dots_horizontal" | "dots-horizontal"
            | "ellipsis" => Some(Self::HorizontalDots),
            "logo" | "brand" | "vetra" => Some(Self::Logo),
            _ => None,
        }
    }
}
