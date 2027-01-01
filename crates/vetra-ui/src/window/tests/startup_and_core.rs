use super::super::*;
use crate::widgets::{IconGlyph, optical_baseline_delta};
use gpui::px;
use std::time::{Duration, Instant};
use vetra_core::{
    AppSettings, BrowserState, ScriptEngine, Tab, TabId, TabLifecycle, UnloadPolicy,
    parse_stylesheet,
};
use vetra_engine::ViewportRect;

#[test]
fn initial_auto_hide_setting_hides_tab_bar_on_startup() {
    let mut hidden_state = BrowserState::new(UnloadPolicy::default());
    let mut hidden_settings = AppSettings::default();
    hidden_settings.panels[0].auto_hide = true;
    apply_initial_auto_hide(&mut hidden_state, &hidden_settings);
    assert!(
        !hidden_state.is_panel_visible("tab-bar"),
        "expected tab-bar to start hidden when its panel has auto_hide enabled"
    );
    assert!(hidden_state.is_panel_visible("url-bar"));

    let mut visible_state = BrowserState::new(UnloadPolicy::default());
    apply_initial_auto_hide(&mut visible_state, &AppSettings::default());
    assert!(visible_state.is_panel_visible("tab-bar"));
}

#[test]
fn hovering_url_bar_or_menu_button_while_tabs_hidden_does_not_reveal_tab_bar() {
    for y in [6.0, 20.0, 38.0] {
        assert!(
            !next_top_edge_state(
                false,
                TopEdgePointerSample::WindowMove {
                    x: 1250.0,
                    y,
                    client_width: 1280.0,
                },
                86.0,
                false,
            ),
            "hovering menu button / url-bar at y={y} while collapsed must not reveal tab-bar"
        );
    }

    // Hovering native OS titlebar caption buttons (y < 0) must not pop open tab-bar.
    assert!(!next_top_edge_state(
        false,
        TopEdgePointerSample::WindowMove {
            x: 1260.0,
            y: -18.0,
            client_width: 1280.0,
        },
        86.0,
        false,
    ));

    // LeavePoll alone (e.g. cursor over another foreground window) must never reveal tab-bar.
    assert!(!next_top_edge_state(
        false,
        TopEdgePointerSample::LeavePoll {
            x: 400.0,
            y: 2.0,
            client_width: 1280.0,
        },
        86.0,
        false,
    ));
}

#[test]
fn reaching_top_edge_reveals_tabs_and_moving_down_to_menu_button_keeps_tabs_open() {
    // Push cursor to top client edge -> reveals tab-bar.
    let revealed = next_top_edge_state(
        false,
        TopEdgePointerSample::WindowMove {
            x: 600.0,
            y: 2.0,
            client_width: 1280.0,
        },
        86.0,
        false,
    );
    assert!(revealed, "top client edge must reveal tab-bar");

    // Moving across tab-bar and slight upward border slop keeps tab-bar visible.
    assert!(next_top_edge_state(
        true,
        TopEdgePointerSample::WindowMove {
            x: 600.0,
            y: 24.0,
            client_width: 1280.0,
        },
        86.0,
        false,
    ));
    assert!(next_top_edge_state(
        true,
        TopEdgePointerSample::WindowMove {
            x: 600.0,
            y: -3.0,
            client_width: 1280.0,
        },
        86.0,
        false,
    ));

    // Moving down into #url-bar onto the menu button (y = 62 inside expanded #chrome = 86)
    // MUST keep tab-bar open instead of collapsing it and yanking the menu button upward.
    assert!(
        next_top_edge_state(
            true,
            TopEdgePointerSample::WindowMove {
                x: 1250.0,
                y: 62.0,
                client_width: 1280.0,
            },
            86.0,
            false,
        ),
        "moving down onto menu button inside expanded #chrome must keep tab-bar open"
    );

    // Leaving #chrome downward into web viewport / CEF child HWND collapses tab-bar.
    assert!(!next_top_edge_state(
        true,
        TopEdgePointerSample::LeavePoll {
            x: 600.0,
            y: 95.0,
            client_width: 1280.0,
        },
        86.0,
        false,
    ));
}

#[test]
fn revealed_tabs_stay_open_while_menu_popup_is_open_and_collapse_after_close() {
    // While menu popup is open, moving cursor down into the popup (y = 130 > 86) keeps tab-bar open.
    assert!(next_top_edge_state(
        true,
        TopEdgePointerSample::LeavePoll {
            x: 1220.0,
            y: 130.0,
            client_width: 1280.0,
        },
        86.0,
        true,
    ));

    // Once popup closes, LeavePoll outside #chrome (below, left, right, or far above) collapses it.
    for (x, y) in [
        (1220.0, 130.0),
        (-10.0, 30.0),
        (1295.0, 30.0),
        (500.0, -20.0),
    ] {
        assert!(
            !next_top_edge_state(
                true,
                TopEdgePointerSample::LeavePoll {
                    x,
                    y,
                    client_width: 1280.0,
                },
                86.0,
                false,
            ),
            "expected LeavePoll at ({x}, {y}) after popup close to collapse tab-bar"
        );
    }

    // Opening menu popup while tab-bar was hidden must NOT pop tab-bar open.
    assert!(!next_top_edge_state(
        false,
        TopEdgePointerSample::LeavePoll {
            x: 1220.0,
            y: 70.0,
            client_width: 1280.0,
        },
        86.0,
        true,
    ));
}

#[test]
fn auto_hide_panel_stays_hidden_when_popup_opens_without_edge_hover() {
    use super::super::render_viewport::{
        AutoHidePanelTargetInput, resolve_auto_hide_panel_target_visible, side_hover_dwell_ready,
    };

    // Unhovered auto-hide panel stays hidden even while a bookmark or menu popup is open.
    assert!(!resolve_auto_hide_panel_target_visible(
        AutoHidePanelTargetInput {
            auto_hide: true,
            is_popup_window_tab_strip: false,
            customize_active: false,
            edge_hovered: false,
            keep_side_open: false,
            script_visible: false,
        }
    ));

    // Already-hovered auto-hide panel (kept true by next_top_edge_state / side edge hover
    // while its popup is open) remains visible.
    assert!(resolve_auto_hide_panel_target_visible(
        AutoHidePanelTargetInput {
            auto_hide: true,
            is_popup_window_tab_strip: false,
            customize_active: false,
            edge_hovered: true,
            keep_side_open: false,
            script_visible: false,
        }
    ));

    // Side panel dwell must not start a brand-new expansion from collapsed while a popup is open,
    // while preserving an already-expanded side panel during a popup opened from it.
    let t0 = Instant::now();
    let later = t0 + Duration::from_millis(250);
    assert!(!side_hover_dwell_ready(
        true,
        0.0,
        Some(t0),
        None,
        later,
        true,
    ));
    assert!(side_hover_dwell_ready(
        true,
        0.0,
        Some(t0),
        None,
        later,
        false,
    ));
    assert!(side_hover_dwell_ready(
        true,
        0.8,
        Some(t0),
        None,
        later,
        true,
    ));
}

#[test]
fn default_theme_omits_status_bar_rule() {
    let sheet = parse_stylesheet(include_str!("../../../../../assets/default_theme.css"))
        .expect("parse default_theme.css");
    let has_status_bar = sheet.rules.iter().any(|rule| {
        rule.selectors
            .iter()
            .any(|sel| sel.id.as_deref() == Some("status-bar"))
    });
    assert!(
        !has_status_bar,
        "did not expect #status-bar rule in default_theme.css"
    );
}

#[test]
fn formats_window_title_with_app_name() {
    assert_eq!(format_window_title(None), "Vetra");
    assert_eq!(format_window_title(Some("")), "Vetra");
    assert_eq!(format_window_title(Some("   ")), "Vetra");
    assert_eq!(format_window_title(Some("Vetra")), "Vetra");
    assert_eq!(
        format_window_title(Some("Example Domain")),
        "Example Domain • Vetra"
    );
}

#[test]
fn collects_script_and_builtin_intercepted_shortcuts() {
    let mut se = ScriptEngine::new().expect("QuickJS init");
    se.load_script(include_str!("../../../../../assets/default_init.js"))
        .expect("load default_init.js");

    let mut bindings = super::super::ShortcutBindings::default();
    let shortcuts = collect_intercepted_shortcuts(&bindings, Some(&se));
    for expected in [
        "ctrl+t",
        "ctrl+w",
        "ctrl+f4",
        "ctrl+tab",
        "ctrl+shift+tab",
        "ctrl+r",
        "f5",
        "ctrl+shift+r",
        "ctrl+f5",
        "alt+left",
        "alt+right",
        "ctrl+l",
        "ctrl+f",
        "f3",
        "ctrl+g",
        "shift+f3",
        "ctrl+shift+g",
        "f11",
        "ctrl+shift+b",
        "ctrl+,",
        "ctrl+1",
        "ctrl+9",
    ] {
        assert!(
            shortcuts.iter().any(|s| s == expected),
            "expected {expected} in intercepted shortcuts {shortcuts:?}"
        );
    }
    for removed in ["ctrl+b", "ctrl+shift+d"] {
        assert!(
            !shortcuts.iter().any(|s| s == removed),
            "did not expect {removed} in default intercepted shortcuts {shortcuts:?}"
        );
    }

    // Removing Ctrl+W from settings removes it from CEF interception; assigning a custom key adds it.
    assert!(bindings.remove_shortcut_at(super::super::ShortcutAction::CloseTab, 0));
    bindings
        .assign_shortcut(
            super::super::ShortcutAction::DuplicateTab,
            None,
            "Ctrl+Shift+K",
            false,
        )
        .expect("assign custom shortcut");
    let updated = collect_intercepted_shortcuts(&bindings, Some(&se));
    assert!(!updated.iter().any(|s| s == "ctrl+w"));
    assert!(updated.iter().any(|s| s == "ctrl+shift+k"));

    se.load_script(r#"vetra.bind("Alt+Shift+M", () => {});"#)
        .expect("load custom hotkey script");
    let with_custom = collect_intercepted_shortcuts(&bindings, Some(&se));
    assert!(
        with_custom.iter().any(|s| s == "shift+alt+m"),
        "expected custom script binding in intercepted shortcuts {with_custom:?}"
    );
}

#[test]
fn prepares_missing_settings_file_and_resolves_clean_absolute_paths() {
    let unique = format!(
        "vetra-ui-path-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos()
    );
    let dir = std::env::temp_dir().join(unique).join("profile");
    let theme_path = dir.join("theme.css");
    let settings_path = dir.join("settings.cfg");

    let mut custom_settings = AppSettings::default();
    custom_settings.panels[0].auto_hide = true;
    let resolved_file = prepare_settings_file_for_reveal(&settings_path, &custom_settings);
    assert!(resolved_file.is_absolute());
    assert!(!resolved_file.to_string_lossy().starts_with(r"\\?\"));
    assert!(resolved_file.exists());
    assert_eq!(AppSettings::load_from_file(&resolved_file), custom_settings);

    // Must not overwrite an existing user-edited settings.cfg
    std::fs::write(&resolved_file, "# user comment\nauto_hide_tabs = false\n")
        .expect("write custom settings.cfg");
    let preserved = prepare_settings_file_for_reveal(&settings_path, &custom_settings);
    let raw = std::fs::read_to_string(&preserved).expect("read preserved settings.cfg");
    assert!(raw.contains("# user comment"));
    assert!(!AppSettings::parse(&raw).panels[0].auto_hide);

    let resolved_dir = resolve_profile_dir_path(&theme_path, &settings_path).expect("profile dir");
    assert!(resolved_dir.is_absolute());
    assert!(!resolved_dir.to_string_lossy().starts_with(r"\\?\"));
    assert_eq!(resolved_dir, dir);

    let _ = std::fs::remove_dir_all(dir.parent().expect("temp root"));
}

#[test]
fn maps_animations_setting_inversely_to_gpui_reduce_motion() {
    assert!(!should_reduce_motion(&AppSettings::default()));
    assert!(should_reduce_motion(&AppSettings {
        animations: false,
        ..AppSettings::default()
    }));
}

#[test]
fn address_input_and_nav_buttons_align_height_and_optical_baseline() {
    let sheet = parse_stylesheet(include_str!("../../../../../assets/default_theme.css"))
        .expect("parse default_theme.css");
    let nav_btn = sheet.resolve(None, &["nav-btn"]);
    let addr_input = sheet.resolve(Some("address-input"), &[]);

    let nav_pad = nav_btn.padding.expect("nav-btn padding");
    let nav_border = nav_btn.border.expect("nav-btn border").width;
    let addr_pad = addr_input.padding.expect("address-input padding");
    let addr_border = addr_input.border.expect("address-input border").width;

    let icon_btn_outer_h =
        nav_pad.top + nav_pad.bottom + 2.0 * nav_border + NAV_CONTROL_INNER_HEIGHT_PX;
    let addr_outer_h =
        addr_pad.top + addr_pad.bottom + 2.0 * addr_border + NAV_CONTROL_INNER_HEIGHT_PX;

    assert_eq!(icon_btn_outer_h, 28.0);
    assert_eq!(addr_outer_h, 28.0);
    assert_eq!(addr_input.font_size, Some(13.0));

    // Verify #address-input centers selection/caret box while shifting Segoe UI glyphs to optical center.
    let scale = 13.0_f32 / 2048.0;
    let ascent = px(2210.0 * scale);
    let descent = px(514.0 * scale);
    let cap_height = px(1434.0 * scale);
    let x_height = px(1024.0 * scale);
    let delta_y = optical_baseline_delta(ascent, descent, cap_height, x_height);

    let canvas_h = px(NAV_CONTROL_INNER_HEIGHT_PX);
    let line_h = px(13.0 * 1.35).max(px(18.0));
    let (box_y, glyph_paint_y) =
        address_text_vertical_positions(px(85.0), canvas_h, line_h, delta_y);

    // Caret & selection stay centered in the 18px canvas (top offset == 0.0px).
    assert!((f32::from(box_y) - 85.0).abs() < 0.01);

    // Painted baseline puts optical glyph center right on the canvas midpoint (85 + 9 = 94.0).
    let painted_baseline = glyph_paint_y + (line_h - ascent - descent) * 0.5 + ascent;
    let optical_height = (cap_height * 2.0 + x_height) / 3.0;
    let optical_center_y = painted_baseline - optical_height * 0.5;
    assert!(
        (f32::from(optical_center_y) - 94.0).abs() < 0.01,
        "expected address input optical text center {optical_center_y:?} to match canvas center 94.0px"
    );
}

#[test]
fn tabs_and_new_tab_button_share_compact_outer_height() {
    let sheet = parse_stylesheet(include_str!("../../../../../assets/default_theme.css"))
        .expect("parse default_theme.css");
    let tab = sheet.resolve(None, &["tab"]);
    let new_tab_btn = resolve_new_tab_btn_style(&sheet, false).base;

    let tab_pad = tab.padding.expect("tab padding");
    let tab_border = tab.border.expect("tab border").width;
    let btn_pad = new_tab_btn.padding.expect("new-tab-btn padding");
    let btn_border = new_tab_btn.border.expect("new-tab-btn border").width;

    let tab_outer_h = tab_pad.top + tab_pad.bottom + 2.0 * tab_border + TAB_CONTROL_INNER_HEIGHT_PX;
    let btn_outer_h = btn_pad.top + btn_pad.bottom + 2.0 * btn_border + TAB_CONTROL_INNER_HEIGHT_PX;
    let btn_outer_w = btn_pad.left + btn_pad.right + 2.0 * btn_border + TAB_CONTROL_INNER_HEIGHT_PX;

    assert_eq!(tab_outer_h, 28.0);
    assert_eq!(btn_outer_h, tab_outer_h);
    assert_eq!(btn_outer_w, 28.0);
    assert_eq!(tab.font_size, Some(13.0));
    assert_eq!(new_tab_btn.border_radius, tab.border_radius);

    // Legacy user theme.css without an explicit #new-tab-btn rule must still align with .tab height.
    let legacy_sheet = parse_stylesheet(
        r"
            .tab { padding: 5px 10px; border-radius: 7px; border: 1px solid #2c3142; }
            .nav-btn { padding: 8px 14px; border-radius: 4px; border: 1px solid #2d3345; }
            ",
    )
    .expect("parse legacy css");
    let legacy_tab = legacy_sheet.resolve(None, &["tab"]);
    let legacy_btn = resolve_new_tab_btn_style(&legacy_sheet, false).base;
    let legacy_tab_pad = legacy_tab.padding.unwrap();
    let legacy_btn_pad = legacy_btn.padding.unwrap();
    assert_eq!(
        legacy_btn_pad.top + legacy_btn_pad.bottom,
        legacy_tab_pad.top + legacy_tab_pad.bottom
    );
    assert_eq!(legacy_btn.border_radius, Some(7.0));
}

#[test]
fn tab_leading_visual_and_classes_reflect_loading_favicon_unload_and_internal_states() {
    let mut web_tab = Tab::new(TabId(1), "https://example.com");
    web_tab.lifecycle = TabLifecycle::Active;
    web_tab.is_loading = true;

    // Live loading web tab shows spinner (even if same-origin favicon is already cached)
    // and exposes `.tab.active.loading` to theme.css.
    assert_eq!(
        resolve_tab_leading_visual(&web_tab, false),
        TabLeadingVisual::LoadingSpinner
    );
    assert_eq!(
        resolve_tab_leading_visual(&web_tab, true),
        TabLeadingVisual::LoadingSpinner
    );
    assert_eq!(
        tab_css_classes(&web_tab, true, false),
        vec!["tab", "active", "loading"]
    );
    assert_eq!(
        tab_css_classes(&web_tab, true, true),
        vec!["tab", "anonymous", "active", "loading"]
    );
    assert_eq!(
        tab_css_classes(&web_tab, false, false),
        vec!["tab", "loading"]
    );

    // Once loading finishes, cached site favicon or fallback globe takes over.
    web_tab.is_loading = false;
    assert_eq!(
        resolve_tab_leading_visual(&web_tab, true),
        TabLeadingVisual::SiteFavicon
    );
    assert_eq!(
        resolve_tab_leading_visual(&web_tab, false),
        TabLeadingVisual::FallbackGlobe
    );
    assert_eq!(
        tab_css_classes(&web_tab, true, false),
        vec!["tab", "active"]
    );

    // Audible tabs add `.audible`; muted tabs keep `.muted` while media is still playing
    // even if the in-page player's own volume drops to 0 (`!is_audible`), and clear on pause.
    web_tab.is_playing_media = true;
    web_tab.is_audible = false;
    assert_eq!(tab_css_classes(&web_tab, false, false), vec!["tab"]);
    web_tab.is_audible = true;
    assert_eq!(
        tab_css_classes(&web_tab, false, false),
        vec!["tab", "audible"]
    );
    web_tab.is_audio_muted = true;
    assert_eq!(
        tab_css_classes(&web_tab, false, false),
        vec!["tab", "audible", "muted"]
    );
    web_tab.is_audible = false;
    assert_eq!(
        tab_css_classes(&web_tab, false, false),
        vec!["tab", "muted"]
    );
    web_tab.is_playing_media = false;
    assert_eq!(tab_css_classes(&web_tab, false, false), vec!["tab"]);

    // Unloaded tabs never show a spinner or `.loading`, even if `is_loading` was stale.
    web_tab.lifecycle = TabLifecycle::Unloaded;
    web_tab.is_loading = true;
    assert_eq!(
        resolve_tab_leading_visual(&web_tab, true),
        TabLeadingVisual::SiteFavicon
    );
    assert_eq!(
        resolve_tab_leading_visual(&web_tab, false),
        TabLeadingVisual::FallbackGlobe
    );
    assert_eq!(
        tab_css_classes(&web_tab, false, false),
        vec!["tab", "unloaded"]
    );

    // Internal vetra:// pages always display their dedicated page icon without `.loading`.
    let mut settings_tab = Tab::new(TabId(2), "vetra://settings");
    settings_tab.lifecycle = TabLifecycle::Active;
    settings_tab.is_loading = true;
    assert_eq!(
        resolve_tab_leading_visual(&settings_tab, false),
        TabLeadingVisual::Internal(IconGlyph::Settings)
    );
    assert_eq!(
        tab_css_classes(&settings_tab, true, false),
        vec!["tab", "active"]
    );

    let mut credits_tab = Tab::new(TabId(3), "vetra://credits");
    credits_tab.lifecycle = TabLifecycle::Active;
    credits_tab.is_loading = true;
    assert_eq!(
        resolve_tab_leading_visual(&credits_tab, false),
        TabLeadingVisual::Internal(IconGlyph::FileText)
    );
    assert_eq!(
        tab_css_classes(&credits_tab, true, false),
        vec!["tab", "active"]
    );
}

#[test]
fn fullscreen_state_composes_html5_and_f11_and_defers_host_shrink_until_renderer_exits() {
    use crate::window_placement::{CONTENT_FULLSCREEN_EXIT_TIMEOUT, FullscreenState};
    let mut fs = FullscreenState::default();
    let tab1 = TabId(1);
    let tab2 = TabId(2);
    let t0 = Instant::now();
    assert!(!fs.is_active(Some(tab1)));

    // Background tab trying to enter HTML5 fullscreen is immediately rejected.
    assert_eq!(
        fs.on_content_fullscreen_changed(tab2, true, Some(tab1)),
        Some((tab2, false))
    );
    assert!(!fs.is_active(Some(tab1)));

    // Active web tab enters HTML5 fullscreen -> host window becomes fullscreen.
    assert_eq!(
        fs.on_content_fullscreen_changed(tab1, true, Some(tab1)),
        None
    );
    assert!(fs.is_active(Some(tab1)));
    assert!(fs.is_tab_content_fullscreen(Some(tab1)));

    // Escape requests HTML5 fullscreen exit with `will_cause_resize = true`, while keeping
    // the host window fullscreen until Blink confirms `FullscreenChanged(false)` so the
    // restored window never shows a cropped 2560x1440 video frame.
    assert_eq!(
        fs.request_exit_content_fullscreen(tab1, Some(tab1), t0),
        (tab1, true)
    );
    assert!(
        fs.is_active(Some(tab1)),
        "host window must remain fullscreen while waiting for Blink to exit DOM fullscreen"
    );
    assert!(!fs.expire_pending_exits(t0 + Duration::from_millis(50)));
    assert!(fs.is_active(Some(tab1)));

    assert_eq!(
        fs.on_content_fullscreen_changed(tab1, false, Some(tab1)),
        None
    );
    assert!(!fs.is_active(Some(tab1)));

    // Fallback safety deadline shrinks the host window if an unresponsive renderer never
    // confirms `FullscreenChanged(false)`.
    let _ = fs.on_content_fullscreen_changed(tab1, true, Some(tab1));
    let _ = fs.request_exit_content_fullscreen(tab1, Some(tab1), t0);
    assert!(fs.is_active(Some(tab1)));
    assert!(fs.expire_pending_exits(t0 + CONTENT_FULLSCREEN_EXIT_TIMEOUT));
    assert!(!fs.is_active(Some(tab1)));

    // F11 browser fullscreen toggles on and off immediately, including on internal pages (`None`).
    assert_eq!(fs.toggle_f11(Some(tab1), t0), []);
    assert!(fs.is_active(Some(tab1)));
    assert!(fs.is_active(None));

    // HTML5 fullscreen entered on top of F11 exits with `will_cause_resize = false`
    // and leaves the window in F11 fullscreen until F11 is pressed again.
    assert_eq!(
        fs.on_content_fullscreen_changed(tab1, true, Some(tab1)),
        None
    );
    assert_eq!(
        fs.request_exit_content_fullscreen(tab1, Some(tab1), t0),
        (tab1, false)
    );
    assert_eq!(
        fs.on_content_fullscreen_changed(tab1, false, Some(tab1)),
        None
    );
    assert!(fs.is_active(Some(tab1)));
    assert_eq!(fs.toggle_f11(Some(tab1), t0), []);
    assert!(!fs.is_active(Some(tab1)));

    // Pressing F11 while in HTML5-only fullscreen requests renderer exit first and defers
    // host shrink until `FullscreenChanged(false)` (or a second impatient F11 press).
    assert_eq!(
        fs.on_content_fullscreen_changed(tab1, true, Some(tab1)),
        None
    );
    assert_eq!(fs.toggle_f11(Some(tab1), t0), vec![(tab1, true)]);
    assert!(fs.is_active(Some(tab1)));
    assert_eq!(
        fs.on_content_fullscreen_changed(tab1, false, Some(tab1)),
        None
    );
    assert!(!fs.is_active(Some(tab1)));

    // Switching to another tab or an internal `vetra://` page exits host fullscreen immediately.
    assert_eq!(
        fs.on_content_fullscreen_changed(tab1, true, Some(tab1)),
        None
    );
    assert_eq!(fs.reconcile_active_web_tab(Some(tab2)), vec![(tab1, true)]);
    assert!(!fs.is_active(Some(tab2)));

    // Ctrl+L (`exit_all_for_ui_reveal`) exits both F11 and HTML5 fullscreen immediately.
    let _ = fs.toggle_f11(Some(tab1), t0);
    let _ = fs.on_content_fullscreen_changed(tab1, true, Some(tab1));
    assert_eq!(fs.exit_all_for_ui_reveal(), vec![(tab1, true)]);
    assert!(!fs.is_active(Some(tab1)));
}

#[test]
fn viewport_transition_guard_pretargets_monitor_and_suppresses_intermediate_canvas_rects() {
    let mut guard = ViewportTransitionGuard::default();
    let t0 = Instant::now();
    let windowed_win = (1280, 820);
    let windowed_vp = ViewportRect {
        x: 0,
        y: 70,
        width: 1280,
        height: 750,
    };
    let monitor = (2560, 1440);

    // Entering fullscreen immediately pre-targets the full monitor viewport.
    assert_eq!(
        guard.begin_enter_fullscreen(windowed_win, windowed_vp, monitor, t0),
        Some(ViewportRect {
            x: 0,
            y: 0,
            width: 2560,
            height: 1440,
        })
    );

    // If GPUI renders `#chrome`-less frame BEFORE `SetWindowPos` expands the HWND,
    // `slot_canvas` sees `(0, 0, 1280, 820)` — guard must suppress it!
    assert_eq!(
        guard.filter_canvas_viewport(
            windowed_win,
            ViewportRect {
                x: 0,
                y: 0,
                width: 1280,
                height: 820,
            },
            t0 + Duration::from_millis(4),
        ),
        None
    );

    // Once `WM_SIZE` delivers the 2560x1440 fullscreen window size, canvas updates pass through.
    let fs_vp = ViewportRect {
        x: 0,
        y: 0,
        width: 2560,
        height: 1440,
    };
    assert_eq!(
        guard.filter_canvas_viewport(monitor, fs_vp, t0 + Duration::from_millis(6)),
        Some(fs_vp)
    );

    // Exiting fullscreen immediately restores the pre-fullscreen viewport and suppresses
    // pre-shrink `(0, 70, 2560, 1370)` frames until the HWND shrinks back to 1280x820.
    let t1 = t0 + Duration::from_secs(1);
    assert_eq!(guard.begin_exit_fullscreen(monitor, t1), Some(windowed_vp));
    assert_eq!(
        guard.filter_canvas_viewport(
            monitor,
            ViewportRect {
                x: 0,
                y: 70,
                width: 2560,
                height: 1370,
            },
            t1 + Duration::from_millis(3),
        ),
        None
    );

    // Once `WM_SIZE` shrinks the window back to 1280x820, even an auto-hidden-tab-adjusted
    // `#chrome` height `(0, 42, 1280, 778)` passes right through.
    let collapsed_vp = ViewportRect {
        x: 0,
        y: 42,
        width: 1280,
        height: 778,
    };
    assert_eq!(
        guard.filter_canvas_viewport(windowed_win, collapsed_vp, t1 + Duration::from_millis(5)),
        Some(collapsed_vp)
    );
}

#[test]
fn startup_restores_previous_tabs_by_default_and_skips_when_disabled() {
    use vetra_core::{SavedSession, SavedTab};

    let unique = format!(
        "vetra-ui-startup-tabs-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let dir = std::env::temp_dir().join(unique);
    let session_path = dir.join("session.cfg");
    let defaults = vec![
        "https://example.com".to_string(),
        "https://www.rust-lang.org".to_string(),
    ];

    // 1. Default settings (restore enabled) with missing session.cfg falls back to initial_urls.
    let mut first_boot = BrowserState::default();
    populate_initial_tabs(
        &mut first_boot,
        &AppSettings::default(),
        &session_path,
        &defaults,
    );
    assert_eq!(first_boot.tabs.len(), 2);
    assert_eq!(first_boot.tabs[0].url, "https://example.com");
    assert_eq!(first_boot.active_tab, Some(first_boot.tabs[0].id));

    // 2. Save a custom session and verify default settings restore it on next startup.
    let saved = SavedSession {
        active_index: 1,
        window: None,
        additional_windows: Vec::new(),
        tabs: vec![
            SavedTab::new("https://first.test/one", "First One", true),
            SavedTab::new("https://second.test/two", "Second Two", false),
        ],
    };
    saved
        .save_to_file(&session_path)
        .expect("write session.cfg");

    let mut restored_state = BrowserState::default();
    populate_initial_tabs(
        &mut restored_state,
        &AppSettings::default(),
        &session_path,
        &defaults,
    );
    assert_eq!(restored_state.tabs.len(), 2);
    assert_eq!(restored_state.tabs[0].url, "https://first.test/one");
    assert_eq!(restored_state.tabs[0].title, "First One");
    assert!(restored_state.tabs[0].pinned);
    assert_eq!(restored_state.tabs[1].url, "https://second.test/two");
    assert_eq!(restored_state.active_tab, Some(restored_state.tabs[1].id));

    // 3. Disabling `restore_previous_tabs` opens `initial_urls` even when session.cfg exists.
    let mut disabled_state = BrowserState::default();
    populate_initial_tabs(
        &mut disabled_state,
        &AppSettings {
            restore_previous_tabs: false,
            ..AppSettings::default()
        },
        &session_path,
        &defaults,
    );
    assert_eq!(disabled_state.tabs.len(), 2);
    assert_eq!(disabled_state.tabs[0].url, "https://example.com");
    assert_eq!(disabled_state.tabs[1].url, "https://www.rust-lang.org");
    assert_eq!(disabled_state.active_tab, Some(disabled_state.tabs[0].id));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn never_history_retention_keeps_in_memory_nav_but_omits_chains_from_disk_and_restore() {
    use vetra_core::{HistoryRetention, Language, SavedSession};

    let unique = format!(
        "vetra-ui-never-retention-session-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let dir = std::env::temp_dir().join(unique);
    let session_path = dir.join("session.cfg");
    let defaults = vec!["https://fallback.test".to_string()];

    // Build a live BrowserState whose active tab navigated A -> B -> C and stepped back to B.
    let mut live_state = BrowserState::default();
    let tab_id = live_state.open_tab("https://alpha.test/1", true);
    live_state.tab_mut(tab_id).unwrap().pinned = true;
    live_state
        .tab_mut(tab_id)
        .unwrap()
        .update_current_nav_title("Alpha 1");
    let _ = live_state
        .tab_mut(tab_id)
        .unwrap()
        .plan_user_url_navigation("https://beta.test/2".to_string(), Language::English);
    live_state
        .tab_mut(tab_id)
        .unwrap()
        .update_current_nav_title("Beta 2");
    let _ = live_state
        .tab_mut(tab_id)
        .unwrap()
        .plan_user_url_navigation("https://gamma.test/3".to_string(), Language::English);
    live_state
        .tab_mut(tab_id)
        .unwrap()
        .update_current_nav_title("Gamma 3");
    let _ = live_state
        .tab_mut(tab_id)
        .unwrap()
        .plan_history_delta_navigation(-1);
    assert!(live_state.tabs[0].can_go_back);
    assert!(live_state.tabs[0].can_go_forward);

    // 1. With `HistoryRetention::Never`, live in-memory state keeps Back/Forward,
    //    while the persisted window snapshot strips `history` down to current page only.
    let never_settings = AppSettings {
        history_retention: HistoryRetention::Never,
        ..AppSettings::default()
    };
    let never_snap =
        super::super::build_persisted_window_session(&live_state, None, &never_settings);
    assert!(
        live_state.tabs[0].can_go_back && live_state.tabs[0].can_go_forward,
        "live in-memory tab must retain Back/Forward during current run"
    );
    assert_eq!(never_snap.tabs.len(), 1);
    assert_eq!(never_snap.tabs[0].url, "https://beta.test/2");
    assert_eq!(never_snap.tabs[0].title, "Beta 2");
    assert!(never_snap.tabs[0].pinned);
    assert!(
        never_snap.tabs[0].history.is_empty() && never_snap.tabs[0].history_index == 0,
        "persisted snapshot under HistoryRetention::Never must not write past/forward steps"
    );

    // 2. Even if an older session.cfg on disk still contains `tab_nav` chains,
    //    restoring on startup under `HistoryRetention::Never` restores only the current page.
    let full_snap =
        super::super::build_persisted_window_session(&live_state, None, &AppSettings::default());
    assert_eq!(full_snap.tabs[0].history.len(), 3);
    SavedSession::from_windows(vec![full_snap])
        .save_to_file(&session_path)
        .expect("write full session.cfg");

    let mut restored_never = BrowserState::default();
    populate_initial_tabs(
        &mut restored_never,
        &never_settings,
        &session_path,
        &defaults,
    );
    assert_eq!(restored_never.tabs.len(), 1);
    assert_eq!(restored_never.tabs[0].url, "https://beta.test/2");
    assert_eq!(restored_never.tabs[0].title, "Beta 2");
    assert!(restored_never.tabs[0].pinned);
    assert!(!restored_never.tabs[0].can_go_back);
    assert!(!restored_never.tabs[0].can_go_forward);
    assert_eq!(restored_never.tabs[0].nav_entries.len(), 1);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fullscreen_toast_copy_builds_localized_inline_exit_sentences() {
    let en_esc =
        super::super::fullscreen_toast_copy(super::super::Language::English, true, Some("F11"));
    assert_eq!(en_esc.prefix, "Press Esc or ");
    assert_eq!(en_esc.action, "Exit");
    assert_eq!(en_esc.suffix, " to leave full screen");

    let ru_f11 =
        super::super::fullscreen_toast_copy(super::super::Language::Russian, false, Some("F11"));
    assert_eq!(ru_f11.prefix, "Нажмите F11 или ");
    assert_eq!(ru_f11.action, "Выйти");
    assert_eq!(ru_f11.suffix, ", чтобы покинуть полноэкранный режим");

    let ru_custom = super::super::fullscreen_toast_copy(
        super::super::Language::Russian,
        false,
        Some("Ctrl+Shift+F"),
    );
    assert_eq!(ru_custom.prefix, "Нажмите Ctrl+Shift+F или ");

    let en_unbound =
        super::super::fullscreen_toast_copy(super::super::Language::English, false, None);
    assert_eq!(en_unbound.prefix, "Click ");
    assert_eq!(en_unbound.action, "Exit");
    let ru_unbound =
        super::super::fullscreen_toast_copy(super::super::Language::Russian, false, None);
    assert_eq!(ru_unbound.prefix, "Нажмите ");
    assert_eq!(ru_unbound.action, "Выйти");
}

#[test]
fn shortcut_capture_state_machine_handles_recording_escape_conflict_replace_and_menu_hints() {
    use super::super::{
        CaptureKeyOutcome, PendingShortcutOp, ShortcutAction, ShortcutBindings, ShortcutEditState,
        confirm_pending_shortcut_conflict, record_key_during_capture,
        resolve_tab_context_menu_hints,
    };

    let mut bindings = ShortcutBindings::default();
    let mut edit = ShortcutEditState::Recording {
        action: ShortcutAction::DuplicateTab,
        replace_index: None,
    };

    // Unmodified non-function keys (such as Space or PageDown) are consumed during recording
    // without scrolling the settings page or closing recording.
    assert_eq!(
        record_key_during_capture(&mut edit, &mut bindings, false, false, false, "space"),
        CaptureKeyOutcome::ConsumedNoSave
    );
    assert!(matches!(edit, ShortcutEditState::Recording { .. }));

    // Escape cancels recording cleanly.
    assert_eq!(
        record_key_during_capture(&mut edit, &mut bindings, false, false, false, "escape"),
        CaptureKeyOutcome::ConsumedNoSave
    );
    assert_eq!(edit, ShortcutEditState::Idle);

    // Recording a free Cyrillic chord normalizes and saves immediately.
    edit = ShortcutEditState::Recording {
        action: ShortcutAction::DuplicateTab,
        replace_index: None,
    };
    assert_eq!(
        record_key_during_capture(&mut edit, &mut bindings, true, true, false, "В"),
        CaptureKeyOutcome::SavedAndChanged
    );
    assert_eq!(edit, ShortcutEditState::Idle);
    assert_eq!(
        bindings.shortcuts_for(ShortcutAction::DuplicateTab),
        &["ctrl+shift+d".to_string()]
    );

    // Recording an already-assigned shortcut transitions into Conflict without overwriting yet.
    edit = ShortcutEditState::Recording {
        action: ShortcutAction::UnloadTab,
        replace_index: None,
    };
    assert_eq!(
        record_key_during_capture(&mut edit, &mut bindings, true, false, false, "w"),
        CaptureKeyOutcome::ConsumedNoSave
    );
    assert_eq!(
        edit,
        ShortcutEditState::Conflict {
            action: ShortcutAction::UnloadTab,
            conflicting_action: ShortcutAction::CloseTab,
            pending: PendingShortcutOp::Assign {
                replace_index: None,
                shortcut: "ctrl+w".to_string(),
            },
        }
    );
    assert_eq!(
        bindings.shortcuts_for(ShortcutAction::CloseTab),
        &["ctrl+w".to_string(), "ctrl+f4".to_string()]
    );

    // Confirming Replace steals Ctrl+W from CloseTab -> CloseTab hint updates to Ctrl+F4,
    // and UnloadTab hint updates to Ctrl+W!
    assert!(confirm_pending_shortcut_conflict(&mut edit, &mut bindings));
    assert_eq!(edit, ShortcutEditState::Idle);
    let hints = resolve_tab_context_menu_hints(&bindings);
    assert_eq!(hints.close_tab.as_deref(), Some("Ctrl+F4"));
    assert_eq!(hints.unload_tab.as_deref(), Some("Ctrl+W"));
    assert_eq!(hints.duplicate.as_deref(), Some("Ctrl+Shift+D"));
}

#[test]
fn link_click_state_machine_handles_dropdown_conflict_replace_per_row_reset_and_reset_all() {
    use super::super::{
        LinkClickSelectOutcome, ShortcutBindings, are_all_shortcuts_and_link_clicks_default,
        confirm_pending_link_click_conflict, reset_link_click_action, select_link_click_gesture,
    };
    use crate::pages::{LinkClickEditState, PendingLinkClickOp};
    use vetra_core::{LinkClickBindings, LinkClickGesture, LinkOpenAction};

    let shortcuts = ShortcutBindings::default();
    let mut links = LinkClickBindings::default();
    let mut edit = LinkClickEditState::Selecting {
        action: LinkOpenAction::ForegroundTab,
        replace_index: Some(0),
    };
    assert!(are_all_shortcuts_and_link_clicks_default(
        &shortcuts, &links
    ));

    // Selecting the same gesture already at slot 0 closes the dropdown with NoChange.
    assert_eq!(
        select_link_click_gesture(
            &mut edit,
            &mut links,
            LinkOpenAction::ForegroundTab,
            Some(0),
            LinkClickGesture::ShiftMiddleClick,
        ),
        LinkClickSelectOutcome::NoChange
    );
    assert_eq!(edit, LinkClickEditState::Idle);

    // Selecting Shift+Click (owned by NewWindow) transitions to Conflict without mutating yet.
    assert_eq!(
        select_link_click_gesture(
            &mut edit,
            &mut links,
            LinkOpenAction::ForegroundTab,
            Some(0),
            LinkClickGesture::ShiftClick,
        ),
        LinkClickSelectOutcome::ConflictPending
    );
    assert_eq!(
        edit,
        LinkClickEditState::Conflict {
            action: LinkOpenAction::ForegroundTab,
            conflicting_action: LinkOpenAction::NewWindow,
            pending: PendingLinkClickOp::Assign {
                replace_index: Some(0),
                gesture: LinkClickGesture::ShiftClick,
            },
        }
    );

    // Confirming Replace steals Shift+Click into ForegroundTab slot 0 and marks bindings non-default.
    assert!(confirm_pending_link_click_conflict(&mut edit, &mut links));
    assert_eq!(edit, LinkClickEditState::Idle);
    assert!(!are_all_shortcuts_and_link_clicks_default(
        &shortcuts, &links
    ));
    assert_eq!(
        links.gestures_for(LinkOpenAction::ForegroundTab),
        &[
            LinkClickGesture::ShiftClick,
            LinkClickGesture::CtrlShiftClick
        ]
    );
    assert_eq!(links.gestures_for(LinkOpenAction::NewWindow), []);

    // Per-row Reset on NewWindow enters Conflict because Shift+Click is now on ForegroundTab.
    assert_eq!(
        reset_link_click_action(&mut edit, &mut links, LinkOpenAction::NewWindow),
        LinkClickSelectOutcome::ConflictPending
    );
    assert_eq!(
        edit,
        LinkClickEditState::Conflict {
            action: LinkOpenAction::NewWindow,
            conflicting_action: LinkOpenAction::ForegroundTab,
            pending: PendingLinkClickOp::ResetAction {
                conflicting_gesture: LinkClickGesture::ShiftClick,
            },
        }
    );
    assert!(confirm_pending_link_click_conflict(&mut edit, &mut links));
    assert!(links.is_action_default(LinkOpenAction::NewWindow));
}
