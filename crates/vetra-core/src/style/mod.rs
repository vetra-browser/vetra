mod format;
mod legacy_themes;
mod migrate;
mod parser;
mod types;

pub const DEFAULT_THEME_CSS: &str = include_str!("../../../../assets/default_theme.css");

pub use migrate::{
    default_user_theme_template, ensure_user_theme_file, migrate_or_seed_user_theme_css,
    parse_theme_with_defaults,
};
pub use parser::{parse_color, parse_stylesheet};
pub use types::{
    Background, BorderSide, Color, ColorStop, DisplayMode, Edges, FlexDirection, Length,
    LinearGradient, Selector, StyleDeclaration, StyleError, StyleRule, StyleSheet, TransitionSpec,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_default_theme_rules_gradients_hover_and_transitions() {
        let css = r#"
            #tab-bar {
                display: flex;
                flex-direction: row;
                gap: 6px;
                padding: 6px 8px 4px 8px;
                order: 2;
            }
            .tab {
                background: #202430;
                color: #b4bccd;
                border-radius: 8px;
                transition: background 140ms ease, color 120ms linear;
            }
            .tab:hover {
                background: #2a3040;
            }
            .tab.active {
                background: linear-gradient(135deg, #334066 0%, #273252 100%);
                color: #ffffff;
            }
        "#;

        let sheet = parse_stylesheet(css).expect("stylesheet must parse");
        let bar = sheet.resolve(Some("tab-bar"), &[]);
        assert_eq!(bar.display, Some(DisplayMode::Flex));
        assert_eq!(bar.flex_direction, Some(FlexDirection::Row));
        assert_eq!(bar.gap, Some(6.0));
        assert_eq!(bar.order, Some(2));
        assert_eq!(
            bar.padding,
            Some(Edges {
                top: 6.0,
                right: 8.0,
                bottom: 4.0,
                left: 8.0
            })
        );

        let active_tab = sheet.resolve(None, &["tab", "active"]);
        assert_eq!(active_tab.color, Some(Color::rgb(255, 255, 255)));
        assert_eq!(active_tab.transitions.len(), 2);
        match active_tab.background {
            Some(Background::LinearGradient(g)) => {
                assert_eq!(g.angle_deg, 135.0);
                assert_eq!(g.stops.len(), 2);
            }
            other => panic!("expected linear gradient, got {other:?}"),
        }

        let hover_tab = sheet.resolve_hover(None, &["tab"]);
        assert_eq!(
            hover_tab.background,
            Some(Background::Solid(Color::rgb(0x2a, 0x30, 0x40)))
        );
    }

    #[test]
    fn parses_cubic_bezier_with_spaces_none_and_resolves_effective_transition() {
        let css = r#"
            .tab {
                transition: all 160ms cubic-bezier(0.2, 0, 0, 1), border-color 110ms ease-out;
            }
            .instant {
                transition: none;
            }
        "#;
        let sheet = parse_stylesheet(css).expect("stylesheet must parse");
        let tab = sheet.resolve(None, &["tab"]);
        assert_eq!(tab.transitions.len(), 2);
        assert_eq!(tab.transitions[0].property, "all");
        assert_eq!(tab.transitions[0].duration_ms, 160);
        assert_eq!(tab.transitions[0].easing, "cubic-bezier(0.2, 0, 0, 1)");
        assert_eq!(tab.transitions[1].property, "border-color");
        assert_eq!(tab.transitions[1].duration_ms, 110);
        assert_eq!(tab.transitions[1].easing, "ease-out");

        let border_tr = tab
            .effective_transition_for("border-color")
            .expect("border-color transition");
        assert_eq!(border_tr.duration_ms, 110);
        let bg_tr = tab
            .effective_transition_for("background")
            .expect("fallback to `all` transition");
        assert_eq!(bg_tr.duration_ms, 160);

        let instant = sheet.resolve(None, &["instant"]);
        assert_eq!(instant.transitions.len(), 1);
        assert!(instant.transitions[0].is_none());
        assert_eq!(instant.transitions[0].duration_ms, 0);
        assert!(
            instant
                .effective_transition_for("background")
                .expect("none spec returned so caller knows transition is disabled")
                .is_none()
        );
    }

    #[test]
    fn default_user_theme_template_has_no_active_rules_and_layers_on_default_theme() {
        let tmpl = default_user_theme_template();
        let parsed_raw = parse_stylesheet(&tmpl).expect("template must parse cleanly as CSS");
        assert!(
            parsed_raw.rules.is_empty(),
            "fresh user theme template must have 0 active rules, got {:?}",
            parsed_raw.rules
        );

        let effective = parse_theme_with_defaults(&tmpl).expect("layered default theme");
        assert_eq!(effective, StyleSheet::default_theme());
    }

    #[test]
    fn theme_cascade_merges_overrides_without_clobbering_active_state_or_border_none() {
        let sheet = parse_theme_with_defaults(
            r#"
            .tab {
                background: #101520;
                border: none;
            }
            "#,
        )
        .expect("parse overrides");

        let inactive_tab = sheet.resolve(None, &["tab"]);
        assert_eq!(
            inactive_tab.background,
            Some(Background::Solid(Color::rgb(0x10, 0x15, 0x20)))
        );
        assert_eq!(
            inactive_tab.padding,
            Some(Edges {
                top: 4.0,
                right: 6.0,
                bottom: 4.0,
                left: 9.0,
            }),
            "unspecified .tab properties must come from current default theme"
        );
        assert_eq!(inactive_tab.border.map(|b| b.width), Some(0.0));

        let active_tab = sheet.resolve(None, &["tab", "active"]);
        let default_active = StyleSheet::default_theme().resolve(None, &["tab", "active"]);
        assert_eq!(active_tab.background, default_active.background);
        assert_eq!(active_tab.color, default_active.color);
        assert_eq!(active_tab.border, default_active.border);
    }

    #[test]
    fn migrates_untouched_and_edited_legacy_seeded_themes_without_staying_stuck_on_old_defaults() {
        let legacy_v3_crlf = "\
/* Vetra default theme — edit live with hot-reload */\r\n\
\r\n\
#root {\r\n\
    display: flex;\r\n\
    flex-direction: column;\r\n\
    background: #14161c;\r\n\
    color: #e6e9f2;\r\n\
}\r\n\
\r\n\
#chrome {\r\n\
    display: flex;\r\n\
    flex-direction: column;\r\n\
    background: linear-gradient(180deg, #1b1e28 0%, #161922 100%);\r\n\
    border-bottom: 1px solid #2b3040;\r\n\
}\r\n\
\r\n\
#tab-bar {\r\n\
    display: flex;\r\n\
    flex-direction: row;\r\n\
    gap: 6px;\r\n\
    padding: 6px 8px 4px 8px;\r\n\
    order: 1;\r\n\
}\r\n\
\r\n\
#url-bar {\r\n\
    display: flex;\r\n\
    flex-direction: row;\r\n\
    gap: 8px;\r\n\
    padding: 4px 8px 6px 8px;\r\n\
    order: 2;\r\n\
}\r\n\
\r\n\
.tab {\r\n\
    display: flex;\r\n\
    flex-direction: row;\r\n\
    padding: 6px 12px;\r\n\
    border-radius: 8px;\r\n\
    background: #202430;\r\n\
    color: #b4bccd;\r\n\
    border: 1px solid #2c3142;\r\n\
    transition: background 140ms ease, color 140ms ease, border-color 140ms ease;\r\n\
}\r\n\
\r\n\
.tab:hover {\r\n\
    background: #2a3040;\r\n\
    color: #eef2ff;\r\n\
}\r\n\
\r\n\
.tab.discarded {\r\n\
    background: #191c24;\r\n\
    color: #6b7285;\r\n\
    border: 1px solid #232734;\r\n\
}\r\n\
\r\n\
.nav-btn {\r\n\
    padding: 5px 10px;\r\n\
    border-radius: 6px;\r\n\
    background: #202430;\r\n\
    color: #cbd2e1;\r\n\
    border: 1px solid #2d3345;\r\n\
    transition: background 120ms ease;\r\n\
}\r\n\
\r\n\
.nav-btn:hover {\r\n\
    background: #2e3548;\r\n\
    color: #ffffff;\r\n\
}\r\n\
\r\n\
/* Shared active state for tabs, nav buttons, and toggleable chrome controls */\r\n\
.active {\r\n\
    background: linear-gradient(135deg, #334066 0%, #273252 100%);\r\n\
    color: #ffffff;\r\n\
    border: 1px solid #4e64a3;\r\n\
}\r\n\
\r\n\
#address-input {\r\n\
    padding: 5px 12px;\r\n\
    border-radius: 7px;\r\n\
    background: #11131a;\r\n\
    color: #f0f3fa;\r\n\
    border: 1px solid #30374c;\r\n\
}\r\n\
\r\n\
#address-input:hover {\r\n\
    border: 1px solid #4c5a82;\r\n\
}\r\n";

        let migrated_clean = migrate_or_seed_user_theme_css(Some(legacy_v3_crlf))
            .expect("legacy untouched copy must migrate");
        assert_eq!(migrated_clean, default_user_theme_template());
        assert_eq!(
            migrate_or_seed_user_theme_css(Some(&migrated_clean)),
            None,
            "already-migrated template must be idempotent"
        );

        let edited_legacy = format!(
            "{}\n#nav-back {{\n    border-radius: 12px;\n}}\n",
            legacy_v3_crlf
                .replace("background: #14161c;", "background: #0b0d12;")
                .replace("color: #b4bccd;", "color: #ffe082;")
        );
        let migrated_edited = migrate_or_seed_user_theme_css(Some(&edited_legacy))
            .expect("edited legacy copy must migrate to overrides");
        assert_eq!(
            migrate_or_seed_user_theme_css(Some(&migrated_edited)),
            None,
            "migrated user overrides file must never be rewritten again"
        );

        let effective =
            parse_theme_with_defaults(&migrated_edited).expect("parse migrated user overrides");
        assert_eq!(
            effective.resolve(Some("root"), &[]).background,
            Some(Background::Solid(Color::rgb(0x0b, 0x0d, 0x12)))
        );
        let tab = effective.resolve(None, &["tab"]);
        assert_eq!(tab.color, Some(Color::rgb(0xff, 0xe0, 0x82)));
        assert_eq!(
            tab.padding,
            Some(Edges {
                top: 4.0,
                right: 6.0,
                bottom: 4.0,
                left: 9.0,
            }),
            "untouched legacy 6px 12px tab padding must upgrade to current 4px 6px 4px 9px default"
        );
        assert_eq!(tab.border_radius, Some(6.0));
        assert_eq!(
            effective
                .resolve(Some("nav-back"), &["nav-btn"])
                .border_radius,
            Some(12.0)
        );

        let manual_overrides = ".tab { padding: 6px 12px; }\n";
        assert_eq!(migrate_or_seed_user_theme_css(Some(manual_overrides)), None);
    }

    #[test]
    fn default_theme_uses_tab_unloaded_without_discarded_selector() {
        assert!(
            DEFAULT_THEME_CSS.contains(".tab.unloaded"),
            "default_theme.css must style .tab.unloaded"
        );
        assert!(
            !DEFAULT_THEME_CSS.contains(".tab.discarded"),
            "default_theme.css must not contain .tab.discarded"
        );
        let prev_template =
            default_user_theme_template().replace(".tab.unloaded", ".tab.discarded");
        assert_eq!(
            migrate_or_seed_user_theme_css(Some(&prev_template)).as_deref(),
            Some(default_user_theme_template().as_str()),
            "previous untouched user theme reference comment must refresh to .tab.unloaded"
        );
    }
}
