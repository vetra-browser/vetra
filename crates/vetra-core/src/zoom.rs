use crate::permissions::normalize_permission_origin;
use crate::url::strip_view_source_prefix;

pub const DEFAULT_PAGE_ZOOM_PERCENT: u16 = 100;
pub const MIN_PAGE_ZOOM_PERCENT: u16 = 25;
pub const MAX_PAGE_ZOOM_PERCENT: u16 = 500;

pub const PAGE_ZOOM_PRESETS: &[u16] = &[
    25, 33, 50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300, 400, 500,
];

#[must_use]
pub fn clamp_page_zoom_percent(percent: u16) -> u16 {
    percent.clamp(MIN_PAGE_ZOOM_PERCENT, MAX_PAGE_ZOOM_PERCENT)
}

#[must_use]
pub const fn can_step_page_zoom_in(current: u16) -> bool {
    current < MAX_PAGE_ZOOM_PERCENT
}

#[must_use]
pub const fn can_step_page_zoom_out(current: u16) -> bool {
    current > MIN_PAGE_ZOOM_PERCENT
}

#[must_use]
pub fn step_page_zoom_in(current: u16) -> u16 {
    PAGE_ZOOM_PRESETS
        .iter()
        .copied()
        .find(|&p| p > current)
        .unwrap_or(MAX_PAGE_ZOOM_PERCENT)
}

#[must_use]
pub fn step_page_zoom_out(current: u16) -> u16 {
    PAGE_ZOOM_PRESETS
        .iter()
        .rev()
        .copied()
        .find(|&p| p < current)
        .unwrap_or(MIN_PAGE_ZOOM_PERCENT)
}

#[must_use]
pub fn zoom_percent_to_cef_level(percent: u16) -> f64 {
    let clamped = clamp_page_zoom_percent(percent);
    if clamped == DEFAULT_PAGE_ZOOM_PERCENT {
        0.0
    } else {
        let factor = f64::from(clamped) / 100.0;
        factor.ln() / 1.2_f64.ln()
    }
}

#[must_use]
pub fn cef_level_to_zoom_percent(level: f64) -> u16 {
    if !level.is_finite() {
        return DEFAULT_PAGE_ZOOM_PERCENT;
    }
    let raw_pct = 100.0 * 1.2_f64.powf(level);
    if !raw_pct.is_finite() {
        return DEFAULT_PAGE_ZOOM_PERCENT;
    }
    for &preset in PAGE_ZOOM_PRESETS {
        if (raw_pct - f64::from(preset)).abs() <= 0.6 {
            return preset;
        }
    }
    crate::num::i32_to_u16(crate::num::f64_to_i32(raw_pct.round()).clamp(
        i32::from(MIN_PAGE_ZOOM_PERCENT),
        i32::from(MAX_PAGE_ZOOM_PERCENT),
    ))
}

#[must_use]
pub fn format_zoom_percent(percent: u16) -> String {
    format!("{}%", clamp_page_zoom_percent(percent))
}

#[must_use]
pub fn resolve_zoom_origin(url: &str) -> Option<String> {
    let inner = strip_view_source_prefix(url).unwrap_or(url);
    normalize_permission_origin(inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_through_standard_zoom_presets_and_clamps_at_bounds() {
        assert_eq!(step_page_zoom_in(100), 110);
        assert_eq!(step_page_zoom_in(110), 125);
        assert_eq!(step_page_zoom_in(400), 500);
        assert_eq!(step_page_zoom_in(500), 500);
        assert!(!can_step_page_zoom_in(500));

        assert_eq!(step_page_zoom_out(100), 90);
        assert_eq!(step_page_zoom_out(90), 80);
        assert_eq!(step_page_zoom_out(33), 25);
        assert_eq!(step_page_zoom_out(25), 25);
        assert!(!can_step_page_zoom_out(25));

        // Arbitrary values snap to next/previous preset.
        assert_eq!(step_page_zoom_in(115), 125);
        assert_eq!(step_page_zoom_out(115), 110);
        assert_eq!(clamp_page_zoom_percent(10), 25);
        assert_eq!(clamp_page_zoom_percent(999), 500);
    }

    #[test]
    fn converts_between_zoom_percent_and_chromium_cef_zoom_level() {
        assert_eq!(zoom_percent_to_cef_level(100), 0.0);
        assert_eq!(cef_level_to_zoom_percent(0.0), 100);
        assert_eq!(cef_level_to_zoom_percent(f64::NAN), 100);

        for &preset in PAGE_ZOOM_PRESETS {
            let level = zoom_percent_to_cef_level(preset);
            let roundtrip = cef_level_to_zoom_percent(level);
            assert_eq!(
                roundtrip, preset,
                "preset {preset}% (level {level}) should roundtrip cleanly"
            );
        }
        // Chromium 1.2^1 = 120%, 1.2^-1 = 83.33% -> non-preset values round cleanly.
        assert_eq!(cef_level_to_zoom_percent(1.0), 120);
    }

    #[test]
    fn resolves_zoom_origin_for_http_https_and_view_source_only() {
        assert_eq!(
            resolve_zoom_origin("https://Example.COM:443/docs?a=1"),
            Some("https://example.com".to_string())
        );
        assert_eq!(
            resolve_zoom_origin("http://127.0.0.1:8080/page"),
            Some("http://127.0.0.1:8080".to_string())
        );
        assert_eq!(
            resolve_zoom_origin("view-source:https://developer.mozilla.org/en-US/"),
            Some("https://developer.mozilla.org".to_string())
        );
        assert_eq!(resolve_zoom_origin("vetra://settings/sites"), None);
        assert_eq!(resolve_zoom_origin("about:blank"), None);
    }
}
