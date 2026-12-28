use super::DEFAULT_THEME_CSS;
use super::format::format_style_rules;
use super::legacy_themes::LEGACY_DEFAULT_THEMES;
use super::parser::parse_stylesheet;
use super::types::{
    Background, BorderSide, Color, Selector, StyleDeclaration, StyleError, StyleRule, StyleSheet,
    TransitionSpec,
};
use crate::storage::ensure_seeded_profile_file;
use std::path::Path;

pub(super) const USER_THEME_HEADER_PREFIX: &str = "/* Vetra user theme overrides";
const USER_THEME_HEADER: &str = "\
/* Vetra user theme overrides — edit live with hot-reload.\n\
 * The built-in default theme is always active and updates automatically with the browser.\n\
 * Write custom rules here or uncomment any block below to override specific properties.\n\
 */\n";
pub(super) const USER_THEME_REFERENCE_DIVIDER: &str =
    "/* --- Built-in default theme reference (commented out) --- */";
const LEGACY_SEEDED_THEME_PREFIX: &str = "/* Vetra default theme";

/// Parses user override CSS and layers it on top of `StyleSheet::default_theme()`.
///
/// # Errors
///
/// Returns [`StyleError`] if parsing `user_css` fails.
pub fn parse_theme_with_defaults(user_css: &str) -> Result<StyleSheet, StyleError> {
    let overrides = parse_stylesheet(user_css)?;
    Ok(StyleSheet::default_theme().with_overrides(&overrides))
}

/// Builds the default `profile/theme.css` template containing no active rules and a
/// per-block commented cheat-sheet generated directly from `DEFAULT_THEME_CSS`.
#[must_use]
pub fn default_user_theme_template() -> String {
    format!(
        "{USER_THEME_HEADER}\n{}",
        build_commented_reference_section()
    )
}

/// Seeds a missing `profile/theme.css`, refreshes an untouched reference block, or migrates
/// a legacy full-dump `profile/theme.css` (from older builds that copied `default_theme.css`
/// verbatim into the profile) into an overrides-only file preserving any real user edits.
///
/// Returns `Some(new_contents)` when `theme.css` on disk should be written/updated, or `None`
/// when the existing file on disk is already current and must be left untouched.
#[must_use]
pub fn migrate_or_seed_user_theme_css(existing: Option<&str>) -> Option<String> {
    let Some(raw) = existing else {
        return Some(default_user_theme_template());
    };

    let without_bom = raw.trim_start_matches('\u{feff}');
    let normalized = without_bom.replace("\r\n", "\n");
    let trimmed_start = normalized.trim_start();

    if trimmed_start.starts_with(USER_THEME_HEADER_PREFIX) {
        if let Some(div_idx) = normalized.find(USER_THEME_REFERENCE_DIVIDER) {
            let above = &normalized[..div_idx];
            let below = &normalized[div_idx + USER_THEME_REFERENCE_DIVIDER.len()..];
            if let Ok(parsed_below) = parse_stylesheet(below)
                && parsed_below.rules.is_empty()
            {
                let refreshed = format!("{above}{}", build_commented_reference_section());
                if refreshed != normalized {
                    return Some(refreshed);
                }
            }
        }
        return None;
    }

    if !trimmed_start.starts_with(LEGACY_SEEDED_THEME_PREFIX) {
        return None;
    }

    if LEGACY_DEFAULT_THEMES
        .iter()
        .any(|legacy| legacy.trim() == normalized.trim())
    {
        return Some(default_user_theme_template());
    }

    let user_sheet = parse_stylesheet(&normalized).ok()?;
    let mut best: Option<(usize, Vec<StyleRule>)> = None;

    for legacy_css in LEGACY_DEFAULT_THEMES {
        let Ok(base_sheet) = parse_stylesheet(legacy_css) else {
            continue;
        };
        let (distance, diff_rules) = diff_legacy_stylesheet(&base_sheet, &user_sheet);
        let replace = match &best {
            None => true,
            Some((best_dist, _)) => distance < *best_dist,
        };
        if replace {
            best = Some((distance, diff_rules));
        }
    }

    let (_, diff_rules) = best?;
    if diff_rules.is_empty() {
        return Some(default_user_theme_template());
    }

    let formatted_overrides = format_style_rules(&diff_rules);
    Some(format!(
        "{USER_THEME_HEADER}\n{formatted_overrides}\n\n{}",
        build_commented_reference_section()
    ))
}

/// Ensures `path` exists as a modern overrides-only `theme.css` (migrating legacy seeded copies
/// in place when needed). Returns `Ok(true)` if the file was created or updated.
///
/// # Errors
///
/// Returns an error if reading or writing `path` fails.
pub fn ensure_user_theme_file(path: &Path) -> std::io::Result<bool> {
    ensure_seeded_profile_file(path, migrate_or_seed_user_theme_css)
}

fn build_commented_reference_section() -> String {
    let mut out = String::from(USER_THEME_REFERENCE_DIVIDER);
    out.push('\n');

    let mut in_rule = false;
    let mut current_rule = String::new();
    for (line_idx, raw_line) in DEFAULT_THEME_CSS.lines().enumerate() {
        let trimmed = raw_line.trim();
        if line_idx == 0 && trimmed.starts_with(LEGACY_SEEDED_THEME_PREFIX) {
            continue;
        }
        if in_rule {
            current_rule.push_str(raw_line.trim_end());
            current_rule.push('\n');
            if trimmed.ends_with('}') {
                out.push_str("\n/*\n");
                out.push_str(&current_rule);
                out.push_str("*/\n");
                in_rule = false;
            }
        } else {
            if trimmed.is_empty() {
                continue;
            }
            if trimmed.starts_with("/*") && trimmed.ends_with("*/") {
                out.push('\n');
                out.push_str(trimmed);
                continue;
            }
            in_rule = true;
            current_rule.clear();
            current_rule.push_str(raw_line.trim_end());
            current_rule.push('\n');
            if trimmed.ends_with('}') {
                out.push_str("\n/*\n");
                out.push_str(&current_rule);
                out.push_str("*/\n");
                in_rule = false;
            }
        }
    }

    if in_rule && !current_rule.trim().is_empty() {
        out.push_str("\n/*\n");
        out.push_str(&current_rule);
        out.push_str("*/\n");
    }

    out
}

pub(super) fn expand_single_selector_slots(
    sheet: &StyleSheet,
) -> Vec<(Selector, StyleDeclaration)> {
    let mut slots: Vec<(Selector, StyleDeclaration)> = Vec::new();
    for rule in &sheet.rules {
        for sel in &rule.selectors {
            if let Some((_, existing)) = slots.iter_mut().find(|(s, _)| s.same_target(sel)) {
                existing.merge_from(&rule.declarations);
            } else {
                slots.push((sel.clone(), rule.declarations.clone()));
            }
        }
    }
    slots
}

fn diff_legacy_stylesheet(
    base_sheet: &StyleSheet,
    user_sheet: &StyleSheet,
) -> (usize, Vec<StyleRule>) {
    let base_slots = expand_single_selector_slots(base_sheet);
    let user_slots = expand_single_selector_slots(user_sheet);

    let mut distance = 0usize;
    let mut rules = Vec::new();

    for (base_sel, _) in &base_slots {
        if !user_slots.iter().any(|(s, _)| s.same_target(base_sel)) {
            distance += 1;
        }
    }

    for (user_sel, user_decl) in &user_slots {
        if let Some((_, base_decl)) = base_slots.iter().find(|(s, _)| s.same_target(user_sel)) {
            let (prop_diffs, diff_decl) = diff_declaration(base_decl, user_decl);
            distance += prop_diffs;
            if diff_decl != StyleDeclaration::default() {
                rules.push(StyleRule {
                    selectors: vec![user_sel.clone()],
                    declarations: diff_decl,
                });
            }
        } else {
            let (prop_count, _) = diff_declaration(&StyleDeclaration::default(), user_decl);
            distance += prop_count.max(1);
            if *user_decl != StyleDeclaration::default() {
                rules.push(StyleRule {
                    selectors: vec![user_sel.clone()],
                    declarations: user_decl.clone(),
                });
            }
        }
    }

    (distance, rules)
}

fn diff_declaration(base: &StyleDeclaration, user: &StyleDeclaration) -> (usize, StyleDeclaration) {
    let mut count = 0usize;
    let mut out = StyleDeclaration::default();

    macro_rules! diff_opt {
        ($field:ident) => {
            if user.$field != base.$field {
                count += 1;
                if user.$field.is_some() {
                    out.$field = user.$field.clone();
                }
            }
        };
    }

    diff_opt!(display);
    diff_opt!(flex_direction);
    diff_opt!(gap);
    diff_opt!(width);
    diff_opt!(height);
    diff_opt!(min_width);
    diff_opt!(max_width);
    diff_opt!(min_height);
    diff_opt!(max_height);
    diff_opt!(padding);
    diff_opt!(margin);

    if user.background != base.background {
        count += 1;
        out.background = match (&user.background, &base.background) {
            (Some(bg), _) => Some(bg.clone()),
            (None, Some(_)) => Some(Background::Solid(Color::rgba(0, 0, 0, 0))),
            (None, None) => None,
        };
    }

    diff_opt!(color);

    if user.border != base.border {
        count += 1;
        out.border = match (user.border, base.border) {
            (Some(b), _) => Some(b),
            (None, Some(_)) => Some(BorderSide {
                width: 0.0,
                color: Color::rgba(0, 0, 0, 0),
            }),
            (None, None) => None,
        };
    }

    diff_opt!(border_top);
    diff_opt!(border_right);
    diff_opt!(border_bottom);
    diff_opt!(border_left);
    diff_opt!(border_color);
    diff_opt!(border_radius);
    diff_opt!(order);
    diff_opt!(opacity);
    diff_opt!(font_size);

    if user.transitions != base.transitions {
        count += 1;
        if !user.transitions.is_empty() {
            out.transitions.clone_from(&user.transitions);
        } else if !base.transitions.is_empty() {
            out.transitions = vec![TransitionSpec {
                property: "none".to_string(),
                duration_ms: 0,
                easing: "linear".to_string(),
            }];
        }
    }

    (count, out)
}
