use crate::i18n::Language;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    pub language: Language,
    pub animations: bool,
    pub auto_hide_tabs: bool,
    pub restore_previous_tabs: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: Language::default(),
            animations: true,
            auto_hide_tabs: false,
            restore_previous_tabs: true,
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
                }
            }
        }
        settings
    }

    pub fn serialize(&self) -> String {
        format!(
            "language = {}\nanimations = {}\nauto_hide_tabs = {}\nrestore_previous_tabs = {}\n",
            self.language.code(),
            self.animations,
            self.auto_hide_tabs,
            self.restore_previous_tabs
        )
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
    use super::AppSettings;
    use crate::i18n::Language;

    #[test]
    fn defaults_to_english_animations_enabled_auto_hide_disabled_and_restore_tabs_enabled() {
        let settings = AppSettings::default();
        assert_eq!(settings.language, Language::English);
        assert!(settings.animations);
        assert!(!settings.auto_hide_tabs);
        assert!(settings.restore_previous_tabs);
    }

    #[test]
    fn round_trips_settings_text() {
        let en_enabled = AppSettings {
            language: Language::English,
            animations: true,
            auto_hide_tabs: true,
            restore_previous_tabs: true,
        };
        assert_eq!(AppSettings::parse(&en_enabled.serialize()), en_enabled);

        let ru_disabled = AppSettings {
            language: Language::Russian,
            animations: false,
            auto_hide_tabs: false,
            restore_previous_tabs: false,
        };
        assert_eq!(AppSettings::parse(&ru_disabled.serialize()), ru_disabled);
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
}
