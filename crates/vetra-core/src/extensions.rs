use serde::{Deserialize, Serialize};

/// Static metadata for an installed browser extension.
#[expect(
    clippy::struct_excessive_bools,
    reason = "flat extension metadata mirror from Chromium ExtensionRegistry"
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub enabled: bool,
    pub terminated: bool,
    pub is_unpacked: bool,
    pub has_action: bool,
    pub incognito_enabled: bool,
    pub options_url: String,
    pub install_path: String,
}

/// Per-tab (or default-tab) state of an extension's toolbar action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionActionState {
    pub extension_id: String,
    pub title: String,
    pub visible: bool,
    pub badge_text: String,
    /// ARGB `0xAARRGGBB` when explicitly set with alpha > 0.
    pub badge_bg_color: Option<u32>,
    /// ARGB `0xAARRGGBB` when explicitly set with alpha > 0.
    pub badge_text_color: Option<u32>,
    pub popup_url: String,
}

/// Outcome returned by clicking an extension's toolbar action on a tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtensionActionClickResult {
    None,
    ShowPopup { popup_url: String },
    ToggleSidePanel,
}

/// Parses a `#AARRGGBB` hex string (as returned by Chromium `SkColor`) into an ARGB `u32`.
/// Returns `None` for empty strings, invalid hex, or fully transparent (`alpha == 0`) colors.
#[must_use]
pub fn parse_argb_hex(raw: &str) -> Option<u32> {
    let hex = raw.trim().strip_prefix('#')?;
    if hex.len() != 8 {
        return None;
    }
    let argb = u32::from_str_radix(hex, 16).ok()?;
    let alpha = (argb >> 24) & 0xFF;
    if alpha == 0 { None } else { Some(argb) }
}

/// Parses a comma-separated list of pinned extension IDs from `settings.cfg`.
#[must_use]
pub fn parse_pinned_extensions_csv(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in raw.split(',') {
        let id = part.trim();
        if !id.is_empty() && !out.iter().any(|existing| existing == id) {
            out.push(id.to_string());
        }
    }
    out
}

/// Serializes pinned extension IDs for `settings.cfg`.
#[must_use]
pub fn serialize_pinned_extensions_csv(ids: &[String]) -> String {
    ids.iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_argb_hex_handles_opaque_transparent_and_invalid() {
        assert_eq!(parse_argb_hex("#ff1a73e8"), Some(0xFF1A_73E8));
        assert_eq!(parse_argb_hex("#80FFFFFF"), Some(0x80FF_FFFF));
        assert_eq!(parse_argb_hex("#00000000"), None);
        assert_eq!(parse_argb_hex("#00ff0000"), None);
        assert_eq!(parse_argb_hex(""), None);
        assert_eq!(parse_argb_hex("#123456"), None);
        assert_eq!(parse_argb_hex("zzzzzzzz"), None);
    }

    #[test]
    fn pinned_extensions_csv_roundtrips_and_deduplicates() {
        let parsed = parse_pinned_extensions_csv(" abc , def,abc, , ghi ");
        assert_eq!(parsed, vec!["abc", "def", "ghi"]);
        assert_eq!(serialize_pinned_extensions_csv(&parsed), "abc,def,ghi");
        assert_eq!(parse_pinned_extensions_csv("  "), Vec::<String>::new());
    }
}
