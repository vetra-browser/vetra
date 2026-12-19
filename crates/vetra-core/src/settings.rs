use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    pub auto_hide_tabs: bool,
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
                if key == "auto_hide_tabs"
                    && let Ok(parsed) = parse_bool(value)
                {
                    settings.auto_hide_tabs = parsed;
                }
            }
        }
        settings
    }

    pub fn serialize(&self) -> String {
        format!("auto_hide_tabs = {}\n", self.auto_hide_tabs)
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

    #[test]
    fn defaults_to_auto_hide_disabled() {
        let settings = AppSettings::default();
        assert!(!settings.auto_hide_tabs);
    }

    #[test]
    fn round_trips_settings_text() {
        let enabled = AppSettings {
            auto_hide_tabs: true,
        };
        assert_eq!(AppSettings::parse(&enabled.serialize()), enabled);

        let disabled = AppSettings {
            auto_hide_tabs: false,
        };
        assert_eq!(AppSettings::parse(&disabled.serialize()), disabled);
    }

    #[test]
    fn parses_comments_whitespace_and_ignores_unknown_keys() {
        let raw = "\n# Vetra settings\nunknown = 123\n  auto_hide_tabs = TRUE  \n";
        let settings = AppSettings::parse(raw);
        assert!(settings.auto_hide_tabs);

        let invalid = "auto_hide_tabs = maybe\n";
        assert!(!AppSettings::parse(invalid).auto_hide_tabs);
    }
}
