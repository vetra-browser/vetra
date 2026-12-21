use crate::i18n::Language;
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileHostOs {
    Windows,
    MacOs,
    LinuxOrOther,
}

impl ProfileHostOs {
    pub const fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::LinuxOrOther
        }
    }
}

fn non_empty_os_path(raw: Option<&OsStr>) -> Option<PathBuf> {
    let os_str = raw?;
    if os_str.is_empty() {
        return None;
    }
    if let Some(utf8) = os_str.to_str() {
        let trimmed = utf8.trim();
        if trimmed.is_empty() {
            return None;
        }
        return Some(PathBuf::from(trimmed));
    }
    Some(PathBuf::from(os_str))
}

pub fn resolve_profile_dir_from_env(
    os: ProfileHostOs,
    vetra_profile_dir: Option<&OsStr>,
    local_app_data: Option<&OsStr>,
    xdg_data_home: Option<&OsStr>,
    home_or_userprofile: Option<&OsStr>,
    fallback_cwd: &Path,
) -> PathBuf {
    if let Some(custom) = non_empty_os_path(vetra_profile_dir) {
        return custom;
    }

    match os {
        ProfileHostOs::Windows => {
            if let Some(local) = non_empty_os_path(local_app_data) {
                return local.join("Vetra").join("profile");
            }
            if let Some(user_dir) = non_empty_os_path(home_or_userprofile) {
                return user_dir
                    .join("AppData")
                    .join("Local")
                    .join("Vetra")
                    .join("profile");
            }
        }
        ProfileHostOs::MacOs => {
            if let Some(home) = non_empty_os_path(home_or_userprofile) {
                return home
                    .join("Library")
                    .join("Application Support")
                    .join("Vetra")
                    .join("profile");
            }
        }
        ProfileHostOs::LinuxOrOther => {
            if let Some(xdg) = non_empty_os_path(xdg_data_home) {
                return xdg.join("vetra").join("profile");
            }
            if let Some(home) = non_empty_os_path(home_or_userprofile) {
                return home
                    .join(".local")
                    .join("share")
                    .join("vetra")
                    .join("profile");
            }
        }
    }

    fallback_cwd.join("profile")
}

pub fn default_profile_dir() -> PathBuf {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    resolve_profile_dir_from_env(
        ProfileHostOs::current(),
        std::env::var_os("VETRA_PROFILE_DIR").as_deref(),
        std::env::var_os("LOCALAPPDATA").as_deref(),
        std::env::var_os("XDG_DATA_HOME").as_deref(),
        home.as_deref(),
        &cwd,
    )
}

pub const DEFAULT_TAB_MIN_WIDTH_PX: u16 = 80;
pub const DEFAULT_TAB_MAX_WIDTH_PX: u16 = 240;
pub const TAB_MIN_WIDTH_LOWER_PX: u16 = 34;
pub const TAB_MIN_WIDTH_UPPER_PX: u16 = 240;
pub const TAB_MAX_WIDTH_LOWER_PX: u16 = 34;
pub const TAB_MAX_WIDTH_UPPER_PX: u16 = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TabMinWidth {
    Auto,
    Px(u16),
}

impl Default for TabMinWidth {
    fn default() -> Self {
        Self::Px(DEFAULT_TAB_MIN_WIDTH_PX)
    }
}

impl TabMinWidth {
    pub fn resolve_px(self, theme_floor_px: u16) -> u16 {
        let floor = theme_floor_px.clamp(TAB_MIN_WIDTH_LOWER_PX, TAB_MAX_WIDTH_UPPER_PX);
        let upper = TAB_MIN_WIDTH_UPPER_PX.max(floor);
        match self {
            Self::Auto => floor,
            Self::Px(px) => px.clamp(floor, upper),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    pub language: Language,
    pub animations: bool,
    pub auto_hide_tabs: bool,
    pub restore_previous_tabs: bool,
    pub auto_load_unloaded_tabs: bool,
    pub tab_min_width: TabMinWidth,
    pub tab_max_width_px: u16,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: Language::default(),
            animations: true,
            auto_hide_tabs: false,
            restore_previous_tabs: true,
            auto_load_unloaded_tabs: true,
            tab_min_width: TabMinWidth::default(),
            tab_max_width_px: DEFAULT_TAB_MAX_WIDTH_PX,
        }
    }
}

impl AppSettings {
    pub fn load_from_file(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(content) => Self::parse(&content),
            Err(_) => Self::default(),
        }
    }

    pub fn save_to_file(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(path, self.serialize())
    }

    pub fn parse(content: &str) -> Self {
        let mut settings = Self::default();
        for raw_line in content.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((key, value)) = line.split_once('=') {
                let key = key.trim();
                let value = value.trim();
                if key == "language" {
                    if let Some(lang) = Language::parse(value) {
                        settings.language = lang;
                    }
                } else if key == "animations"
                    && let Ok(parsed) = parse_bool(value)
                {
                    settings.animations = parsed;
                } else if key == "auto_hide_tabs"
                    && let Ok(parsed) = parse_bool(value)
                {
                    settings.auto_hide_tabs = parsed;
                } else if key == "restore_previous_tabs"
                    && let Ok(parsed) = parse_bool(value)
                {
                    settings.restore_previous_tabs = parsed;
                } else if key == "auto_load_unloaded_tabs"
                    && let Ok(parsed) = parse_bool(value)
                {
                    settings.auto_load_unloaded_tabs = parsed;
                } else if key == "tab_min_width" {
                    if value.eq_ignore_ascii_case("auto") {
                        settings.tab_min_width = TabMinWidth::Auto;
                    } else if let Ok(parsed) = value.parse::<i32>() {
                        settings.tab_min_width =
                            if parsed <= 0 {
                                TabMinWidth::Auto
                            } else {
                                TabMinWidth::Px(parsed.clamp(
                                    TAB_MIN_WIDTH_LOWER_PX as i32,
                                    TAB_MIN_WIDTH_UPPER_PX as i32,
                                ) as u16)
                            };
                    }
                } else if key == "tab_max_width"
                    && let Ok(parsed) = value.parse::<i32>()
                {
                    settings.tab_max_width_px = parsed
                        .clamp(TAB_MAX_WIDTH_LOWER_PX as i32, TAB_MAX_WIDTH_UPPER_PX as i32)
                        as u16;
                }
            }
        }
        if let TabMinWidth::Px(min_px) = settings.tab_min_width
            && settings.tab_max_width_px < min_px
        {
            settings.tab_max_width_px = min_px;
        }
        settings
    }

    pub fn serialize(&self) -> String {
        let min_str = match self.tab_min_width {
            TabMinWidth::Auto => "auto".to_string(),
            TabMinWidth::Px(px) => px.to_string(),
        };
        format!(
            "language = {}\nanimations = {}\nauto_hide_tabs = {}\nrestore_previous_tabs = {}\nauto_load_unloaded_tabs = {}\ntab_min_width = {}\ntab_max_width = {}\n",
            self.language.code(),
            self.animations,
            self.auto_hide_tabs,
            self.restore_previous_tabs,
            self.auto_load_unloaded_tabs,
            min_str,
            self.tab_max_width_px,
        )
    }

    pub fn set_tab_min_width_px(&mut self, width_px: u16) {
        let clamped = width_px.clamp(TAB_MIN_WIDTH_LOWER_PX, TAB_MIN_WIDTH_UPPER_PX);
        self.tab_min_width = TabMinWidth::Px(clamped);
        if self.tab_max_width_px < clamped {
            self.tab_max_width_px = clamped.clamp(TAB_MAX_WIDTH_LOWER_PX, TAB_MAX_WIDTH_UPPER_PX);
        }
    }

    pub fn set_tab_min_width_with_floor_px(&mut self, width_px: u16, min_floor_px: u16) {
        let floor = min_floor_px.clamp(TAB_MIN_WIDTH_LOWER_PX, TAB_MAX_WIDTH_UPPER_PX);
        let upper = TAB_MIN_WIDTH_UPPER_PX.max(floor);
        let clamped = width_px.clamp(floor, upper);
        if clamped <= floor {
            self.tab_min_width = TabMinWidth::Auto;
            if self.tab_max_width_px < floor {
                self.tab_max_width_px = floor;
            }
        } else {
            self.tab_min_width = TabMinWidth::Px(clamped);
            if self.tab_max_width_px < clamped {
                self.tab_max_width_px = clamped.clamp(floor, TAB_MAX_WIDTH_UPPER_PX);
            }
        }
    }

    pub fn set_tab_max_width_px(&mut self, width_px: u16) {
        let clamped = width_px.clamp(TAB_MAX_WIDTH_LOWER_PX, TAB_MAX_WIDTH_UPPER_PX);
        self.tab_max_width_px = clamped;
        if let TabMinWidth::Px(cur_min) = self.tab_min_width
            && cur_min > clamped
        {
            self.tab_min_width =
                TabMinWidth::Px(clamped.clamp(TAB_MIN_WIDTH_LOWER_PX, TAB_MIN_WIDTH_UPPER_PX));
        }
    }

    pub fn set_tab_max_width_with_floor_px(&mut self, width_px: u16, min_floor_px: u16) {
        let floor = min_floor_px.clamp(TAB_MAX_WIDTH_LOWER_PX, TAB_MAX_WIDTH_UPPER_PX);
        let clamped = width_px.clamp(floor, TAB_MAX_WIDTH_UPPER_PX);
        self.tab_max_width_px = clamped;
        let min_upper = TAB_MIN_WIDTH_UPPER_PX.max(floor);
        if let TabMinWidth::Px(cur_min) = self.tab_min_width {
            if cur_min > clamped {
                if clamped <= floor {
                    self.tab_min_width = TabMinWidth::Auto;
                } else {
                    self.tab_min_width = TabMinWidth::Px(clamped.clamp(floor, min_upper));
                }
            } else if cur_min <= floor {
                self.tab_min_width = TabMinWidth::Auto;
            }
        }
    }
}

fn parse_bool(value: &str) -> Result<bool, ()> {
    if value.eq_ignore_ascii_case("true") || value == "1" {
        Ok(true)
    } else if value.eq_ignore_ascii_case("false") || value == "0" {
        Ok(false)
    } else {
        Err(())
    }
}

#[cfg(test)]
mod tests {
    use super::{AppSettings, ProfileHostOs, TabMinWidth, resolve_profile_dir_from_env};
    use crate::i18n::Language;
    use std::ffi::OsStr;
    use std::path::{Path, PathBuf};

    #[test]
    fn defaults_to_english_animations_enabled_auto_hide_disabled_and_restore_tabs_enabled() {
        let settings = AppSettings::default();
        assert_eq!(settings.language, Language::English);
        assert!(settings.animations);
        assert!(!settings.auto_hide_tabs);
        assert!(settings.restore_previous_tabs);
        assert!(settings.auto_load_unloaded_tabs);
        assert_eq!(settings.tab_min_width, TabMinWidth::Px(80));
        assert_eq!(settings.tab_max_width_px, 240);
    }

    #[test]
    fn round_trips_auto_load_unloaded_tabs_and_defaults_true_on_legacy_files() {
        let legacy = "language = ru\nrestore_previous_tabs = true\n";
        let parsed_legacy = AppSettings::parse(legacy);
        assert!(parsed_legacy.auto_load_unloaded_tabs);

        let mut custom = AppSettings::default();
        custom.auto_load_unloaded_tabs = false;
        let serialized = custom.serialize();
        assert!(serialized.contains("auto_load_unloaded_tabs = false\n"));
        assert_eq!(AppSettings::parse(&serialized), custom);
    }

    #[test]
    fn round_trips_settings_text() {
        let en_enabled = AppSettings {
            language: Language::English,
            animations: true,
            auto_hide_tabs: true,
            restore_previous_tabs: true,
            auto_load_unloaded_tabs: true,
            tab_min_width: TabMinWidth::Auto,
            tab_max_width_px: 280,
        };
        let en_text = en_enabled.serialize();
        assert!(en_text.contains("tab_min_width = auto\n"));
        assert_eq!(AppSettings::parse(&en_text), en_enabled);

        let ru_disabled = AppSettings {
            language: Language::Russian,
            animations: false,
            auto_hide_tabs: false,
            restore_previous_tabs: false,
            auto_load_unloaded_tabs: false,
            tab_min_width: TabMinWidth::Px(110),
            tab_max_width_px: 200,
        };
        assert_eq!(AppSettings::parse(&ru_disabled.serialize()), ru_disabled);
    }

    #[test]
    fn clamps_and_couples_tab_min_and_max_widths() {
        let legacy = "language = en\nanimations = true\n";
        let parsed_legacy = AppSettings::parse(legacy);
        assert_eq!(parsed_legacy.tab_min_width, TabMinWidth::Px(80));
        assert_eq!(parsed_legacy.tab_max_width_px, 240);

        let auto_upper = "tab_min_width = AUTO\ntab_max_width = 180\n";
        let parsed_auto = AppSettings::parse(auto_upper);
        assert_eq!(parsed_auto.tab_min_width, TabMinWidth::Auto);
        assert_eq!(parsed_auto.tab_min_width.resolve_px(57), 57);
        assert_eq!(parsed_auto.tab_min_width.resolve_px(66), 66);

        let out_of_bounds = "tab_min_width = 12\ntab_max_width = 999\n";
        let clamped = AppSettings::parse(out_of_bounds);
        assert_eq!(clamped.tab_min_width, TabMinWidth::Px(34));
        assert_eq!(clamped.tab_max_width_px, 400);

        let inverted = "tab_min_width = 190\ntab_max_width = 120\n";
        let normalized = AppSettings::parse(inverted);
        assert_eq!(normalized.tab_min_width, TabMinWidth::Px(190));
        assert_eq!(normalized.tab_max_width_px, 190);

        let mut s = AppSettings::default();
        s.set_tab_max_width_px(120);
        assert_eq!(s.tab_min_width, TabMinWidth::Px(80));
        assert_eq!(s.tab_max_width_px, 120);

        // Dragging min width past max width pushes max width up with it.
        s.set_tab_min_width_px(165);
        assert_eq!(s.tab_min_width, TabMinWidth::Px(165));
        assert_eq!(s.tab_max_width_px, 165);

        // Dragging max width below min width pushes min width down with it.
        s.set_tab_max_width_px(56);
        assert_eq!(s.tab_min_width, TabMinWidth::Px(56));
        assert_eq!(s.tab_max_width_px, 56);

        // Dragging min slider to or below the theme's adaptive floor switches into `TabMinWidth::Auto`
        // so subsequent theme edits (e.g. 74px -> 57px) follow the theme down automatically.
        s.set_tab_min_width_with_floor_px(74, 74);
        assert_eq!(s.tab_min_width, TabMinWidth::Auto);
        assert_eq!(s.tab_min_width.resolve_px(57), 57);
        assert_eq!(s.tab_max_width_px, 74);

        // Dragging 1px above the theme floor switches back to an explicit pixel width.
        s.set_tab_min_width_with_floor_px(75, 74);
        assert_eq!(s.tab_min_width, TabMinWidth::Px(75));

        s.set_tab_max_width_with_floor_px(60, 74);
        assert_eq!(s.tab_min_width, TabMinWidth::Auto);
        assert_eq!(s.tab_max_width_px, 74);

        s.set_tab_min_width_with_floor_px(250, 270);
        assert_eq!(s.tab_min_width, TabMinWidth::Auto);
        assert_eq!(s.tab_min_width.resolve_px(270), 270);
        assert_eq!(s.tab_max_width_px, 270);
    }

    #[test]
    fn parses_legacy_files_comments_whitespace_and_ignores_unknown_keys() {
        let legacy = "\n# Vetra settings\nunknown = 123\n  auto_hide_tabs = TRUE  \n";
        let settings = AppSettings::parse(legacy);
        assert_eq!(settings.language, Language::English);
        assert!(
            settings.animations,
            "legacy settings.cfg without animations must default to true"
        );
        assert!(settings.auto_hide_tabs);
        assert!(
            settings.restore_previous_tabs,
            "legacy settings.cfg without restore_previous_tabs must default to true"
        );

        let ru_raw =
            "language = RU\nanimations = 0\nauto_hide_tabs = 0\nrestore_previous_tabs = 0\n";
        let ru_settings = AppSettings::parse(ru_raw);
        assert_eq!(ru_settings.language, Language::Russian);
        assert!(!ru_settings.animations);
        assert!(!ru_settings.auto_hide_tabs);
        assert!(!ru_settings.restore_previous_tabs);

        let invalid = "language = klingon\nanimations = maybe\nauto_hide_tabs = maybe\nrestore_previous_tabs = maybe\n";
        let fallback = AppSettings::parse(invalid);
        assert_eq!(fallback.language, Language::English);
        assert!(fallback.animations);
        assert!(!fallback.auto_hide_tabs);
        assert!(fallback.restore_previous_tabs);
    }

    #[test]
    fn resolves_os_default_profile_dirs_and_vetra_profile_dir_override() {
        let cwd = Path::new("D:\\work");

        assert_eq!(
            resolve_profile_dir_from_env(
                ProfileHostOs::Windows,
                None,
                Some(OsStr::new("C:\\Users\\alexw\\AppData\\Local")),
                None,
                Some(OsStr::new("C:\\Users\\alexw")),
                cwd,
            ),
            PathBuf::from("C:\\Users\\alexw\\AppData\\Local")
                .join("Vetra")
                .join("profile")
        );

        assert_eq!(
            resolve_profile_dir_from_env(
                ProfileHostOs::Windows,
                Some(OsStr::new("   ")),
                None,
                None,
                Some(OsStr::new("C:\\Users\\alexw")),
                cwd,
            ),
            PathBuf::from("C:\\Users\\alexw")
                .join("AppData")
                .join("Local")
                .join("Vetra")
                .join("profile")
        );

        assert_eq!(
            resolve_profile_dir_from_env(
                ProfileHostOs::MacOs,
                None,
                None,
                None,
                Some(OsStr::new("/Users/alex")),
                cwd,
            ),
            PathBuf::from("/Users/alex")
                .join("Library")
                .join("Application Support")
                .join("Vetra")
                .join("profile")
        );

        assert_eq!(
            resolve_profile_dir_from_env(
                ProfileHostOs::LinuxOrOther,
                None,
                None,
                Some(OsStr::new("/home/alex/.xdg-data")),
                Some(OsStr::new("/home/alex")),
                cwd,
            ),
            PathBuf::from("/home/alex/.xdg-data")
                .join("vetra")
                .join("profile")
        );

        assert_eq!(
            resolve_profile_dir_from_env(
                ProfileHostOs::LinuxOrOther,
                None,
                None,
                None,
                Some(OsStr::new("/home/alex")),
                cwd,
            ),
            PathBuf::from("/home/alex")
                .join(".local")
                .join("share")
                .join("vetra")
                .join("profile")
        );

        assert_eq!(
            resolve_profile_dir_from_env(
                ProfileHostOs::Windows,
                Some(OsStr::new("D:\\portable\\my-profile")),
                Some(OsStr::new("C:\\Users\\alexw\\AppData\\Local")),
                None,
                Some(OsStr::new("C:\\Users\\alexw")),
                cwd,
            ),
            PathBuf::from("D:\\portable\\my-profile")
        );

        assert_eq!(
            resolve_profile_dir_from_env(ProfileHostOs::Windows, None, None, None, None, cwd),
            cwd.join("profile")
        );
    }
}
