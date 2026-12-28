use super::{
    CONTENT_FULLSCREEN_EXIT_TIMEOUT, FullscreenState, NAV_CONTROL_INNER_HEIGHT_PX,
    TAB_CONTROL_INNER_HEIGHT_PX, TabLeadingVisual, TopEdgePointerSample, ViewportTransitionGuard,
    address_text_vertical_positions, apply_initial_auto_hide, collect_intercepted_shortcuts,
    format_window_title, next_top_edge_state, populate_initial_tabs,
    prepare_settings_file_for_reveal, resolve_new_tab_btn_style, resolve_profile_dir_path,
    resolve_tab_leading_visual, should_reduce_motion, tab_css_classes,
};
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
    apply_initial_auto_hide(
        &mut hidden_state,
        &AppSettings {
            auto_hide_tabs: true,
            ..AppSettings::default()
        },
    );
    assert!(
        !hidden_state.is_panel_visible("tab-bar"),
        "expected tab-bar to start hidden when auto_hide_tabs is enabled"
    );
    assert!(hidden_state.is_panel_visible("url-bar"));

    let mut visible_state = BrowserState::new(UnloadPolicy::default());
    apply_initial_auto_hide(
        &mut visible_state,
        &AppSettings {
            auto_hide_tabs: false,
            ..AppSettings::default()
        },
    );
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
fn default_theme_omits_status_bar_rule() {
    let sheet = parse_stylesheet(include_str!("../../../../assets/default_theme.css"))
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
    se.load_script(include_str!("../../../../assets/default_init.js"))
        .expect("load default_init.js");

    let mut bindings = super::ShortcutBindings::default();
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
        "f11",
        "ctrl+,",
        "ctrl+1",
        "ctrl+9",
    ] {
        assert!(
            shortcuts.iter().any(|s| s == expected),
            "expected {expected} in intercepted shortcuts {shortcuts:?}"
        );
    }
    for removed in ["ctrl+b", "ctrl+shift+b", "ctrl+shift+d", "ctrl+f"] {
        assert!(
            !shortcuts.iter().any(|s| s == removed),
            "did not expect {removed} in default intercepted shortcuts {shortcuts:?}"
        );
    }

    // Removing Ctrl+W from settings removes it from CEF interception; assigning a custom key adds it.
    assert!(bindings.remove_shortcut_at(super::ShortcutAction::CloseTab, 0));
    bindings
        .assign_shortcut(
            super::ShortcutAction::DuplicateTab,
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

    let resolved_file = prepare_settings_file_for_reveal(
        &settings_path,
        &AppSettings {
            auto_hide_tabs: true,
            ..AppSettings::default()
        },
    );
    assert!(resolved_file.is_absolute());
    assert!(!resolved_file.to_string_lossy().starts_with(r"\\?\"));
    assert!(resolved_file.exists());
    assert_eq!(
        AppSettings::load_from_file(&resolved_file),
        AppSettings {
            auto_hide_tabs: true,
            ..AppSettings::default()
        }
    );

    // Must not overwrite an existing user-edited settings.cfg
    std::fs::write(&resolved_file, "# user comment\nauto_hide_tabs = false\n")
        .expect("write custom settings.cfg");
    let preserved = prepare_settings_file_for_reveal(
        &settings_path,
        &AppSettings {
            auto_hide_tabs: true,
            ..AppSettings::default()
        },
    );
    let raw = std::fs::read_to_string(&preserved).expect("read preserved settings.cfg");
    assert!(raw.contains("# user comment"));
    assert!(!AppSettings::parse(&raw).auto_hide_tabs);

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
    let sheet = parse_stylesheet(include_str!("../../../../assets/default_theme.css"))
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
    let sheet = parse_stylesheet(include_str!("../../../../assets/default_theme.css"))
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
        r#"
            .tab { padding: 5px 10px; border-radius: 7px; border: 1px solid #2c3142; }
            .nav-btn { padding: 8px 14px; border-radius: 4px; border: 1px solid #2d3345; }
            "#,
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
    assert!(fs.toggle_f11(Some(tab1), t0).is_empty());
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
    assert!(fs.toggle_f11(Some(tab1), t0).is_empty());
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
    let never_snap = super::build_persisted_window_session(&live_state, None, &never_settings);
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
        super::build_persisted_window_session(&live_state, None, &AppSettings::default());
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
    let en_esc = super::fullscreen_toast_copy(super::Language::English, true, Some("F11"));
    assert_eq!(en_esc.prefix, "Press Esc or ");
    assert_eq!(en_esc.action, "Exit");
    assert_eq!(en_esc.suffix, " to leave full screen");

    let ru_f11 = super::fullscreen_toast_copy(super::Language::Russian, false, Some("F11"));
    assert_eq!(ru_f11.prefix, "Нажмите F11 или ");
    assert_eq!(ru_f11.action, "Выйти");
    assert_eq!(ru_f11.suffix, ", чтобы покинуть полноэкранный режим");

    let ru_custom =
        super::fullscreen_toast_copy(super::Language::Russian, false, Some("Ctrl+Shift+F"));
    assert_eq!(ru_custom.prefix, "Нажмите Ctrl+Shift+F или ");

    let en_unbound = super::fullscreen_toast_copy(super::Language::English, false, None);
    assert_eq!(en_unbound.prefix, "Click ");
    assert_eq!(en_unbound.action, "Exit");
    let ru_unbound = super::fullscreen_toast_copy(super::Language::Russian, false, None);
    assert_eq!(ru_unbound.prefix, "Нажмите ");
    assert_eq!(ru_unbound.action, "Выйти");
}

#[test]
fn shortcut_capture_state_machine_handles_recording_escape_conflict_replace_and_menu_hints() {
    use super::{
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
    use super::{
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
    assert!(links.gestures_for(LinkOpenAction::NewWindow).is_empty());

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

#[cfg(target_os = "windows")]
#[test]
fn popup_noactivate_hook_sets_exstyle_and_returns_ma_noactivate_without_eating_clicks() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, GWL_EXSTYLE, GWLP_WNDPROC,
        GetWindowLongPtrW, MA_ACTIVATE, MA_NOACTIVATE, SendMessageW, SetWindowLongPtrW,
        WM_LBUTTONDOWN, WM_MOUSEACTIVATE, WS_EX_NOACTIVATE, WS_POPUP,
    };

    static CLICKS: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "system" fn fake_gpui_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_MOUSEACTIVATE {
            return MA_ACTIVATE as LRESULT;
        }
        if msg == WM_LBUTTONDOWN {
            CLICKS.fetch_add(1, Ordering::SeqCst);
            return 0;
        }
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    CLICKS.store(0, Ordering::SeqCst);
    let class_static: Vec<u16> = "STATIC\0".encode_utf16().collect();
    let title: Vec<u16> = "vetra-noactivate-test\0".encode_utf16().collect();

    unsafe {
        let hwnd = CreateWindowExW(
            0,
            class_static.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            100,
            40,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        assert!(!hwnd.is_null(), "expected test popup HWND");
        let fn_ptr: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
            fake_gpui_wndproc;
        let _ = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, fn_ptr as usize as isize);

        // Calling twice must be idempotent (never self-recursing on `GWLP_WNDPROC`).
        super::ensure_noactivate_popup_hwnd(hwnd);
        super::ensure_noactivate_popup_hwnd(hwnd);

        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let ma_res = SendMessageW(hwnd, WM_MOUSEACTIVATE, 0, 0);
        let _ = SendMessageW(hwnd, WM_LBUTTONDOWN, 1, 0);
        let _ = DestroyWindow(hwnd);

        assert_ne!(
            ex_style & (WS_EX_NOACTIVATE as isize),
            0,
            "expected WS_EX_NOACTIVATE on fullscreen toast HWND"
        );
        assert_eq!(
            ma_res, MA_NOACTIVATE as LRESULT,
            "expected WM_MOUSEACTIVATE to return MA_NOACTIVATE instead of MA_ACTIVATE"
        );
        assert_eq!(
            CLICKS.load(Ordering::SeqCst),
            1,
            "expected mouse clicks to still dispatch after MA_NOACTIVATE"
        );
    }
}

#[cfg(target_os = "windows")]
#[test]
fn quiesce_removed_gpui_hwnd_absorbs_late_paint_resize_and_hittest_while_forwarding_destroy() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{GetUpdateRect, InvalidateRect};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_WNDPROC, HTCLIENT, HTNOWHERE,
        SendMessageW, SetWindowLongPtrW, WM_DESTROY, WM_MOUSEMOVE, WM_MOVE, WM_NCDESTROY,
        WM_NCHITTEST, WM_PAINT, WM_SIZE, WS_POPUP,
    };

    static LATE_CALLBACKS: AtomicUsize = AtomicUsize::new(0);
    static DESTROYS: AtomicUsize = AtomicUsize::new(0);
    static NCDESTROYS: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "system" fn fake_gpui_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_PAINT | WM_SIZE | WM_MOVE | WM_MOUSEMOVE => {
                LATE_CALLBACKS.fetch_add(1, Ordering::SeqCst);
                0
            }
            WM_NCHITTEST => {
                LATE_CALLBACKS.fetch_add(1, Ordering::SeqCst);
                HTCLIENT as LRESULT
            }
            WM_DESTROY => {
                DESTROYS.fetch_add(1, Ordering::SeqCst);
                0
            }
            WM_NCDESTROY => {
                NCDESTROYS.fetch_add(1, Ordering::SeqCst);
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    LATE_CALLBACKS.store(0, Ordering::SeqCst);
    DESTROYS.store(0, Ordering::SeqCst);
    NCDESTROYS.store(0, Ordering::SeqCst);
    let class_static: Vec<u16> = "STATIC\0".encode_utf16().collect();
    let title: Vec<u16> = "vetra-quiesce-test\0".encode_utf16().collect();

    unsafe {
        let hwnd = CreateWindowExW(
            0,
            class_static.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            120,
            50,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        assert!(!hwnd.is_null(), "expected test popup HWND");
        let fn_ptr: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
            fake_gpui_wndproc;
        let _ = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, fn_ptr as usize as isize);

        // Chain over `ensure_noactivate_popup_hwnd` and ensure double-call AND late post-removal
        // subclass attempts (`sync_fullscreen_toast_hwnd` / `make_popup_hwnd_clickthrough`) stay
        // acyclic and never overwrite `ORIG_WNDPROC_PROP` into a `CallWindowProcW` loop.
        super::ensure_noactivate_popup_hwnd(hwnd);
        super::quiesce_removed_gpui_hwnd(hwnd as usize);
        super::quiesce_removed_gpui_hwnd(hwnd as usize);
        super::ensure_noactivate_popup_hwnd(hwnd);
        super::make_popup_hwnd_clickthrough(hwnd as usize);

        let _ = InvalidateRect(hwnd, std::ptr::null(), 0);
        let _ = SendMessageW(hwnd, WM_PAINT, 0, 0);
        assert_eq!(
            GetUpdateRect(hwnd, std::ptr::null_mut(), 0),
            0,
            "WM_PAINT on quiesced HWND must validate update region so Windows does not spin"
        );
        let _ = SendMessageW(hwnd, WM_SIZE, 0, (40 << 16) | 120);
        let _ = SendMessageW(hwnd, WM_MOVE, 0, 0);
        let _ = SendMessageW(hwnd, WM_MOUSEMOVE, 0, 0);
        let ht = SendMessageW(hwnd, WM_NCHITTEST, 0, 0);
        assert_eq!(ht, HTNOWHERE as LRESULT);
        assert_eq!(
            LATE_CALLBACKS.load(Ordering::SeqCst),
            0,
            "late messages after remove_window must not invoke dead GPUI WindowId callbacks"
        );

        let _ = DestroyWindow(hwnd);
        assert_eq!(DESTROYS.load(Ordering::SeqCst), 1);
        assert_eq!(NCDESTROYS.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn popup_close_slots_preserve_in_flight_exit_on_redundant_animated_close() {
    use super::{PopupCloseDisposition, advance_popup_close_slots};

    let mut active = Some(10_u32);
    let mut active_hwnd = 0x1000_usize;
    let mut closing = None;
    let mut closing_hwnd = 0_usize;
    let mut tracked_hwnds = vec![0x1000_usize, 0x2000_usize];

    // First animated close (e.g. `spawn_popup_dismiss_watcher` on mouse-down) moves active -> closing.
    let first = advance_popup_close_slots(
        &mut active,
        &mut active_hwnd,
        &mut closing,
        &mut closing_hwnd,
        &mut tracked_hwnds,
        false,
        true,
    );
    assert_eq!(
        first,
        PopupCloseDisposition::AnimateExit {
            closing: 10,
            replaced_closing: None,
        }
    );
    assert_eq!(active, None);
    assert_eq!(active_hwnd, 0);
    assert_eq!(closing, Some(10));
    assert_eq!(closing_hwnd, 0x1000);
    assert_eq!(tracked_hwnds, vec![0x2000]);

    // Second animated close milliseconds later (e.g. button `on_mouse_down` -> `dismiss_all_popup_menus`)
    // MUST NOT destroy `closing`, preventing 1-frame snap flicker.
    let second = advance_popup_close_slots(
        &mut active,
        &mut active_hwnd,
        &mut closing,
        &mut closing_hwnd,
        &mut tracked_hwnds,
        false,
        true,
    );
    assert_eq!(
        second,
        PopupCloseDisposition::NothingToAnimate {
            flushed_closing: None,
        }
    );
    assert_eq!(closing, Some(10));
    assert_eq!(closing_hwnd, 0x1000);

    // An explicit immediate close (e.g. browser window teardown or resize) flushes `closing`.
    let third = advance_popup_close_slots(
        &mut active,
        &mut active_hwnd,
        &mut closing,
        &mut closing_hwnd,
        &mut tracked_hwnds,
        true,
        true,
    );
    assert_eq!(
        third,
        PopupCloseDisposition::NothingToAnimate {
            flushed_closing: Some(10),
        }
    );
    assert_eq!(closing, None);
    assert_eq!(closing_hwnd, 0);
}

#[cfg(target_os = "windows")]
#[test]
fn hidden_popup_configure_resizes_frameless_offscreen_before_show() {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GetClientRect, IsWindowVisible, WS_OVERLAPPEDWINDOW,
    };

    static CLASS_NAME: &[u16] = &[
        b'S' as u16,
        b't' as u16,
        b'a' as u16,
        b't' as u16,
        b'i' as u16,
        b'c' as u16,
        0,
    ];

    unsafe {
        let hwnd = CreateWindowExW(
            0,
            CLASS_NAME.as_ptr(),
            CLASS_NAME.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            100,
            100,
            300,
            200,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        assert!(!hwnd.is_null());

        super::configure_frameless_popup_menu_hwnd_hidden(
            hwnd as usize,
            240,
            180,
            252.0,
            310.0,
            1.0,
            false,
        );
        assert_eq!(
            IsWindowVisible(hwnd),
            0,
            "hidden configure must strip frame and resize client rect before revealing HWND"
        );
        let mut client = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        assert_ne!(GetClientRect(hwnd, &mut client), 0);
        assert_eq!(
            (client.right - client.left, client.bottom - client.top),
            (252, 310)
        );

        super::show_noactivate_popup_hwnd(hwnd as usize, true, false);
        assert_ne!(IsWindowVisible(hwnd), 0);

        let _ = DestroyWindow(hwnd);
    }
}

#[test]
fn resolve_initial_window_placement_handles_multimonitor_dpi_taskbar_and_unplugged_display() {
    use super::{
        DisplayLayoutSnapshot, SavedWindowPlacement, WindowBounds, bounds, point, px,
        resolve_initial_window_placement, size,
    };
    use gpui::DisplayId;

    let primary_id = DisplayId::new(1);
    let secondary_id = DisplayId::new(2);
    // Simulate 4K primary @ 150% DPI (logical 0..2560 x 0..1440) + 4K secondary @ 200% DPI
    // (physical x=3840..7680 => GPUI logical 1920..3840, overlapping 1920..2560!).
    let displays = vec![
        DisplayLayoutSnapshot {
            display_id: primary_id,
            uuid: Some("mon-primary".to_string()),
            bounds: bounds(point(px(0.0), px(0.0)), size(px(2560.0), px(1440.0))),
            visible_bounds: bounds(point(px(0.0), px(48.0)), size(px(2560.0), px(1392.0))),
            is_primary: true,
        },
        DisplayLayoutSnapshot {
            display_id: secondary_id,
            uuid: Some("mon-secondary".to_string()),
            bounds: bounds(point(px(1920.0), px(0.0)), size(px(1920.0), px(1080.0))),
            visible_bounds: bounds(point(px(1920.0), px(0.0)), size(px(1920.0), px(1032.0))),
            is_primary: false,
        },
    ];

    // 1. Overlapping logical coordinate (x=2000, w=1000 => center=2500 inside both 0..2560 and 1920..3840)
    // must match secondary display via `display_uuid` instead of primary!
    let on_secondary = SavedWindowPlacement::new(
        2000.0,
        60.0,
        1000.0,
        720.0,
        false,
        Some("mon-secondary".to_string()),
    )
    .unwrap();
    let resolved_sec = resolve_initial_window_placement(Some(&on_secondary), &displays, true);
    assert!(resolved_sec.display_id == Some(secondary_id));
    assert_eq!(
        resolved_sec.window_bounds,
        WindowBounds::Windowed(bounds(
            point(px(2000.0), px(60.0)),
            size(px(1000.0), px(720.0)),
        ))
    );

    // 2. Top-docked taskbar on Windows (`visible_bounds.origin.y == 48`, `bounds.origin.y == 0`):
    // Win32 workspace coordinate `y = 0` must NOT be pushed down to 48!
    let top_taskbar_win = SavedWindowPlacement::new(
        80.0,
        0.0,
        1280.0,
        900.0,
        false,
        Some("mon-primary".to_string()),
    )
    .unwrap();
    let resolved_top = resolve_initial_window_placement(Some(&top_taskbar_win), &displays, true);
    assert!(resolved_top.display_id == Some(primary_id));
    assert_eq!(
        resolved_top.window_bounds,
        WindowBounds::Windowed(bounds(
            point(px(80.0), px(0.0)),
            size(px(1280.0), px(900.0)),
        ))
    );

    // 3. Maximized window on secondary monitor restores as `WindowBounds::Maximized(restore_bounds)`.
    let max_secondary = SavedWindowPlacement::new(
        2100.0,
        90.0,
        1100.0,
        700.0,
        true,
        Some("mon-secondary".to_string()),
    )
    .unwrap();
    let resolved_max = resolve_initial_window_placement(Some(&max_secondary), &displays, true);
    assert!(resolved_max.display_id == Some(secondary_id));
    assert_eq!(
        resolved_max.window_bounds,
        WindowBounds::Maximized(bounds(
            point(px(2100.0), px(90.0)),
            size(px(1100.0), px(700.0)),
        ))
    );

    // 4. Unplugged monitor (`mon-unplugged` at x=5000, size=3000x2000 larger than laptop primary):
    // falls back to primary monitor, clamps size to fit primary work area (2560x1392), and clamps onto screen.
    let unplugged = SavedWindowPlacement::new(
        5000.0,
        300.0,
        3000.0,
        2000.0,
        false,
        Some("mon-unplugged".to_string()),
    )
    .unwrap();
    let resolved_unplugged =
        resolve_initial_window_placement(Some(&unplugged), &displays[..1], true);
    assert!(resolved_unplugged.display_id == Some(primary_id));
    assert_eq!(
        resolved_unplugged.window_bounds,
        WindowBounds::Windowed(bounds(
            point(px(0.0), px(0.0)),
            size(px(2560.0), px(1392.0)),
        ))
    );
}

#[test]
fn tracked_window_placement_preserves_pre_fullscreen_and_pre_minimize_states() {
    use super::{SampledWindowState, SavedWindowPlacement, next_tracked_window_placement};

    let windowed =
        SavedWindowPlacement::new(220.0, 140.0, 1360.0, 860.0, false, Some("m1".to_string()))
            .unwrap();
    let tracked = next_tracked_window_placement(
        None,
        SampledWindowState::Windowed {
            bounds: (220.0, 140.0, 1360.0, 860.0),
        },
        Some("m1".to_string()),
    );
    assert_eq!(tracked, Some(windowed.clone()));

    // Entering fullscreen must keep the pre-fullscreen windowed placement untouched.
    let during_fs = next_tracked_window_placement(
        tracked.as_ref(),
        SampledWindowState::Fullscreen,
        Some("m1".to_string()),
    );
    assert_eq!(during_fs, Some(windowed.clone()));

    // Maximizing updates `maximized = true` while keeping restore bounds; entering fullscreen
    // from maximized preserves `maximized = true`.
    let maximized = next_tracked_window_placement(
        during_fs.as_ref(),
        SampledWindowState::Maximized {
            restore_bounds: (220.0, 140.0, 1360.0, 860.0),
        },
        Some("m1".to_string()),
    );
    assert_eq!(
        maximized,
        SavedWindowPlacement::new(220.0, 140.0, 1360.0, 860.0, true, Some("m1".to_string()))
    );
    let fs_from_max = next_tracked_window_placement(
        maximized.as_ref(),
        SampledWindowState::Fullscreen,
        Some("m1".to_string()),
    );
    assert_eq!(fs_from_max, maximized);

    // Minimizing from maximized (`WPF_RESTORETOMAXIMIZED`) preserves maximized + restore bounds
    // and marks `minimized = true`.
    let min_from_max = next_tracked_window_placement(
        maximized.as_ref(),
        SampledWindowState::Minimized {
            restore_to_maximized: true,
            restore_bounds: Some((220.0, 140.0, 1360.0, 860.0)),
        },
        None,
    );
    assert_eq!(
        min_from_max,
        maximized.clone().map(|p| p.with_minimized(true))
    );

    // Restoring back to maximized or windowed clears `minimized = false`.
    let restored_max = next_tracked_window_placement(
        min_from_max.as_ref(),
        SampledWindowState::Maximized {
            restore_bounds: (220.0, 140.0, 1360.0, 860.0),
        },
        None,
    );
    assert_eq!(restored_max, maximized);

    // Cascading from a minimized window clears `minimized = false` and `z_order = None`.
    let cascaded = super::cascade_window_placement(
        min_from_max
            .as_ref()
            .map(|p| p.clone().with_z_order(Some(1)))
            .as_ref(),
    )
    .unwrap();
    assert!(!cascaded.minimized);
    assert!(cascaded.maximized);
    assert_eq!(cascaded.z_order, None);
}

#[test]
fn tab_bar_layout_caps_at_max_width_shrinks_uniformly_and_overflows_without_oscillation() {
    use super::{TabBarLayoutInput, compute_tab_bar_layout};

    // 1. Few tabs (3 tabs in 1200px inner bar): each tab stays at max 240px,
    // strip wraps tightly around the 3 tabs (3*240 + 2*6 = 732px) so `+` sits right after tab 3.
    let few = compute_tab_bar_layout(TabBarLayoutInput {
        bar_inner_width_px: 1200.0,
        scale_factor: 1.0,
        live_tab_factors: &[1.0; 3],
        closing_ghosts_width_px: 0.0,
        min_tab_width_px: 80.0,
        max_tab_width_px: 240.0,
        gap_px: 6.0,
        new_tab_btn_width_px: 28.0,
        scroll_btn_width_px: 24.0,
        arrows_phase: None,
    });
    assert!(!few.is_overflowing);
    assert!(!few.show_scroll_buttons);
    assert!((few.base_tab_width_px - 240.0).abs() < 1e-3);
    assert_eq!(few.extra_device_px_tabs, 0);
    assert!((few.strip_viewport_width_px - 732.0).abs() < 1e-3);
    assert_eq!(few.max_scroll_px, 0.0);

    // 2. Medium tab count (8 tabs in 1200px inner bar):
    // avail_without_arrows = 1200 - 28 - 6 = 1166; minus 7*6=42 gaps => 1124 / 8 = 140px base
    // with +1px distributed across the first 4 tabs (4*141 + 4*140 + 42 = 1166px exact).
    let shrunk = compute_tab_bar_layout(TabBarLayoutInput {
        bar_inner_width_px: 1200.0,
        scale_factor: 1.0,
        live_tab_factors: &[1.0; 8],
        closing_ghosts_width_px: 0.0,
        min_tab_width_px: 80.0,
        max_tab_width_px: 240.0,
        gap_px: 6.0,
        new_tab_btn_width_px: 28.0,
        scroll_btn_width_px: 24.0,
        arrows_phase: None,
    });
    assert!(!shrunk.is_overflowing);
    assert!(!shrunk.show_scroll_buttons);
    assert!((shrunk.base_tab_width_px - 140.0).abs() < 1e-3);
    assert_eq!(shrunk.extra_device_px_tabs, 4);
    assert!((shrunk.strip_viewport_width_px - 1166.0).abs() < 1e-3);
    assert_eq!(shrunk.max_scroll_px, 0.0);

    // 3. Overflowing tabs (16 tabs in 1200px inner bar):
    // Clamp at min 80px, show `‹` and `›` scroll buttons, reserve `+` on the right.
    let over = compute_tab_bar_layout(TabBarLayoutInput {
        bar_inner_width_px: 1200.0,
        scale_factor: 1.0,
        live_tab_factors: &[1.0; 16],
        closing_ghosts_width_px: 0.0,
        min_tab_width_px: 80.0,
        max_tab_width_px: 240.0,
        gap_px: 6.0,
        new_tab_btn_width_px: 28.0,
        scroll_btn_width_px: 24.0,
        arrows_phase: None,
    });
    assert!(over.is_overflowing);
    assert!(over.show_scroll_buttons);
    assert!((over.base_tab_width_px - 80.0).abs() < 1e-3);
    // 1166 - 2 * (24 + 6) = 1106px viewport; content = 16*80 + 15*6 = 1370px; max_scroll = 264px.
    assert!((over.strip_viewport_width_px - 1106.0).abs() < 1e-3);
    assert!((over.max_scroll_px - 264.0).abs() < 1e-3);

    // 4. Exact overflow threshold sweep (13 tabs: min content = 13*80 + 12*6 = 1112px;
    // plus `+` 28 + 6 = 1146px): sweeping window width across 1140..=1152 must flip cleanly
    // once with positive `max_scroll_px` whenever `is_overflowing` is true.
    let mut prev_overflow = true;
    let mut transitions = 0;
    for w in 1140..=1152 {
        let l = compute_tab_bar_layout(TabBarLayoutInput {
            bar_inner_width_px: w as f32,
            scale_factor: 1.0,
            live_tab_factors: &[1.0; 13],
            closing_ghosts_width_px: 0.0,
            min_tab_width_px: 80.0,
            max_tab_width_px: 240.0,
            gap_px: 6.0,
            new_tab_btn_width_px: 28.0,
            scroll_btn_width_px: 24.0,
            arrows_phase: None,
        });
        if l.is_overflowing != prev_overflow {
            transitions += 1;
            prev_overflow = l.is_overflowing;
        }
        if l.is_overflowing {
            assert!(
                l.max_scroll_px > 10.0,
                "expected real scroll range at w={w}"
            );
        } else {
            assert_eq!(l.max_scroll_px, 0.0);
        }
    }
    assert_eq!(transitions, 1, "expected monotonic single threshold flip");

    // 5. Newly opening 16th tab (`factor = 0.25`) keeps `settled_max_scroll_px` at full 16-tab
    // scroll range (264px) even while its live animated width is still expanding.
    let mut opening_factors = [1.0_f32; 16];
    opening_factors[15] = 0.25;
    let opening_over = compute_tab_bar_layout(TabBarLayoutInput {
        bar_inner_width_px: 1200.0,
        scale_factor: 1.0,
        live_tab_factors: &opening_factors,
        closing_ghosts_width_px: 0.0,
        min_tab_width_px: 80.0,
        max_tab_width_px: 240.0,
        gap_px: 6.0,
        new_tab_btn_width_px: 28.0,
        scroll_btn_width_px: 24.0,
        arrows_phase: None,
    });
    assert!((opening_over.settled_max_scroll_px - 264.0).abs() < 1e-3);
}

#[test]
fn reveal_tab_scroll_target_keeps_visible_tabs_steady_and_scrolls_clipped_or_new_tabs_in_view() {
    use super::compute_reveal_tab_scroll_target;

    // 16 tabs * 80px + 15 * 6px = 1370px content inside 1106px viewport (max_scroll = 264px).
    // Tab 2 (left = 172, right = 252) is already inside [100, 1206] -> no scroll jump.
    assert!(
        (compute_reveal_tab_scroll_target(2, 16, 80.0, 6.0, 1106.0, 100.0) - 100.0).abs() < 1e-3
    );

    // Newly opened tab 15 at end (left = 1290, right = 1370) scrolls flush to right edge (264.0).
    assert!(
        (compute_reveal_tab_scroll_target(15, 16, 80.0, 6.0, 1106.0, 0.0) - 264.0).abs() < 1e-3
    );

    // Activating tab 1 on the left (left = 86) while scrolled to 264 scrolls left to 86.0.
    assert!(
        (compute_reveal_tab_scroll_target(1, 16, 80.0, 6.0, 1106.0, 264.0) - 86.0).abs() < 1e-3
    );
}

#[test]
fn theme_min_tab_width_and_compact_chrome_adapt_to_custom_css_padding_borders_and_gaps() {
    use super::{resolve_tab_compact_chrome, resolve_theme_min_tab_width_px};
    use vetra_core::style::parse_stylesheet;

    let default_sheet = parse_stylesheet(include_str!("../../../../assets/default_theme.css"))
        .expect("parse default_theme.css");
    // Default `.tab`: padding 9+6=15px, border 1+1=2px, icon 16px, gap 6px, close 18px => 57px.
    assert_eq!(resolve_theme_min_tab_width_px(&default_sheet), 57);

    // Wide tab (160px, default theme): shows title and close button (no snowflake icon).
    let wide = resolve_tab_compact_chrome(160.0, 17.0, 6.0, 13.0);
    assert!(wide.show_title);

    // Default min width (80px, default theme): title + `×` fit cleanly.
    let default_min = resolve_tab_compact_chrome(80.0, 17.0, 6.0, 13.0);
    assert!(default_min.show_title);

    // At default theme's 57px floor: `×` always stays visible while title hides cleanly so no
    // second 6px gap overflows the tab box.
    let floor_default = resolve_tab_compact_chrome(57.0, 17.0, 6.0, 13.0);
    assert!(!floor_default.show_title);

    // Wide custom theme: padding 20+20=40px, border 2+2=4px, gap 10px => 44 + 16 + 10 + 18 = 88px.
    let wide_sheet = parse_stylesheet(
        ".tab { padding: 6px 20px; border: 2px solid #445566; gap: 10px; font-size: 15px; }",
    )
    .expect("parse wide theme");
    assert_eq!(resolve_theme_min_tab_width_px(&wide_sheet), 88);
    // At 96px in the wide theme, adding a title (+10px second gap + text) would clip `×`, so
    // `show_title` stays false until there is real room (>= 111px).
    let wide_at_96 = resolve_tab_compact_chrome(96.0, 44.0, 10.0, 15.0);
    assert!(!wide_at_96.show_title);
    let wide_at_116 = resolve_tab_compact_chrome(116.0, 44.0, 10.0, 15.0);
    assert!(wide_at_116.show_title);

    // Active-state thicker border is accounted for so activating a min-width tab never clips `×`.
    let active_border_sheet = parse_stylesheet(
        ".tab { padding: 4px 8px; border: 1px solid #222; } .active { border: 3px solid #fff; }",
    )
    .expect("parse active border theme");
    // padding 16px + active border 6px + icon 16px + gap 6px + close 18px = 62px.
    assert_eq!(resolve_theme_min_tab_width_px(&active_border_sheet), 62);

    // Explicit CSS `min-width` raises the floor when larger than icon + close geometry.
    let css_min_sheet =
        parse_stylesheet(".tab { padding: 4px 6px; min-width: 92px; }").expect("css min");
    assert_eq!(resolve_theme_min_tab_width_px(&css_min_sheet), 92);

    // Compact custom theme without `.active` inherits 1px fallback active border (48px),
    // and drops to 46px when `.active` also zeroes its border.
    let compact_fallback_active =
        parse_stylesheet(".tab { padding: 2px 4px; border: 0px solid #000; gap: 4px; }")
            .expect("parse compact theme");
    assert_eq!(resolve_theme_min_tab_width_px(&compact_fallback_active), 48);

    let compact_borderless = parse_stylesheet(
            ".tab { padding: 2px 4px; border: 0px solid #000; gap: 4px; } .active { border: 0px solid #000; }",
        )
        .expect("parse borderless compact theme");
    assert_eq!(resolve_theme_min_tab_width_px(&compact_borderless), 46);

    // User override changing only `.tab` padding/radius also keeps `#new-tab-btn` height-aligned
    // unless `#new-tab-btn` itself was explicitly overridden by the user.
    let custom_tab_pad = vetra_core::style::parse_theme_with_defaults(
        ".tab { padding: 7px 14px; border-radius: 9px; }",
    )
    .expect("layered custom tab padding");
    let aligned_plus = super::resolve_new_tab_btn_style(&custom_tab_pad, false).base;
    assert_eq!(aligned_plus.padding, Some(vetra_core::Edges::uniform(7.0)));
    assert_eq!(aligned_plus.border_radius, Some(9.0));

    // Missing or empty `theme.css` on disk still loads the full built-in default theme (57px floor).
    let missing_path =
        std::env::temp_dir().join(format!("vetra-missing-theme-{}.css", std::process::id()));
    let _ = std::fs::remove_file(&missing_path);
    let fallback_sheet = super::load_stylesheet_file(&missing_path);
    assert_eq!(resolve_theme_min_tab_width_px(&fallback_sheet), 57);
}

#[test]
fn tab_bar_device_pixel_widths_never_clip_last_tab_across_dpi_scales_and_arrow_animations() {
    use super::{TabBarLayoutInput, compute_tab_bar_layout, gpui_round_to_device_px};

    for scale_factor in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
        for n in [1_usize, 3, 7, 14, 19, 20, 24] {
            let factors = vec![1.0_f32; n];
            // Sweep widths around the exact `66.51px * 20` fractional-rounding trap and beyond.
            for bar_w_step in [760, 985, 1117, 1364, 1365, 1366, 1483, 1620] {
                let bar_inner_width_px = bar_w_step as f32 / scale_factor.min(1.25);
                for arrows_phase in [0.0_f32, 0.35, 0.75, 1.0] {
                    let layout = compute_tab_bar_layout(TabBarLayoutInput {
                        bar_inner_width_px,
                        scale_factor,
                        live_tab_factors: &factors,
                        closing_ghosts_width_px: 0.0,
                        min_tab_width_px: 66.0,
                        max_tab_width_px: 240.0,
                        gap_px: 6.0,
                        new_tab_btn_width_px: 32.0,
                        scroll_btn_width_px: 24.0,
                        arrows_phase: Some(arrows_phase),
                    });

                    let gap_dp = gpui_round_to_device_px(layout.snapped_gap_px, scale_factor);
                    let viewport_dp =
                        gpui_round_to_device_px(layout.strip_viewport_width_px, scale_factor);
                    let content_dp: f32 = (0..n)
                        .map(|idx| {
                            gpui_round_to_device_px(layout.tab_width_for_index(idx), scale_factor)
                        })
                        .sum::<f32>()
                        + (n.saturating_sub(1) as f32) * gap_dp;

                    if !layout.is_scrollable {
                        assert!(
                            (content_dp - viewport_dp).abs() < 1e-3,
                            "non-scrollable tabs overflowed or left a gap at sf={scale_factor}, n={n}, bar={bar_inner_width_px}, phase={arrows_phase}: content_dp={content_dp} vs viewport_dp={viewport_dp}"
                        );
                    }

                    let bar_dp = gpui_round_to_device_px(bar_inner_width_px, scale_factor);
                    let new_tab_dp = gpui_round_to_device_px(32.0, scale_factor);
                    let arrow_slots_dp = if layout.show_scroll_buttons {
                        2.0 * gpui_round_to_device_px(layout.arrow_slot_width_px, scale_factor)
                    } else {
                        0.0
                    };
                    assert!(
                        viewport_dp + arrow_slots_dp + gap_dp + new_tab_dp <= bar_dp + 1e-3,
                        "tab bar children exceeded #tab-bar inner width at sf={scale_factor}, n={n}, bar={bar_inner_width_px}, phase={arrows_phase}"
                    );
                }
            }
        }
    }
}

#[test]
fn closing_ghost_keeps_plus_button_stationary_with_exact_device_pixel_budget() {
    use super::{
        TabBarLayoutInput, compute_tab_bar_layout, gpui_round_half_toward_zero,
        gpui_round_to_device_px,
    };

    for scale_factor in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
        for n in [7_usize, 11, 14] {
            let factors = vec![1.0_f32; n];
            let bar_inner_width_px = 1100.0;
            let gap_px = 6.0;
            let new_tab_btn_width_px = 28.0;
            let min_tab_width_px = 57.0;
            let max_tab_width_px = 240.0;

            let gap_dp = gpui_round_to_device_px(gap_px, scale_factor);
            let bar_dp = (bar_inner_width_px * scale_factor + 1e-4).floor();
            let new_tab_dp = gpui_round_to_device_px(new_tab_btn_width_px, scale_factor);
            let avail_strip_dp = bar_dp - new_tab_dp - gap_dp;

            for ghost_step in 1..=12 {
                let ghost_dp =
                    gpui_round_half_toward_zero((ghost_step as f32 * 9.0) * scale_factor);
                let layout = compute_tab_bar_layout(TabBarLayoutInput {
                    bar_inner_width_px,
                    scale_factor,
                    live_tab_factors: &factors,
                    closing_ghosts_width_px: ghost_dp / scale_factor,
                    min_tab_width_px,
                    max_tab_width_px,
                    gap_px,
                    new_tab_btn_width_px,
                    scroll_btn_width_px: 24.0,
                    arrows_phase: Some(0.0),
                });

                if layout.is_overflowing {
                    continue;
                }
                let max_w_dp = gpui_round_to_device_px(max_tab_width_px, scale_factor);
                let base_dp = gpui_round_to_device_px(layout.base_tab_width_px, scale_factor);
                if base_dp >= max_w_dp {
                    continue;
                }

                let viewport_dp =
                    gpui_round_to_device_px(layout.strip_viewport_width_px, scale_factor);
                let content_dp: f32 = (0..n)
                    .map(|idx| {
                        gpui_round_to_device_px(layout.tab_width_for_index(idx), scale_factor)
                    })
                    .sum::<f32>()
                    + (n.saturating_sub(1) as f32) * gap_dp
                    + ghost_dp;

                assert!(
                    (viewport_dp - avail_strip_dp).abs() < 1e-3,
                    "plus button drifted during close animation at sf={scale_factor}, n={n}, ghost_dp={ghost_dp}: viewport_dp={viewport_dp} vs avail_strip_dp={avail_strip_dp}"
                );
                assert!(
                    (content_dp - viewport_dp).abs() < 1e-3,
                    "tab widths + ghost drifted from viewport at sf={scale_factor}, n={n}, ghost_dp={ghost_dp}: content_dp={content_dp} vs viewport_dp={viewport_dp}"
                );
            }
        }
    }
}

#[test]
fn opening_tab_keeps_plus_button_stationary_with_exact_device_pixel_budget() {
    use super::{
        TabBarLayoutInput, compute_tab_bar_layout, gpui_round_half_toward_zero,
        gpui_round_to_device_px,
    };

    for scale_factor in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
        for n in [7_usize, 11, 14] {
            let bar_inner_width_px = 1100.0;
            let gap_px = 6.0;
            let new_tab_btn_width_px = 28.0;
            let min_tab_width_px = 57.0;
            let max_tab_width_px = 240.0;

            let gap_dp = gpui_round_to_device_px(gap_px, scale_factor);
            let bar_dp = (bar_inner_width_px * scale_factor + 1e-4).floor();
            let new_tab_dp = gpui_round_to_device_px(new_tab_btn_width_px, scale_factor);
            let avail_strip_dp = bar_dp - new_tab_dp - gap_dp;
            let max_w_dp = gpui_round_to_device_px(max_tab_width_px, scale_factor);

            for opening_idx in [0_usize, n / 2, n - 1] {
                for step in 1..=10 {
                    let f = (step as f32) * 0.095;
                    let mut factors = vec![1.0_f32; n];
                    factors[opening_idx] = f;

                    let layout = compute_tab_bar_layout(TabBarLayoutInput {
                        bar_inner_width_px,
                        scale_factor,
                        live_tab_factors: &factors,
                        closing_ghosts_width_px: 0.0,
                        min_tab_width_px,
                        max_tab_width_px,
                        gap_px,
                        new_tab_btn_width_px,
                        scroll_btn_width_px: 24.0,
                        arrows_phase: Some(0.0),
                    });

                    if layout.is_overflowing {
                        continue;
                    }
                    let base_dp = gpui_round_to_device_px(layout.base_tab_width_px, scale_factor);
                    if base_dp >= max_w_dp {
                        continue;
                    }

                    let viewport_dp =
                        gpui_round_to_device_px(layout.strip_viewport_width_px, scale_factor);
                    let mut remaining_extra = layout.extra_device_px_tabs;
                    let mut content_dp = (n.saturating_sub(1) as f32) * gap_dp;
                    for &tab_f in &factors {
                        if tab_f >= 0.999 {
                            let extra = if remaining_extra > 0 {
                                remaining_extra -= 1;
                                1.0
                            } else {
                                0.0
                            };
                            content_dp += base_dp + extra;
                        } else {
                            content_dp += gpui_round_half_toward_zero(base_dp * tab_f);
                            content_dp += gpui_round_half_toward_zero(-gap_dp * (1.0 - tab_f));
                        }
                    }

                    assert!(
                        (viewport_dp - avail_strip_dp).abs() < 1e-3,
                        "plus button drifted during open animation at sf={scale_factor}, n={n}, idx={opening_idx}, f={f:.2}: viewport_dp={viewport_dp} vs avail_strip_dp={avail_strip_dp}"
                    );
                    assert!(
                        (content_dp - viewport_dp).abs() < 1e-3,
                        "tab widths drifted from viewport during open at sf={scale_factor}, n={n}, idx={opening_idx}, f={f:.2}: content_dp={content_dp} vs viewport_dp={viewport_dp}"
                    );
                }
            }
        }
    }
}

#[test]
fn clicking_active_tab_keeps_color_steady_without_press_flash() {
    use super::configure_tab_motion;
    use crate::motion::{InteractiveMotion, InteractiveMotionState, MotionFrame};
    use crate::style_bridge::{
        apply_animated_interactive_style, resolve_css_motion_springs, resolve_interactive_style,
    };
    use gpui::{Styled, div};
    use std::time::{Duration, Instant};
    use vetra_core::style::parse_stylesheet;

    let sheet = parse_stylesheet(include_str!("../../../../assets/default_theme.css"))
        .expect("parse default_theme.css");
    let inactive_style = resolve_interactive_style(&sheet, None, &["tab"]);
    let active_style = resolve_interactive_style(&sheet, None, &["tab", "active"]);
    let (hover_spring, active_spring) = resolve_css_motion_springs(&inactive_style.base);

    let mut rest_active_el = apply_animated_interactive_style(
        div(),
        &inactive_style,
        Some(&active_style),
        MotionFrame {
            hover: 1.0,
            press: 0.0,
            active: 1.0,
        },
    );
    let rest_bg = rest_active_el.style().background.clone();
    let rest_fg = rest_active_el.style().text.color;
    let rest_border = rest_active_el.style().border_color;

    let t0 = Instant::now();
    let tab_motion = configure_tab_motion(
        InteractiveMotion::new(("tab", 1_u64), |_| div()),
        true,
        hover_spring,
        active_spring,
    );
    let mut state = InteractiveMotionState::new(true, t0);

    // Hover onto the already-active tab and settle hover=1.0 across normal 16ms frames.
    assert!(InteractiveMotion::handle_pointer_down(
        false,
        state.flags(),
        true
    ));
    let mut now = t0;
    let mut settled_hover_frame = MotionFrame::default();
    for _ in 0..16 {
        now += Duration::from_millis(16);
        let (f, _) = tab_motion.step_state(&mut state, now, false);
        settled_hover_frame = f;
    }
    assert!((settled_hover_frame.hover - 1.0).abs() < 1e-3);
    assert_eq!(settled_hover_frame.press, 0.0);
    assert!((settled_hover_frame.active - 1.0).abs() < 1e-3);

    // Left-clicking an already-active hovered tab must not trigger press state, extra animation
    // frames, or any background/text/border color shift across mouse-down, hold, and mouse-up.
    let changed_on_down =
        InteractiveMotion::handle_pointer_down(tab_motion.is_pressable(), state.flags(), true);
    assert!(
        !changed_on_down,
        "clicking an already-hovered active tab should not trigger press repaint"
    );

    for step_ms in [16_u64, 32, 64] {
        now += Duration::from_millis(step_ms);
        let (frame, all_settled) = tab_motion.step_state(&mut state, now, false);
        assert_eq!(frame.press, 0.0, "active tab must never accumulate press");
        assert!(
            all_settled,
            "active tab click must stay settled without animation frames"
        );
        let mut el =
            apply_animated_interactive_style(div(), &inactive_style, Some(&active_style), frame);
        assert_eq!(el.style().background, rest_bg);
        assert_eq!(el.style().text.color, rest_fg);
        assert_eq!(el.style().border_color, rest_border);
    }

    let changed_on_up = InteractiveMotion::handle_pointer_up(state.flags(), true);
    assert!(!changed_on_up);

    // Moving cursor onto or off an active tab without custom `.active:hover` keeps its surface
    // bitwise-identical across intermediate hover spring frames too.
    for hover_t in [0.0_f32, 0.25, 0.5, 0.75, 1.0] {
        let mut mid_hover_el = apply_animated_interactive_style(
            div(),
            &inactive_style,
            Some(&active_style),
            MotionFrame {
                hover: hover_t,
                press: 0.0,
                active: 1.0,
            },
        );
        assert_eq!(mid_hover_el.style().background, rest_bg);
        assert_eq!(mid_hover_el.style().text.color, rest_fg);
        assert_eq!(mid_hover_el.style().border_color, rest_border);
    }

    // Clicking an inactive hovered tab activates it smoothly without press-tint overshoot.
    let mut inact_state = InteractiveMotionState::new(false, t0);
    let inact_tab = configure_tab_motion(
        InteractiveMotion::new(("tab", 2_u64), |_| div()),
        false,
        hover_spring,
        active_spring,
    );
    assert!(InteractiveMotion::handle_pointer_down(
        inact_tab.is_pressable(),
        inact_state.flags(),
        true
    ));
    let mut t_inact = t0;
    for _ in 0..16 {
        t_inact += Duration::from_millis(16);
        let _ = inact_tab.step_state(&mut inact_state, t_inact, false);
    }
    // `on_mouse_down` switches `is_active` to true; `press` stays 0.0 throughout activation.
    let activating_tab = configure_tab_motion(
        InteractiveMotion::new(("tab", 2_u64), |_| div()),
        true,
        hover_spring,
        active_spring,
    );
    let (mid_act_frame, mid_act_settled) =
        activating_tab.step_state(&mut inact_state, t_inact + Duration::from_millis(32), false);
    assert_eq!(mid_act_frame.press, 0.0);
    assert!(mid_act_frame.active > 0.05 && mid_act_frame.active < 0.99);
    assert!(!mid_act_settled);

    // Regular chrome action buttons still animate tactile press feedback on click.
    let action_btn = InteractiveMotion::new("nav-reload", |_| div());
    let mut btn_state = InteractiveMotionState::new(false, t0);
    assert!(InteractiveMotion::handle_pointer_down(
        action_btn.is_pressable(),
        btn_state.flags(),
        true
    ));
    let (btn_frame, btn_settled) =
        action_btn.step_state(&mut btn_state, t0 + Duration::from_millis(40), false);
    assert!(btn_frame.press > 0.1, "action button must still press");
    assert!(!btn_settled);
}

#[test]
fn repeated_click_on_active_tab_and_background_tab_close_skip_redundant_activation() {
    use super::TabSwitchCtx;
    use crate::widgets::SelectState;
    use raw_window_handle::RawWindowHandle;
    use std::cell::Cell;
    use vetra_core::{
        BrowserCommand, BrowserState, ScriptEngine, ScriptLogLevel, TabId, TextInputState,
    };
    use vetra_engine::{EngineBuildInfo, EngineError, EngineEvent, ViewportRect, WebEngine};

    #[derive(Default)]
    struct CountingEngine {
        ensure_calls: Cell<usize>,
        set_active_calls: Cell<usize>,
        unload_calls: Cell<usize>,
    }

    impl WebEngine for CountingEngine {
        fn backend_name(&self) -> &'static str {
            "counting-test"
        }
        fn build_info(&self) -> EngineBuildInfo {
            EngineBuildInfo {
                display_name: "Test".to_string(),
                source_label: None,
                source_url: None,
            }
        }
        fn attach_host(
            &self,
            _handle: RawWindowHandle,
            _viewport: ViewportRect,
        ) -> Result<(), EngineError> {
            Ok(())
        }
        fn ensure_tab_loaded(&self, _tab_id: TabId, _url: &str) -> Result<(), EngineError> {
            self.ensure_calls.set(self.ensure_calls.get() + 1);
            Ok(())
        }
        fn set_active_tab(&self, _tab_id: Option<TabId>) -> Result<(), EngineError> {
            self.set_active_calls.set(self.set_active_calls.get() + 1);
            Ok(())
        }
        fn set_viewport(&self, _rect: ViewportRect) -> Result<(), EngineError> {
            Ok(())
        }
        fn navigate(&self, _tab_id: TabId, _url: &str) -> Result<(), EngineError> {
            Ok(())
        }
        fn go_back(&self, _tab_id: TabId) -> Result<(), EngineError> {
            Ok(())
        }
        fn go_forward(&self, _tab_id: TabId) -> Result<(), EngineError> {
            Ok(())
        }
        fn reload(&self, _tab_id: TabId) -> Result<(), EngineError> {
            Ok(())
        }
        fn unload_tab(&self, _tab_id: TabId) -> Result<(), EngineError> {
            self.unload_calls.set(self.unload_calls.get() + 1);
            Ok(())
        }
        fn tick(&self) {}
        fn drain_events(&self) -> Vec<EngineEvent> {
            Vec::new()
        }
        fn shutdown(&self) {}
    }

    let mut state = BrowserState::default();
    let t1 = state.open_tab("https://one.example", true);
    let t2 = state.open_tab("https://two.example", false);
    let t3 = state.open_tab("https://three.example", false);
    let mut select_state = SelectState::default();
    let mut address_input = TextInputState::new("https://one.example");
    let mut address_focused = false;
    let mut address_drag = crate::text_input::TextSelectionDrag::None;
    let pending_reveal_tab = Cell::new(None);
    let engine = CountingEngine::default();
    let mut se = ScriptEngine::new().expect("script engine");
    se.load_script(
        r#"vetra.on("tab_activated", (tabId) => { vetra.log(`Activated tab #${tabId}`); });"#,
    )
    .expect("load custom tab_activated listener");
    let mut script_engine = Some(se);

    // 1. Real switch from Tab 1 to Tab 2 activates Tab 2, updates URL, syncs engine, and emits script event once.
    let out_switch = TabSwitchCtx {
        state: &mut state,
        select_state: &mut select_state,
        address_input: &mut address_input,
        address_focused: &mut address_focused,
        address_drag: &mut address_drag,
        pending_reveal_tab: &pending_reveal_tab,
        engine: &engine,
        host_attached: true,
        script_engine: &mut script_engine,
    }
    .activate(t2);
    assert!(out_switch.switched);
    assert!(out_switch.needs_notify);
    assert_eq!(address_input.text(), "https://two.example");
    assert_eq!(pending_reveal_tab.get(), Some(t2));
    assert_eq!(engine.ensure_calls.get(), 1);
    assert_eq!(engine.set_active_calls.get(), 1);
    assert_eq!(
        out_switch.script_commands,
        vec![BrowserCommand::Log {
            level: ScriptLogLevel::Info,
            message: format!("Activated tab #{}", t2.0)
        }]
    );

    // 2. User types an unsubmitted draft in the address bar and clicks the already-active Tab 2:
    //    unfocuses address bar without wiping the draft, without engine IPC, and without script_log spam.
    pending_reveal_tab.set(None);
    address_input.set_text("https://draft.example".to_string());
    address_focused = true;
    let out_repeat_with_focus = TabSwitchCtx {
        state: &mut state,
        select_state: &mut select_state,
        address_input: &mut address_input,
        address_focused: &mut address_focused,
        address_drag: &mut address_drag,
        pending_reveal_tab: &pending_reveal_tab,
        engine: &engine,
        host_attached: true,
        script_engine: &mut script_engine,
    }
    .activate(t2);
    assert!(
        !out_repeat_with_focus.switched,
        "clicking already-active tab must not re-run tab switch"
    );
    assert!(
        out_repeat_with_focus.needs_notify,
        "unfocusing address bar still repaints chrome once"
    );
    assert!(!address_focused);
    assert_eq!(
        address_input.text(),
        "https://draft.example",
        "clicking active tab must not wipe unsubmitted address-bar draft"
    );
    assert_eq!(pending_reveal_tab.get(), None);
    assert_eq!(engine.ensure_calls.get(), 1);
    assert_eq!(engine.set_active_calls.get(), 1);
    assert!(out_repeat_with_focus.script_commands.is_empty());

    // 3. Repeated click on already-active Tab 2 with no open dropdown and no address focus is a pure 0-work no-op.
    let out_idle_repeat = TabSwitchCtx {
        state: &mut state,
        select_state: &mut select_state,
        address_input: &mut address_input,
        address_focused: &mut address_focused,
        address_drag: &mut address_drag,
        pending_reveal_tab: &pending_reveal_tab,
        engine: &engine,
        host_attached: true,
        script_engine: &mut script_engine,
    }
    .activate(t2);
    assert!(!out_idle_repeat.switched);
    assert!(
        !out_idle_repeat.needs_notify,
        "repeated click with nothing focused must not schedule a window redraw"
    );
    assert_eq!(engine.ensure_calls.get(), 1);
    assert_eq!(engine.set_active_calls.get(), 1);
    assert!(out_idle_repeat.script_commands.is_empty());

    // 4. Closing inactive background Tab 1 while Tab 2 is active does not re-activate Tab 2,
    //    does not wipe address-bar draft, and does not emit `Activated tab #2`.
    let out_bg_close = TabSwitchCtx {
        state: &mut state,
        select_state: &mut select_state,
        address_input: &mut address_input,
        address_focused: &mut address_focused,
        address_drag: &mut address_drag,
        pending_reveal_tab: &pending_reveal_tab,
        engine: &engine,
        host_attached: true,
        script_engine: &mut script_engine,
    }
    .close_and_sync(t1)
    .expect("tabs remain");
    assert!(!out_bg_close.switched);
    assert!(out_bg_close.needs_notify);
    assert_eq!(engine.unload_calls.get(), 1);
    assert_eq!(engine.ensure_calls.get(), 1);
    assert_eq!(engine.set_active_calls.get(), 1);
    assert_eq!(address_input.text(), "https://draft.example");
    assert!(out_bg_close.script_commands.is_empty());

    // 5. Closing active Tab 2 switches cleanly to Tab 3, reveals Tab 3, updates URL, and emits event once.
    let out_active_close = TabSwitchCtx {
        state: &mut state,
        select_state: &mut select_state,
        address_input: &mut address_input,
        address_focused: &mut address_focused,
        address_drag: &mut address_drag,
        pending_reveal_tab: &pending_reveal_tab,
        engine: &engine,
        host_attached: true,
        script_engine: &mut script_engine,
    }
    .close_and_sync(t2)
    .expect("tab 3 remains");
    assert!(out_active_close.switched);
    assert!(out_active_close.needs_notify);
    assert_eq!(state.active_tab, Some(t3));
    assert_eq!(pending_reveal_tab.get(), Some(t3));
    assert_eq!(address_input.text(), "https://three.example");
    assert_eq!(engine.unload_calls.get(), 2);
    assert_eq!(engine.ensure_calls.get(), 2);
    assert_eq!(engine.set_active_calls.get(), 2);
    assert_eq!(
        out_active_close.script_commands,
        vec![BrowserCommand::Log {
            level: ScriptLogLevel::Info,
            message: format!("Activated tab #{}", t3.0)
        }]
    );
}

#[test]
fn default_init_js_is_silent_and_tab_switch_logs_at_debug_not_info() {
    use super::*;
    use raw_window_handle::RawWindowHandle;

    #[derive(Default)]
    struct NoopEngine;
    impl WebEngine for NoopEngine {
        fn backend_name(&self) -> &'static str {
            "noop"
        }
        fn attach_host(
            &self,
            _parent: RawWindowHandle,
            _rect: ViewportRect,
        ) -> Result<(), vetra_engine::EngineError> {
            Ok(())
        }
        fn set_viewport(&self, _rect: ViewportRect) -> Result<(), vetra_engine::EngineError> {
            Ok(())
        }
        fn ensure_tab_loaded(
            &self,
            _tab: TabId,
            _initial_url: &str,
        ) -> Result<(), vetra_engine::EngineError> {
            Ok(())
        }
        fn navigate(&self, _tab: TabId, _url: &str) -> Result<(), vetra_engine::EngineError> {
            Ok(())
        }
        fn reload(&self, _tab: TabId) -> Result<(), vetra_engine::EngineError> {
            Ok(())
        }
        fn go_back(&self, _tab: TabId) -> Result<(), vetra_engine::EngineError> {
            Ok(())
        }
        fn go_forward(&self, _tab: TabId) -> Result<(), vetra_engine::EngineError> {
            Ok(())
        }
        fn set_active_tab(&self, _tab: Option<TabId>) -> Result<(), vetra_engine::EngineError> {
            Ok(())
        }
        fn unload_tab(&self, _tab: TabId) -> Result<(), vetra_engine::EngineError> {
            Ok(())
        }
        fn tick(&self) {}
        fn drain_events(&self) -> Vec<EngineEvent> {
            Vec::new()
        }
        fn shutdown(&self) {}
    }

    struct MessageVisitor(String);
    impl tracing::field::Visit for MessageVisitor {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            if field.name() == "message" {
                self.0 = format!("{value:?}");
            }
        }
    }

    struct CaptureSubscriber {
        events: Arc<Mutex<Vec<(tracing::Level, String)>>>,
    }
    impl tracing::Subscriber for CaptureSubscriber {
        fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
            metadata.target().starts_with("vetra")
        }
        fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            if !self.enabled(event.metadata()) {
                return;
            }
            let mut visitor = MessageVisitor(String::new());
            event.record(&mut visitor);
            self.events
                .lock()
                .expect("events lock")
                .push((*event.metadata().level(), visitor.0));
        }
        fn enter(&self, _span: &tracing::span::Id) {}
        fn exit(&self, _span: &tracing::span::Id) {}
    }

    let mut se = ScriptEngine::new().expect("script engine");
    let startup_cmds = se
        .load_script(include_str!("../../../../assets/default_init.js"))
        .expect("load default_init.js");
    assert!(
        startup_cmds.is_empty(),
        "default_init.js must not emit startup commands, got {startup_cmds:?}"
    );
    let tab_cmds = se
        .emit_event(BrowserEvent::TabActivated(1))
        .expect("emit tab_activated");
    assert!(
        tab_cmds.is_empty(),
        "default_init.js must not spam script_log on tab_activated, got {tab_cmds:?}"
    );

    let mut state = BrowserState::default();
    let _t1 = state.open_tab("https://one.example", true);
    let t2 = state.open_tab("https://two.example", false);
    let mut select_state = SelectState::default();
    let mut address_input = TextInputState::new("https://one.example");
    let mut address_focused = false;
    let mut address_drag = crate::text_input::TextSelectionDrag::None;
    let pending_reveal_tab = Cell::new(None);
    let engine = NoopEngine;
    let mut script_engine = Some(se);

    let events = Arc::new(Mutex::new(Vec::new()));
    let subscriber = CaptureSubscriber {
        events: events.clone(),
    };

    tracing::subscriber::with_default(subscriber, || {
        tracing::callsite::rebuild_interest_cache();
        let out = TabSwitchCtx {
            state: &mut state,
            select_state: &mut select_state,
            address_input: &mut address_input,
            address_focused: &mut address_focused,
            address_drag: &mut address_drag,
            pending_reveal_tab: &pending_reveal_tab,
            engine: &engine,
            host_attached: true,
            script_engine: &mut script_engine,
        }
        .activate(t2);
        assert!(out.switched);
        assert!(out.script_commands.is_empty());

        let captured = events.lock().expect("events lock").clone();
        assert!(
            !captured.iter().any(|(lvl, _)| *lvl <= tracing::Level::INFO),
            "switching tabs must not emit INFO/WARN/ERROR logs, got {captured:?}"
        );
        assert!(
            captured
                .iter()
                .any(|(lvl, msg)| *lvl == tracing::Level::DEBUG && msg.contains("Activated tab")),
            "switching tabs must emit a DEBUG 'Activated tab' log, got {captured:?}"
        );

        events.lock().expect("events lock").clear();
        let repeat = TabSwitchCtx {
            state: &mut state,
            select_state: &mut select_state,
            address_input: &mut address_input,
            address_focused: &mut address_focused,
            address_drag: &mut address_drag,
            pending_reveal_tab: &pending_reveal_tab,
            engine: &engine,
            host_attached: true,
            script_engine: &mut script_engine,
        }
        .activate(t2);
        assert!(!repeat.switched);
        assert!(
            events.lock().expect("events lock").is_empty(),
            "clicking already-active tab must not emit any log events"
        );
    });
}

#[test]
fn emit_script_log_dispatches_each_script_level_to_matching_tracing_level() {
    use super::*;

    struct ScriptLogVisitor(String);
    impl tracing::field::Visit for ScriptLogVisitor {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            if field.name() == "script_log" {
                self.0 = format!("{value:?}");
            }
        }
        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            if field.name() == "script_log" {
                self.0 = value.to_string();
            }
        }
    }

    struct ScriptLogSubscriber {
        events: Arc<Mutex<Vec<(tracing::Level, String)>>>,
    }
    impl tracing::Subscriber for ScriptLogSubscriber {
        fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
            metadata.target().starts_with("vetra")
        }
        fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            if !self.enabled(event.metadata()) {
                return;
            }
            let mut visitor = ScriptLogVisitor(String::new());
            event.record(&mut visitor);
            self.events
                .lock()
                .expect("events lock")
                .push((*event.metadata().level(), visitor.0));
        }
        fn enter(&self, _span: &tracing::span::Id) {}
        fn exit(&self, _span: &tracing::span::Id) {}
    }

    let events = Arc::new(Mutex::new(Vec::new()));
    let subscriber = ScriptLogSubscriber {
        events: events.clone(),
    };

    tracing::subscriber::with_default(subscriber, || {
        tracing::callsite::rebuild_interest_cache();
        emit_script_log(ScriptLogLevel::Trace, "t-msg");
        emit_script_log(ScriptLogLevel::Debug, "d-msg");
        emit_script_log(ScriptLogLevel::Info, "i-msg");
        emit_script_log(ScriptLogLevel::Warn, "w-msg");
        emit_script_log(ScriptLogLevel::Error, "e-msg");
    });

    let captured = events.lock().expect("events lock").clone();
    assert_eq!(
        captured,
        vec![
            (tracing::Level::TRACE, "t-msg".to_string()),
            (tracing::Level::DEBUG, "d-msg".to_string()),
            (tracing::Level::INFO, "i-msg".to_string()),
            (tracing::Level::WARN, "w-msg".to_string()),
            (tracing::Level::ERROR, "e-msg".to_string()),
        ]
    );
}

#[test]
fn unloaded_tabs_use_unloaded_css_class_have_no_snowflake_glyph_and_hydrate_cached_favicons() {
    use super::*;
    use vetra_core::{FaviconCache, SavedSession, SavedTab};

    // 1. Snowflake icon is completely removed from the icon set.
    assert!(
        !IconGlyph::ALL
            .iter()
            .any(|g| g.cache_key().contains("snowflake")),
        "snowflake glyph must be removed"
    );

    // 2. Unloaded tab emits `.tab.unloaded` CSS classes instead of `.tab.discarded`.
    let dir = std::env::temp_dir().join(format!(
        "vetra-ui-unloaded-favicons-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let session_path = dir.join("session.cfg");
    let favicons_path = dir.join("favicons.cache");

    let alpha_png: Arc<[u8]> = Arc::from(vec![0x89, b'P', b'N', b'G', 10, 20, 30]);
    let mut fav_cache = FaviconCache::new();
    let _ = fav_cache.insert("https://alpha.test/page", alpha_png.clone());
    fav_cache
        .save_to_file(&favicons_path)
        .expect("save favicons.cache");

    let saved = SavedSession {
        tabs: vec![
            SavedTab::new("https://alpha.test/page", "Alpha", false),
            SavedTab::new("https://beta.test/active", "Beta", false),
            SavedTab::new("vetra://settings", "Settings", false),
        ],
        active_index: 1,
        window: None,
        additional_windows: Vec::new(),
    };
    saved.save_to_file(&session_path).expect("save session.cfg");

    let mut state = BrowserState::default();
    populate_initial_tabs(
        &mut state,
        &AppSettings {
            unload_background_tabs_on_startup: true,
            ..AppSettings::default()
        },
        &session_path,
        &[],
    );

    assert_eq!(
        tab_css_classes(&state.tabs[0], false, false),
        vec!["tab", "unloaded"]
    );
    assert_eq!(
        state.tabs[0].favicon_png.as_deref(),
        Some(alpha_png.as_ref()),
        "restored unloaded background tab must hydrate its cached favicon from disk"
    );
    assert!(state.tabs[2].favicon_png.is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tab_context_menu_flags_and_popup_clamping_cover_all_tab_states_and_edges() {
    use crate::dialogs::{
        TAB_CONTEXT_MENU_WIDTH, TabContextMenuFlags, clamp_context_menu_origin,
        resolve_tab_context_menu_flags, tab_context_menu_height,
    };
    use crate::widgets::menu_popup_height;

    let mut state = BrowserState::default();
    let t1 = state.open_tab("https://one.test", true);

    // Silent tab: mute item hidden, height fits 15 items (including Move and New anonymous window) + 4 dividers.
    assert_eq!(tab_context_menu_height(false), menu_popup_height(15, 4));
    assert_eq!(tab_context_menu_height(true), menu_popup_height(16, 4));

    let single_flags = resolve_tab_context_menu_flags(&state, t1).expect("flags for t1");
    assert_eq!(
        single_flags,
        TabContextMenuFlags {
            show_mute_tab: false,
            is_audio_muted: false,
            can_reload: true,
            can_copy_address: true,
            can_move_left: false,
            can_move_right: false,
            can_move_to_new_window: false,
            has_other_windows: false,
            can_unload_tab: true,
            can_unload_others: false,
            can_close_others: false,
            can_close_right: false,
            can_reopen_closed: false,
        }
    );
    assert!(!single_flags.can_move());
    let mut single_with_other_win = single_flags;
    single_with_other_win.has_other_windows = true;
    assert!(single_with_other_win.can_move());

    // Audible tab shows Mute item; muting checks it while keeping it visible during playback,
    // including when the in-page player itself is muted / set to volume 0 while still playing.
    state.set_tab_media_state(t1, true, true);
    state.set_tab_audio_muted(t1, true);
    assert_eq!(
        resolve_tab_context_menu_flags(&state, t1).map(|f| (f.show_mute_tab, f.is_audio_muted)),
        Some((true, true))
    );
    state.set_tab_media_state(t1, true, false);
    assert_eq!(
        resolve_tab_context_menu_flags(&state, t1).map(|f| (f.show_mute_tab, f.is_audio_muted)),
        Some((true, true))
    );
    // When playback stops, Mute item hides even though session mute stays remembered.
    state.set_tab_media_state(t1, false, false);
    assert_eq!(
        resolve_tab_context_menu_flags(&state, t1).map(|f| f.show_mute_tab),
        Some(false)
    );

    let t2_unloaded = state.open_tab("https://two.test", false);
    let t3_settings = state.open_tab("vetra://settings", false);

    assert_eq!(
        resolve_tab_context_menu_flags(&state, t2_unloaded),
        Some(TabContextMenuFlags {
            show_mute_tab: false,
            is_audio_muted: false,
            can_reload: true,
            can_copy_address: true,
            can_move_left: true,
            can_move_right: true,
            can_move_to_new_window: true,
            has_other_windows: false,
            can_unload_tab: false,
            can_unload_others: true,
            can_close_others: true,
            can_close_right: true,
            can_reopen_closed: false,
        })
    );
    assert!(
        resolve_tab_context_menu_flags(&state, t2_unloaded)
            .expect("t2 flags")
            .can_move()
    );

    assert_eq!(
        resolve_tab_context_menu_flags(&state, t3_settings),
        Some(TabContextMenuFlags {
            show_mute_tab: false,
            is_audio_muted: false,
            can_reload: false,
            can_copy_address: true,
            can_move_left: true,
            can_move_right: false,
            can_move_to_new_window: true,
            has_other_windows: false,
            can_unload_tab: false,
            can_unload_others: true,
            can_close_others: true,
            can_close_right: false,
            can_reopen_closed: false,
        })
    );

    state.close_tab(t2_unloaded);
    assert_eq!(
        resolve_tab_context_menu_flags(&state, t3_settings).map(|f| f.can_reopen_closed),
        Some(true)
    );

    let h_silent = tab_context_menu_height(false);
    assert_eq!(
        clamp_context_menu_origin(
            120.0,
            32.0,
            TAB_CONTEXT_MENU_WIDTH,
            h_silent,
            0.0,
            0.0,
            1920.0,
            1080.0,
        ),
        (120.0, 32.0)
    );
    let (rx, ry) = clamp_context_menu_origin(
        1850.0,
        1050.0,
        TAB_CONTEXT_MENU_WIDTH,
        h_silent,
        0.0,
        0.0,
        1920.0,
        1080.0,
    );
    assert_eq!(rx, 1920.0 - TAB_CONTEXT_MENU_WIDTH - 4.0);
    assert_eq!(ry, 1050.0 - h_silent);
}

#[test]
fn narrow_tabs_expand_audible_tabs_to_fit_site_icon_audio_icon_and_close_button_with_exact_dp_sum()
{
    use crate::tab_layout::{
        TabBarLayoutInput, compute_tab_bar_layout_with_floors, gpui_round_to_device_px,
    };

    // 1. Overflowing narrow tabs (`min_tab_width_px = 57`, audible floor = `81`, 20 tabs in 1000px bar):
    // Tab 3 is audible (`81px`), all other 19 tabs stay at `57px`.
    let mut floors = [57.0_f32; 20];
    floors[3] = 81.0;
    let over = compute_tab_bar_layout_with_floors(
        TabBarLayoutInput {
            bar_inner_width_px: 1000.0,
            scale_factor: 1.0,
            live_tab_factors: &[1.0; 20],
            closing_ghosts_width_px: 0.0,
            min_tab_width_px: 57.0,
            max_tab_width_px: 240.0,
            gap_px: 6.0,
            new_tab_btn_width_px: 28.0,
            scroll_btn_width_px: 24.0,
            arrows_phase: None,
        },
        &floors,
    );
    assert!(over.is_overflowing);
    assert!((over.resolve_tab_width_with_floor_px(3, 81.0) - 81.0).abs() < 1e-3);
    assert!((over.resolve_tab_width_with_floor_px(0, 57.0) - 57.0).abs() < 1e-3);
    // Content width = 19*57 + 81 + 19*6 = 1083 + 81 + 114 = 1278px exact.
    assert!((over.strip_content_width_px - 1278.0).abs() < 1e-3);

    // 2. Non-overflowing squeezed tabs (`min_tab_width_px = 57`, 16 tabs in 1166px+34px=1200px bar):
    // Uniform base would be `(1166 - 15*6)/16 = 1076/16 = 67.25px` (< 81px audible floor!).
    // Water-filling gives Tab 2 its full `81px` floor while sharing `1076 - 81 = 995px` across the
    // other 15 tabs (`15*66 + 5 = 995px`), summing to exact `1166px` at 1.0x and 1.25x DPI!
    for sf in [1.0_f32, 1.25, 1.5, 2.0] {
        let mut floors_16 = [57.0_f32; 16];
        floors_16[2] = 81.0;
        let fit = compute_tab_bar_layout_with_floors(
            TabBarLayoutInput {
                bar_inner_width_px: 1200.0,
                scale_factor: sf,
                live_tab_factors: &[1.0; 16],
                closing_ghosts_width_px: 0.0,
                min_tab_width_px: 57.0,
                max_tab_width_px: 240.0,
                gap_px: 6.0,
                new_tab_btn_width_px: 28.0,
                scroll_btn_width_px: 24.0,
                arrows_phase: None,
            },
            &floors_16,
        );
        assert!(!fit.is_overflowing);
        let audible_w = fit.resolve_tab_width_with_floor_px(2, 81.0);
        assert!(
            audible_w >= 81.0 - 1e-3,
            "sf={sf} got audible_w={audible_w}"
        );
        let sum_dp: f32 = (0..16)
            .map(|i| {
                gpui_round_to_device_px(fit.resolve_tab_width_with_floor_px(i, floors_16[i]), sf)
            })
            .sum::<f32>()
            + 15.0 * gpui_round_to_device_px(fit.snapped_gap_px, sf);
        let expected_dp = gpui_round_to_device_px(fit.strip_viewport_width_px, sf);
        assert!(
            (sum_dp - expected_dp).abs() < 0.5,
            "sf={sf}: sum_dp={sum_dp} != expected_dp={expected_dp}"
        );
    }
}

#[test]
fn switching_to_unloaded_tab_with_auto_load_disabled_hides_engine_view_until_explicit_load() {
    use super::*;
    use raw_window_handle::RawWindowHandle;
    use vetra_engine::EngineError;

    #[derive(Default)]
    struct TrackingEngine {
        loaded: RefCell<Vec<TabId>>,
        active: Cell<Option<TabId>>,
    }

    impl WebEngine for TrackingEngine {
        fn backend_name(&self) -> &'static str {
            "tracking"
        }
        fn attach_host(&self, _: RawWindowHandle, _: ViewportRect) -> Result<(), EngineError> {
            Ok(())
        }
        fn ensure_tab_loaded(&self, tab_id: TabId, _: &str) -> Result<(), EngineError> {
            self.loaded.borrow_mut().push(tab_id);
            Ok(())
        }
        fn set_active_tab(&self, tab_id: Option<TabId>) -> Result<(), EngineError> {
            self.active.set(tab_id);
            Ok(())
        }
        fn set_viewport(&self, _: ViewportRect) -> Result<(), EngineError> {
            Ok(())
        }
        fn navigate(&self, _: TabId, _: &str) -> Result<(), EngineError> {
            Ok(())
        }
        fn go_back(&self, _: TabId) -> Result<(), EngineError> {
            Ok(())
        }
        fn go_forward(&self, _: TabId) -> Result<(), EngineError> {
            Ok(())
        }
        fn reload(&self, _: TabId) -> Result<(), EngineError> {
            Ok(())
        }
        fn unload_tab(&self, _: TabId) -> Result<(), EngineError> {
            Ok(())
        }
        fn tick(&self) {}
        fn drain_events(&self) -> Vec<EngineEvent> {
            Vec::new()
        }
        fn shutdown(&self) {}
    }

    let mut state = BrowserState::default();
    let t1 = state.open_tab("https://live.example", true);
    let t2 = state.open_tab("https://sleeping.example", false);
    let engine = TrackingEngine::default();
    sync_active_tab_to_engine(&state, &engine, true);
    assert_eq!(*engine.loaded.borrow(), vec![t1]);
    assert_eq!(engine.active.get(), Some(t1));

    let mut select_state = SelectState::default();
    let mut address_input = TextInputState::new("https://live.example");
    let mut address_focused = false;
    let mut address_drag = crate::text_input::TextSelectionDrag::None;
    let pending_reveal_tab = Cell::new(None);
    let mut script_engine = None;

    // 1. Activate unloaded `t2` with `auto_load_unloaded = false`:
    //    engine hides live view (`set_active_tab(None)`) without loading `t2`!
    let out = TabSwitchCtx {
        state: &mut state,
        select_state: &mut select_state,
        address_input: &mut address_input,
        address_focused: &mut address_focused,
        address_drag: &mut address_drag,
        pending_reveal_tab: &pending_reveal_tab,
        engine: &engine,
        host_attached: true,
        script_engine: &mut script_engine,
    }
    .activate_with_policy(t2, false);
    assert!(out.switched);
    assert_eq!(state.active_tab, Some(t2));
    assert_eq!(state.tab_mut(t2).unwrap().lifecycle, TabLifecycle::Unloaded);
    assert_eq!(*engine.loaded.borrow(), vec![t1]);
    assert_eq!(engine.active.get(), None);

    // 2. Clicking the already-selected unloaded tab chip again does NOT wake it.
    let repeat = TabSwitchCtx {
        state: &mut state,
        select_state: &mut select_state,
        address_input: &mut address_input,
        address_focused: &mut address_focused,
        address_drag: &mut address_drag,
        pending_reveal_tab: &pending_reveal_tab,
        engine: &engine,
        host_attached: true,
        script_engine: &mut script_engine,
    }
    .activate_with_policy(t2, true);
    assert!(!repeat.switched);
    assert_eq!(state.tab_mut(t2).unwrap().lifecycle, TabLifecycle::Unloaded);
    assert_eq!(*engine.loaded.borrow(), vec![t1]);

    // 3. Explicit load (placeholder "Load" button / Reload) wakes `t2` in the engine.
    let _ = state.load_active_tab();
    sync_active_tab_to_engine(&state, &engine, true);
    assert_eq!(state.tab_mut(t2).unwrap().lifecycle, TabLifecycle::Active);
    assert_eq!(*engine.loaded.borrow(), vec![t1, t2]);
    assert_eq!(engine.active.get(), Some(t2));
}

#[test]
fn active_tab_shows_stop_button_only_for_loading_live_web_tabs() {
    use super::active_tab_shows_stop_button;

    assert!(!active_tab_shows_stop_button(None));

    let mut state = BrowserState::default();
    let web_id = state.open_tab("https://example.com", true);
    let settings_id = state.open_tab("vetra://settings", false);

    assert!(!active_tab_shows_stop_button(
        state.tabs.iter().find(|t| t.id == web_id)
    ));

    state.tab_mut(web_id).unwrap().is_loading = true;
    assert!(active_tab_shows_stop_button(
        state.tabs.iter().find(|t| t.id == web_id)
    ));

    state.tab_mut(web_id).unwrap().lifecycle = TabLifecycle::Unloaded;
    assert!(!active_tab_shows_stop_button(
        state.tabs.iter().find(|t| t.id == web_id)
    ));

    state.tab_mut(settings_id).unwrap().is_loading = true;
    assert!(!active_tab_shows_stop_button(
        state.tabs.iter().find(|t| t.id == settings_id)
    ));
}

#[test]
fn icon_swap_cross_morphs_cleanly_in_both_directions() {
    use crate::motion::sample_icon_swap;

    let start = sample_icon_swap(0.0, true);
    assert!((start.out_opacity - 1.0).abs() < 1e-5);
    assert!((start.out_scale - 1.0).abs() < 1e-5);
    assert!(start.out_rotation_rad.abs() < 1e-5);
    assert!(start.in_opacity.abs() < 1e-5);
    assert!((start.in_scale - 0.55).abs() < 1e-5);
    assert!(start.in_rotation_rad < -1.5);

    let mid_cw = sample_icon_swap(0.35, true);
    let mid_ccw = sample_icon_swap(0.35, false);
    assert!(mid_cw.out_rotation_rad > 0.0);
    assert!(mid_ccw.out_rotation_rad < 0.0);
    assert!(mid_cw.in_rotation_rad < 0.0);
    assert!(mid_ccw.in_rotation_rad > 0.0);

    let end = sample_icon_swap(1.0, true);
    assert!(end.out_opacity.abs() < 1e-5);
    assert!((end.in_opacity - 1.0).abs() < 1e-5);
    assert!((end.in_scale - 1.0).abs() < 1e-5);
    assert!(end.in_rotation_rad.abs() < 1e-5);
}

#[test]
fn switching_settings_section_resets_scroll_and_cancels_open_dropdown_or_shortcut_capture() {
    use super::{
        SelectState, SettingsSection, ShortcutEditState, new_smooth_scroll_handle,
        reconcile_settings_tab_section,
    };
    use gpui::{ScrollHandle, point};
    use vetra_core::ShortcutAction;

    let mut last_section = SettingsSection::General;
    let mut select_state = SelectState::new();
    let mut shortcut_edit = ShortcutEditState::Idle;
    let scroll = ScrollHandle::new();
    let smooth = new_smooth_scroll_handle();

    // Staying on the same section is a no-op.
    assert!(!reconcile_settings_tab_section(
        &mut last_section,
        SettingsSection::General,
        &mut select_state,
        &mut shortcut_edit,
        &scroll,
        &smooth,
    ));

    select_state.toggle("setting-language-select");
    assert!(select_state.is_open("setting-language-select"));
    shortcut_edit = ShortcutEditState::Recording {
        action: ShortcutAction::NewTab,
        replace_index: None,
    };
    scroll.set_offset(point(px(0.0), px(-180.0)));
    smooth
        .borrow_mut()
        .animate_to_target(240.0, 180.0, 600.0, false);
    assert!(smooth.borrow().active);

    // Navigating General -> Shortcuts (via sidebar, Back/Forward, or address bar) resets scroll,
    // momentum, open dropdowns, and shortcut capture.
    let changed = reconcile_settings_tab_section(
        &mut last_section,
        SettingsSection::Shortcuts,
        &mut select_state,
        &mut shortcut_edit,
        &scroll,
        &smooth,
    );
    assert!(changed);
    assert_eq!(last_section, SettingsSection::Shortcuts);
    assert!(!select_state.has_open());
    assert_eq!(shortcut_edit, ShortcutEditState::Idle);
    assert_eq!(f32::from(scroll.offset().y), 0.0);
    assert!(!smooth.borrow().active);
    assert_eq!(smooth.borrow().target_top_px, 0.0);
}

#[test]
fn settings_tab_state_tracks_unsaved_changes_and_isolates_tabs() {
    use super::{
        LinkClickEditState, PendingLinkClickOp, PendingShortcutOp, SettingsSection,
        SettingsTabState, ShortcutEditState,
    };
    use std::time::Instant;
    use vetra_core::{
        Language, LinkClickGesture, LinkOpenAction, SearchEngineCatalog, ShortcutAction,
    };

    let catalog = SearchEngineCatalog::default();
    let now = Instant::now();
    let mut tab_a =
        SettingsTabState::new(SettingsSection::Search, &catalog, Language::English, now);
    let tab_b = SettingsTabState::new(SettingsSection::Shortcuts, &catalog, Language::English, now);

    assert!(!tab_a.has_unsaved_changes());
    assert!(!tab_b.has_unsaved_changes());

    // 1. Search engine editor: starting Add with empty fields is still clean; typing makes it dirty.
    tab_a.search_engine_editor.start_add(now);
    assert!(!tab_a.has_unsaved_changes());
    tab_a.search_engine_editor.name.input.set_text("Custom");
    assert!(tab_a.has_unsaved_changes());
    assert!(!tab_b.has_unsaved_changes());

    // Transient interaction cleanup (e.g. tab switch) preserves unsaved drafts.
    tab_a.clear_transient_interaction();
    assert!(tab_a.has_unsaved_changes());

    tab_a.discard_unsaved_changes(&catalog, Language::English);
    assert!(!tab_a.has_unsaved_changes());

    // 2. Shortcut recording is transient (not unsaved), while a conflict is unsaved.
    tab_a.shortcut_edit = ShortcutEditState::Recording {
        action: ShortcutAction::NewTab,
        replace_index: None,
    };
    assert!(!tab_a.has_unsaved_changes());
    tab_a.clear_transient_interaction();
    assert_eq!(tab_a.shortcut_edit, ShortcutEditState::Idle);

    tab_a.shortcut_edit = ShortcutEditState::Conflict {
        action: ShortcutAction::NewTab,
        conflicting_action: ShortcutAction::CloseTab,
        pending: PendingShortcutOp::Assign {
            replace_index: None,
            shortcut: "Ctrl+W".to_string(),
        },
    };
    assert!(tab_a.has_unsaved_changes());
    tab_a.clear_transient_interaction();
    assert!(tab_a.has_unsaved_changes());
    tab_a.discard_unsaved_changes(&catalog, Language::English);
    assert!(!tab_a.has_unsaved_changes());

    // 3. Link-click gesture conflict is unsaved; dropdown selection is transient.
    tab_a.link_click_edit = LinkClickEditState::Selecting {
        action: LinkOpenAction::BackgroundTab,
        replace_index: None,
    };
    assert!(!tab_a.has_unsaved_changes());
    tab_a.clear_transient_interaction();
    assert_eq!(tab_a.link_click_edit, LinkClickEditState::Idle);

    tab_a.link_click_edit = LinkClickEditState::Conflict {
        action: LinkOpenAction::BackgroundTab,
        conflicting_action: LinkOpenAction::ForegroundTab,
        pending: PendingLinkClickOp::Assign {
            replace_index: None,
            gesture: LinkClickGesture::MiddleClick,
        },
    };
    assert!(tab_a.has_unsaved_changes());
    tab_a.discard_unsaved_changes(&catalog, Language::English);
    assert!(!tab_a.has_unsaved_changes());

    // 4. Open Add-Site form with non-whitespace input is unsaved.
    tab_a.sites_settings_ui.add_site_open = true;
    tab_a.sites_settings_ui.add_site_input.input.set_text("   ");
    assert!(!tab_a.has_unsaved_changes());
    tab_a
        .sites_settings_ui
        .add_site_input
        .input
        .set_text("example.com");
    assert!(tab_a.has_unsaved_changes());
    tab_a.discard_unsaved_changes(&catalog, Language::English);
    assert!(!tab_a.has_unsaved_changes());
    assert!(!tab_a.sites_settings_ui.add_site_open);
}

#[test]
fn detects_multi_format_favicon_bytes_and_rejects_html_payloads() {
    use super::detect_favicon_image_format;
    use gpui::ImageFormat;

    assert_eq!(
        detect_favicon_image_format(b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR"),
        Some(ImageFormat::Png)
    );
    assert_eq!(
        detect_favicon_image_format(b"\x00\x00\x01\x00\x02\x00\x10\x10"),
        Some(ImageFormat::Ico)
    );
    assert_eq!(
        detect_favicon_image_format(b"RIFF\x24\x00\x00\x00WEBPVP8 "),
        Some(ImageFormat::Webp)
    );
    assert_eq!(
        detect_favicon_image_format(b"\xef\xbb\xbf <?xml version=\"1.0\"?>\n<svg></svg>"),
        Some(ImageFormat::Svg)
    );
    assert_eq!(
        detect_favicon_image_format(b"\xff\xd8\xff\xe0\x00\x10JFIF"),
        Some(ImageFormat::Jpeg)
    );
    assert_eq!(detect_favicon_image_format(b""), None);
    assert_eq!(
        detect_favicon_image_format(b"<!DOCTYPE html><html><body>Not found</body></html>"),
        None
    );
}

#[test]
fn clamp_submenu_origin_opens_right_flips_left_and_clamps_bottom() {
    use crate::dialogs::clamp_submenu_origin;

    // Enough room on the right: opens right with 4px overlap, aligned vertically.
    let (x, y, left) =
        clamp_submenu_origin(100.0, 350.0, 200.0, 220.0, 180.0, 0.0, 0.0, 1920.0, 1080.0);
    assert!(!left);
    assert_eq!(x, 346.0);
    assert_eq!(y, 195.0);

    // Near right edge of monitor: flips to the left side of the parent popup.
    let (x_flip, y_flip, left_flip) = clamp_submenu_origin(
        1600.0, 1850.0, 200.0, 220.0, 180.0, 0.0, 0.0, 1920.0, 1080.0,
    );
    assert!(left_flip);
    assert_eq!(x_flip, 1384.0);
    assert_eq!(y_flip, 195.0);

    // Near bottom edge: clamps vertically inside the monitor work area.
    let (_, y_clamped, _) =
        clamp_submenu_origin(100.0, 350.0, 960.0, 220.0, 200.0, 0.0, 0.0, 1920.0, 1080.0);
    assert_eq!(y_clamped, 876.0);
}

#[test]
fn nav_button_visibility_drag_and_menu_height_rules() {
    use super::{
        compute_nav_history_menu_height, should_show_nav_button, should_trigger_nav_drag_menu,
    };
    assert!(should_show_nav_button(false, false));
    assert!(!should_show_nav_button(false, true));
    assert!(should_show_nav_button(true, true));
    assert!(should_show_nav_button(true, false));

    assert!(!should_trigger_nav_drag_menu(20.0, 20.0));
    assert!(!should_trigger_nav_drag_menu(20.0, 25.9));
    assert!(should_trigger_nav_drag_menu(20.0, 26.0));
    assert!(should_trigger_nav_drag_menu(20.0, 40.0));

    // Empty state still reserves 1 row for the muted placeholder + 1 divider + customize row.
    assert_eq!(
        compute_nav_history_menu_height(0),
        crate::widgets::menu_popup_height(2, 1)
    );
    assert_eq!(
        compute_nav_history_menu_height(0),
        compute_nav_history_menu_height(1)
    );
    assert!(compute_nav_history_menu_height(3) > compute_nav_history_menu_height(1));
    // Capped at NAV_HISTORY_MENU_MAX_ITEMS.
    assert_eq!(
        compute_nav_history_menu_height(50),
        compute_nav_history_menu_height(12)
    );
}

#[test]
fn nav_menu_toggle_debounce_guards_same_direction_only() {
    use super::{NAV_HISTORY_TOGGLE_DEBOUNCE, NavHistoryDirection, was_nav_menu_recently_closed};
    let t0 = Instant::now();
    let closed = Some((NavHistoryDirection::Back, t0));
    assert!(was_nav_menu_recently_closed(
        closed,
        NavHistoryDirection::Back,
        t0 + Duration::from_millis(20)
    ));
    assert!(!was_nav_menu_recently_closed(
        closed,
        NavHistoryDirection::Forward,
        t0 + Duration::from_millis(20)
    ));
    assert!(!was_nav_menu_recently_closed(
        closed,
        NavHistoryDirection::Back,
        t0 + NAV_HISTORY_TOGGLE_DEBOUNCE + Duration::from_millis(1)
    ));
    assert!(!was_nav_menu_recently_closed(
        None,
        NavHistoryDirection::Back,
        t0
    ));
}

#[test]
fn align_popup_origin_avoids_cursor_pixel() {
    use super::{align_popup_hwnd_origin_for_cursor, clamp_context_menu_origin};
    // Normal placement opens strictly to the right/below the cursor pixel.
    assert_eq!(
        align_popup_hwnd_origin_for_cursor(20, 60, 260, 120, 0, 0, 1920, 1080, 2),
        (22, 62)
    );
    // Near right/bottom edges, flips strictly left/above the cursor pixel.
    let (x, y) = align_popup_hwnd_origin_for_cursor(1900, 1050, 260, 120, 0, 0, 1920, 1080, 2);
    assert!(x + 260 < 1900);
    assert!(y + 120 < 1050);

    // Tall combined menu clicked near vertical center (fits neither wholly below nor wholly above):
    // hugs the bottom work-area margin rather than jumping all the way to y = 4, while keeping X
    // strictly right of the cursor so no item sits under the cursor pixel.
    let (mx, my) = align_popup_hwnd_origin_for_cursor(500, 500, 260, 620, 0, 0, 1920, 1080, 2);
    assert_eq!(mx, 502);
    assert_eq!(my, 1080 - 4 - 620);
    let (cx, cy) = clamp_context_menu_origin(500.0, 500.0, 260.0, 620.0, 0.0, 0.0, 1920.0, 1080.0);
    assert_eq!(cx, 500.0);
    assert_eq!(cy, 1080.0 - 4.0 - 620.0);
}

#[test]
fn toolbar_customize_pulse_respects_reduce_motion_and_stays_in_unit_range() {
    use super::toolbar_customize_pulse;
    assert_eq!(toolbar_customize_pulse(0.25, true), 0.5);
    assert_eq!(toolbar_customize_pulse(1.1, true), 0.5);

    let p0 = toolbar_customize_pulse(0.0, false);
    let p_mid = toolbar_customize_pulse(1.11, false);
    assert!((0.0..=1.0).contains(&p0));
    assert!((0.0..=1.0).contains(&p_mid));
    assert!(p0 < 0.01);
    assert!(p_mid > 0.99);
}

#[test]
fn compute_toolbar_reorder_moves_items_across_midpoints() {
    use super::{ToolbarItemKey, compute_toolbar_reorder_by_key};
    use vetra_core::ToolbarItem;

    let k = |item| ToolbarItemKey {
        item,
        occurrence: 0,
    };
    let keys = vec![
        k(ToolbarItem::Back),
        k(ToolbarItem::Forward),
        k(ToolbarItem::Reload),
        k(ToolbarItem::AddressBar),
        k(ToolbarItem::Menu),
    ];
    let bounds = vec![
        (k(ToolbarItem::Back), 0.0, 32.0),
        (k(ToolbarItem::Forward), 38.0, 32.0),
        (k(ToolbarItem::Reload), 76.0, 32.0),
        (k(ToolbarItem::AddressBar), 114.0, 400.0),
        (k(ToolbarItem::Menu), 520.0, 32.0),
    ];

    // Staying inside its own region yields no change.
    assert_eq!(
        compute_toolbar_reorder_by_key(&keys, 0, 20.0, &bounds),
        None
    );

    // Dragging Back past Forward's center (54) puts Back after Forward.
    assert_eq!(
        compute_toolbar_reorder_by_key(&keys, 0, 60.0, &bounds),
        Some((
            vec![
                k(ToolbarItem::Forward),
                k(ToolbarItem::Back),
                k(ToolbarItem::Reload),
                k(ToolbarItem::AddressBar),
                k(ToolbarItem::Menu),
            ],
            1,
        ))
    );

    // Dragging Menu all the way left past Back's center (16) puts Menu first.
    assert_eq!(
        compute_toolbar_reorder_by_key(&keys, 4, 10.0, &bounds),
        Some((
            vec![
                k(ToolbarItem::Menu),
                k(ToolbarItem::Back),
                k(ToolbarItem::Forward),
                k(ToolbarItem::Reload),
                k(ToolbarItem::AddressBar),
            ],
            0,
        ))
    );

    // Dragging AddressBar left past Reload's center (92) puts AddressBar before Reload.
    assert_eq!(
        compute_toolbar_reorder_by_key(&keys, 3, 80.0, &bounds),
        Some((
            vec![
                k(ToolbarItem::Back),
                k(ToolbarItem::Forward),
                k(ToolbarItem::AddressBar),
                k(ToolbarItem::Reload),
                k(ToolbarItem::Menu),
            ],
            2,
        ))
    );
}

#[test]
fn toolbar_drag_visual_offset_stays_glued_across_swaps_and_slide_spring_settles() {
    use super::{ToolbarItemKey, ToolbarSlideOffset, predict_toolbar_slot_lefts_by_key};
    use vetra_core::ToolbarItem;

    let k = |item| ToolbarItemKey {
        item,
        occurrence: 0,
    };
    // Predicted slot positions after reorder preserve exact spacing.
    let next_order = vec![
        k(ToolbarItem::Forward),
        k(ToolbarItem::Back),
        k(ToolbarItem::Reload),
    ];
    let old_bounds = vec![
        (k(ToolbarItem::Back), 8.0, 32.0),
        (k(ToolbarItem::Forward), 46.0, 32.0),
        (k(ToolbarItem::Reload), 84.0, 32.0),
    ];
    let predicted = predict_toolbar_slot_lefts_by_key(&next_order, &old_bounds, 6.0);
    assert_eq!(
        predicted,
        vec![
            (k(ToolbarItem::Forward), 8.0, 32.0),
            (k(ToolbarItem::Back), 46.0, 32.0),
            (k(ToolbarItem::Reload), 84.0, 32.0),
        ]
    );

    // Critically-damped slide spring settles cleanly to 0.0 without overshoot.
    let mut slide = ToolbarSlideOffset::default();
    slide.add_delta(38.0);
    let mut settled = false;
    for _ in 0..40 {
        let prev_x = slide.x;
        settled = slide.step(1.0 / 60.0, false);
        assert!(slide.x >= 0.0, "x must not overshoot past 0");
        assert!(slide.x <= prev_x + 1e-5, "x must decay monotonically");
        if settled {
            break;
        }
    }
    assert!(settled);
    assert_eq!(slide.x, 0.0);

    slide.add_delta(-24.0);
    assert!(slide.step(1.0 / 60.0, true));
    assert_eq!(slide.x, 0.0);

    // Background-sync slide spring uses a faster omega (~170ms visual settle) and catches up
    // on 30Hz frames instead of slowing down via a 1/60s dt cap.
    let mut sync_slide = ToolbarSlideOffset::default();
    sync_slide.add_sync_delta(38.0);
    let mut sync_frames = 0usize;
    let mut sync_settled = false;
    for _ in 0..40 {
        sync_frames += 1;
        let prev_x = sync_slide.x;
        sync_settled = sync_slide.step(1.0 / 60.0, false);
        assert!(sync_slide.x >= 0.0, "sync x must not overshoot past 0");
        assert!(
            sync_slide.x <= prev_x + 1e-5,
            "sync x must decay monotonically"
        );
        if sync_settled {
            break;
        }
    }
    assert!(sync_settled);
    assert!(
        sync_frames <= 16,
        "sync slide should settle within ~270ms at 60Hz, took {sync_frames} frames"
    );

    let mut slow_frame_a = ToolbarSlideOffset::default();
    slow_frame_a.add_sync_delta(38.0);
    slow_frame_a.step(1.0 / 30.0, false);
    let mut slow_frame_b = ToolbarSlideOffset::default();
    slow_frame_b.add_sync_delta(38.0);
    slow_frame_b.step(1.0 / 60.0, false);
    slow_frame_b.step(1.0 / 60.0, false);
    assert!(
        (slow_frame_a.x - slow_frame_b.x).abs() < 1e-3,
        "a 1/30s frame should advance the same distance as two 1/60s frames"
    );

    // Cross-fade ghost fades smoothly 1.0 -> 0.0, incoming item fades 0.0 -> 1.0.
    let t0 = std::time::Instant::now();
    let ghost = super::ToolbarFadeGhost::new(ToolbarItem::Menu, 10.0, 4.0, 30.0, 30.0, t0);
    assert!((ghost.opacity(t0, false) - 1.0).abs() < 1e-4);
    assert!((super::toolbar_crossfade_progress(t0, t0, false) - 0.0).abs() < 1e-4);
    let mid = t0 + super::TOOLBAR_CROSSFADE_DURATION / 2;
    assert!(ghost.opacity(mid, false) > 0.0 && ghost.opacity(mid, false) < 1.0);
    assert!(super::toolbar_crossfade_progress(t0, mid, false) > 0.0);
    let end = t0 + super::TOOLBAR_CROSSFADE_DURATION;
    assert_eq!(ghost.opacity(end, false), 0.0);
    assert!(ghost.is_finished(end, false));
    assert_eq!(super::toolbar_crossfade_progress(t0, end, false), 1.0);
    assert_eq!(ghost.opacity(t0, true), 0.0);
    assert_eq!(super::toolbar_crossfade_progress(t0, t0, true), 1.0);
}

#[test]
fn detects_single_moved_toolbar_item_for_same_panel_crossfade() {
    use super::{ToolbarItemKey, detect_single_moved_toolbar_item};
    use vetra_core::ToolbarItem;

    let k = |item: ToolbarItem| ToolbarItemKey {
        item,
        occurrence: 0,
    };
    let back = k(ToolbarItem::Back);
    let fwd = k(ToolbarItem::Forward);
    let reload = k(ToolbarItem::Reload);
    let menu = k(ToolbarItem::Menu);
    let addr = k(ToolbarItem::AddressBar);

    // Single button jumped across 2+ items -> uniquely detected.
    assert_eq!(
        detect_single_moved_toolbar_item(
            &[back, reload, fwd, menu, addr],
            &[back, menu, reload, fwd, addr],
        ),
        Some(menu)
    );
    // Unchanged -> None.
    assert_eq!(
        detect_single_moved_toolbar_item(&[back, reload, fwd], &[back, reload, fwd]),
        None
    );
    // Adjacent 2-item swap is ambiguous -> None (both slide smoothly).
    assert_eq!(
        detect_single_moved_toolbar_item(&[back, reload, fwd], &[reload, back, fwd]),
        None
    );
    // Flex container moved across panel -> None (never cross-fades address bar / tab strip).
    assert_eq!(
        detect_single_moved_toolbar_item(&[addr, back, reload, fwd], &[back, reload, fwd, addr]),
        None
    );
    // Different lengths (cross-panel add/remove) -> None.
    assert_eq!(
        detect_single_moved_toolbar_item(&[back, reload, menu], &[back, reload]),
        None
    );
}

#[test]
fn shared_strip_crossfade_and_tab_transfer_sync_deltas() {
    use super::{
        CrossfadeGhost, TOOLBAR_CROSSFADE_DURATION, compute_tab_strip_sync_deltas,
        detect_single_moved_strip_item,
    };
    use vetra_core::TabId;

    let (t1, t2, t3, t4) = (TabId(1), TabId(2), TabId(3), TabId(4));

    // Adjacent 1-slot Move Left / Move Right -> None (both neighbors slide smoothly).
    assert_eq!(
        detect_single_moved_strip_item(&[t1, t2, t3], &[t2, t1, t3], |_| true),
        None
    );
    // Multi-slot jump (Move to beginning / Move to end across 2+ tabs) -> uniquely detected.
    assert_eq!(
        detect_single_moved_strip_item(&[t1, t2, t3, t4], &[t4, t1, t2, t3], |_| true),
        Some(t4)
    );
    assert_eq!(
        detect_single_moved_strip_item(&[t1, t2, t3, t4], &[t2, t3, t4, t1], |_| true),
        Some(t1)
    );

    // Interrupted half-faded-in item starts fading out from its current opacity instead of flashing to 1.0.
    let now = std::time::Instant::now();
    let ghost = CrossfadeGhost::new("tab-ghost", 12.0, 2.0, 180.0, 30.0, now)
        .with_initial_opacity(0.45)
        .with_clip_x(Some((0.0, 400.0)));
    assert!((ghost.opacity(now, false) - 0.45).abs() < 1e-4);
    assert_eq!(ghost.clip_x, Some((0.0, 400.0)));
    let mid = now + TOOLBAR_CROSSFADE_DURATION / 2;
    assert!(ghost.opacity(mid, false) > 0.0 && ghost.opacity(mid, false) < 0.45);
    let end = now + TOOLBAR_CROSSFADE_DURATION;
    assert_eq!(ghost.opacity(end, false), 0.0);
    assert!(ghost.is_finished(end, false));

    // 1) Adjacent swap: both tabs get opposite slide deltas, strip width unchanged.
    let old_3 = vec![(t1, 0.0, 200.0), (t2, 206.0, 200.0), (t3, 412.0, 200.0)];
    let new_swap = vec![(t2, 0.0, 200.0), (t1, 206.0, 200.0), (t3, 412.0, 200.0)];
    let (deltas, vp_delta) = compute_tab_strip_sync_deltas(&old_3, 612.0, &new_swap, 612.0, None);
    assert_eq!(deltas, vec![(t2, 206.0), (t1, -206.0)]);
    assert_eq!(vp_delta, 0.0);

    // 2) Multi-slot jump (t4 -> beginning): t4 cross-fades (skipped in slide), t1..t3 slide right 1 slot.
    let old_4 = vec![
        (t1, 0.0, 200.0),
        (t2, 206.0, 200.0),
        (t3, 412.0, 200.0),
        (t4, 618.0, 200.0),
    ];
    let new_jump = vec![
        (t4, 0.0, 200.0),
        (t1, 206.0, 200.0),
        (t2, 412.0, 200.0),
        (t3, 618.0, 200.0),
    ];
    let (deltas, vp_delta) =
        compute_tab_strip_sync_deltas(&old_4, 824.0, &new_jump, 824.0, Some(t4));
    assert_eq!(deltas, vec![(t1, -206.0), (t2, -206.0), (t3, -206.0)]);
    assert_eq!(vp_delta, 0.0);

    // 3) Cross-window detach of middle tab t2 from roomy strip: t3 slides left +206, strip shrinks +206 (gliding `+` left).
    let new_after_detach = vec![(t1, 0.0, 200.0), (t3, 206.0, 200.0)];
    let (deltas, vp_delta) =
        compute_tab_strip_sync_deltas(&old_3, 612.0, &new_after_detach, 406.0, None);
    assert_eq!(deltas, vec![(t3, 206.0)]);
    assert_eq!(vp_delta, 206.0);

    // 4) Cross-window arrival of t3 into target window [t1, t2] -> [t1, t2, t3]: t3 fades in (skipped), `+` glides right (-206).
    let (deltas, vp_delta) = compute_tab_strip_sync_deltas(
        &new_after_detach[..1],
        200.0,
        &new_after_detach,
        406.0,
        Some(t3),
    );
    assert!(deltas.is_empty());
    assert_eq!(vp_delta, -206.0);
}

#[test]
fn toolbar_sync_slide_deltas_only_animates_same_panel_reorders() {
    use super::{ToolbarItemKey, compute_toolbar_sync_slide_deltas};
    use vetra_core::ToolbarItem;

    let k_back = ToolbarItemKey {
        item: ToolbarItem::Back,
        occurrence: 0,
    };
    let k_fwd = ToolbarItemKey {
        item: ToolbarItem::Forward,
        occurrence: 0,
    };
    let k_reload = ToolbarItemKey {
        item: ToolbarItem::Reload,
        occurrence: 0,
    };
    let k_menu = ToolbarItemKey {
        item: ToolbarItem::Menu,
        occurrence: 0,
    };
    let k_addr = ToolbarItemKey {
        item: ToolbarItem::AddressBar,
        occurrence: 0,
    };
    let k_strip = ToolbarItemKey {
        item: ToolbarItem::TabStrip,
        occurrence: 0,
    };
    let k_spacer = ToolbarItemKey {
        item: ToolbarItem::Spacer,
        occurrence: 0,
    };
    let old_keys = vec![k_back, k_fwd, k_reload];
    let old_bounds = vec![
        (k_back, 8.0, 32.0),
        (k_fwd, 46.0, 32.0),
        (k_reload, 84.0, 32.0),
    ];

    // Unchanged order produces no deltas.
    assert!(
        compute_toolbar_sync_slide_deltas(&old_keys, &old_bounds, &old_keys, &[], 6.0).is_empty()
    );

    // Same-panel reorder produces exact old_left - new_left deltas only for moved items.
    let reordered = vec![k_fwd, k_back, k_reload];
    assert_eq!(
        compute_toolbar_sync_slide_deltas(&old_keys, &old_bounds, &reordered, &[], 6.0),
        vec![(k_fwd, 38.0), (k_back, -38.0)]
    );

    // Cross-panel removal of Menu between Reload and flex AddressBar shifts AddressBar left.
    let url_with_menu = vec![k_reload, k_menu, k_addr];
    let url_without_menu = vec![k_reload, k_addr];
    let url_bounds = vec![
        (k_reload, 8.0, 32.0),
        (k_menu, 46.0, 32.0),
        (k_addr, 84.0, 600.0),
    ];
    assert_eq!(
        compute_toolbar_sync_slide_deltas(&url_with_menu, &url_bounds, &url_without_menu, &[], 6.0),
        vec![(k_addr, 38.0)]
    );

    // Cross-panel insertion of Menu before flex TabStrip shifts TabStrip right using Menu's
    // width from the source panel.
    let tab_old = vec![k_strip];
    let tab_next = vec![k_menu, k_strip];
    let tab_bounds = vec![(k_strip, 8.0, 700.0)];
    assert_eq!(
        compute_toolbar_sync_slide_deltas(&tab_old, &tab_bounds, &tab_next, &[(k_menu, 32.0)], 6.0),
        vec![(k_strip, -38.0)]
    );

    // Adding Spacer after Menu (right of flex AddressBar) shifts Menu left without touching
    // items on the left of AddressBar.
    let url_right_old = vec![k_reload, k_addr, k_menu];
    let url_right_next = vec![k_reload, k_addr, k_menu, k_spacer];
    let url_right_bounds = vec![
        (k_reload, 8.0, 32.0),
        (k_addr, 46.0, 614.0),
        (k_menu, 666.0, 32.0),
    ];
    assert_eq!(
        compute_toolbar_sync_slide_deltas(
            &url_right_old,
            &url_right_bounds,
            &url_right_next,
            &[(k_spacer, 28.0)],
            6.0
        ),
        vec![(k_menu, 34.0)]
    );

    // Removing Menu to the right of flex TabStrip does not shift TabStrip's left edge.
    let tab_right_old = vec![k_strip, k_menu];
    let tab_right_next = vec![k_strip];
    let tab_right_bounds = vec![(k_strip, 8.0, 652.0), (k_menu, 666.0, 32.0)];
    assert!(
        compute_toolbar_sync_slide_deltas(
            &tab_right_old,
            &tab_right_bounds,
            &tab_right_next,
            &[],
            6.0
        )
        .is_empty()
    );

    // Hidden items (absent from old_bounds, e.g. Back/Forward on vetra://settings) must not
    // prevent visible siblings from animating when reordered within the same panel.
    let with_hidden_old = vec![k_back, k_fwd, k_menu, k_reload];
    let with_hidden_next = vec![k_back, k_fwd, k_reload, k_menu];
    let visible_only_bounds = vec![(k_menu, 8.0, 32.0), (k_reload, 46.0, 32.0)];
    assert_eq!(
        compute_toolbar_sync_slide_deltas(
            &with_hidden_old,
            &visible_only_bounds,
            &with_hidden_next,
            &[],
            6.0
        ),
        vec![(k_reload, 38.0), (k_menu, -38.0)]
    );
}

#[test]
fn tab_drag_helpers_clamp_reorder_predict_and_autoscroll() {
    use super::{
        TAB_DRAG_AUTOSCROLL_EDGE_PX, TabDragState, compute_tab_drag_autoscroll_delta,
        compute_tab_drag_visual_dx, predict_tab_slot_lefts, step_tab_drag_reorder,
    };
    use vetra_core::TabId;

    let t1 = TabId(1);
    let t2 = TabId(2);
    let t3 = TabId(3);
    let vp_left = 10.0;
    let vp_right = 322.0;
    let initial_bounds = vec![(t1, 10.0, 100.0), (t2, 116.0, 100.0), (t3, 222.0, 100.0)];

    // Grab t1 at x=50 (grab_offset=40). Clamps cleanly inside [10, 322].
    let mut clamp_drag = TabDragState {
        tab_id: t1,
        start_x: 50.0,
        start_y: 20.0,
        grab_offset_x: 40.0,
        grab_offset_y: 12.0,
        current_x: -50.0,
        turn_anchor_left: 10.0,
        move_dir: 0,
        dragging: true,
        dirty: false,
        origin_host_id: None,
        origin_tab_index: 0,
    };
    assert!(
        (compute_tab_drag_visual_dx(clamp_drag, 10.0, 100.0, vp_left, vp_right) - 0.0).abs() < 1e-4
    );
    clamp_drag.current_x = 500.0;
    let clamped_dx = compute_tab_drag_visual_dx(clamp_drag, 10.0, 100.0, vp_left, vp_right);
    assert!((clamped_dx - 212.0).abs() < 1e-4);
    assert_eq!(
        step_tab_drag_reorder(
            &mut clamp_drag,
            &[t1, t2, t3],
            &initial_bounds,
            vp_left,
            vp_right
        ),
        Some(2),
        "clamped drag must still reach the last slot cleanly"
    );

    // Full round-trip simulation across arbitrary grab offsets (left edge, center, near close X):
    // forward 35% -> anti-tremor -> enter slot 1 -> reverse 35% -> anti-tremor -> enter slot 0.
    for grab_offset in [8.0_f32, 45.0, 92.0] {
        let mut order = vec![t1, t2, t3];
        let mut bounds = initial_bounds.clone();
        let mut drag = TabDragState {
            tab_id: t1,
            start_x: 10.0 + grab_offset,
            start_y: 20.0,
            grab_offset_x: grab_offset,
            grab_offset_y: 12.0,
            current_x: 10.0 + grab_offset,
            turn_anchor_left: 10.0,
            move_dir: 0,
            dragging: true,
            dirty: false,
            origin_host_id: None,
            origin_tab_index: 0,
        };

        // 1. Move right to 34% overlap onto t2 (t2=[116, 216], 35% threshold=151 -> left=50): no swap.
        drag.current_x = 50.0 + grab_offset;
        assert_eq!(
            step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
            None,
            "34% rightward overlap must not swap yet (grab_offset={grab_offset})"
        );

        // 2. Move right to 36% overlap onto t2 (left=52, right=152 > 151): swaps to index 1.
        drag.current_x = 52.0 + grab_offset;
        assert_eq!(
            step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
            Some(1),
            "36% rightward overlap must swap to slot 1 (grab_offset={grab_offset})"
        );
        order = vec![t2, t1, t3];
        bounds = predict_tab_slot_lefts(&order, &bounds, 6.0);

        // 3. Hand tremor 4px left right after swap (left=48): must NOT bounce back.
        drag.current_x = 48.0 + grab_offset;
        assert_eq!(
            step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
            None,
            "small 4px leftward tremor right after rightward swap must not bounce back"
        );

        // 4. Continue dragging t1 fully into slot 1 (left=116).
        drag.current_x = 116.0 + grab_offset;
        assert_eq!(
            step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
            None
        );

        // 5. Drag back left to 34% overlap onto t2 ([10, 110], 35% threshold=75 -> left=76): no swap.
        drag.current_x = 76.0 + grab_offset;
        assert_eq!(
            step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
            None,
            "34% leftward overlap must not swap yet (grab_offset={grab_offset})"
        );

        // 6. Drag back left to 36% overlap onto t2 (left=74 < 75): swaps symmetrically at 35%!
        drag.current_x = 74.0 + grab_offset;
        assert_eq!(
            step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
            Some(0),
            "36% leftward overlap after entering slot 1 must swap back symmetrically (grab_offset={grab_offset})"
        );
        order = vec![t1, t2, t3];
        bounds = predict_tab_slot_lefts(&order, &bounds, 6.0);

        // 7. Hand tremor 4px right right after leftward swap (left=78): must NOT bounce back.
        drag.current_x = 78.0 + grab_offset;
        assert_eq!(
            step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
            None,
            "small 4px rightward tremor right after leftward swap must not bounce back"
        );
    }

    // Immediate deliberate pullback (>= 6px) right after crossing 36% swaps back without
    // forcing the user to travel to the far end of the slot first.
    {
        let mut order = vec![t1, t2, t3];
        let mut bounds = initial_bounds.clone();
        let mut drag = TabDragState {
            tab_id: t1,
            start_x: 50.0,
            start_y: 20.0,
            grab_offset_x: 40.0,
            grab_offset_y: 12.0,
            current_x: 92.0, // visual_left = 52 (36% into t2)
            turn_anchor_left: 10.0,
            move_dir: 0,
            dragging: true,
            dirty: false,
            origin_host_id: None,
            origin_tab_index: 0,
        };
        assert_eq!(
            step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
            Some(1)
        );
        order = vec![t2, t1, t3];
        bounds = predict_tab_slot_lefts(&order, &bounds, 6.0);
        // Pull back 7px left (visual_left = 45): reverses direction and swaps back to slot 0.
        drag.current_x = 85.0;
        assert_eq!(
            step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
            Some(0)
        );
    }

    // Auto-scroll kicks in only inside edge zones.
    assert_eq!(
        compute_tab_drag_autoscroll_delta(150.0, vp_left, vp_right),
        0.0
    );
    assert!(
        compute_tab_drag_autoscroll_delta(
            vp_left + TAB_DRAG_AUTOSCROLL_EDGE_PX * 0.5,
            vp_left,
            vp_right
        ) < 0.0
    );
    assert!(
        compute_tab_drag_autoscroll_delta(
            vp_right - TAB_DRAG_AUTOSCROLL_EDGE_PX * 0.5,
            vp_left,
            vp_right
        ) > 0.0
    );
}

#[test]
fn tab_drag_detach_dock_helpers_hysteresis_and_insert_index() {
    use super::{
        TAB_DETACH_THRESHOLD_DOWN_PX, TAB_DETACH_THRESHOLD_UP_PX, compute_detached_tab_grab_x,
        compute_tab_dock_insert_index, exceeds_tab_drag_threshold, is_point_in_tab_strip_dock_zone,
        should_detach_tab_from_strip,
    };
    use vetra_core::TabId;

    // Threshold triggers on pure vertical pull too (not only horizontal).
    assert!(!exceeds_tab_drag_threshold(100.0, 20.0, 102.0, 22.0));
    assert!(exceeds_tab_drag_threshold(100.0, 20.0, 100.0, 25.0));
    assert!(exceeds_tab_drag_threshold(100.0, 20.0, 105.0, 20.0));

    // Detach threshold & dock-zone hysteresis (no bounce-back immediately after detaching).
    let (bar_left, bar_top, bar_right, bar_bottom) = (10.0, 4.0, 800.0, 38.0);
    assert!(!should_detach_tab_from_strip(20.0, bar_top, bar_bottom));
    assert!(!should_detach_tab_from_strip(
        bar_bottom + TAB_DETACH_THRESHOLD_DOWN_PX - 1.0,
        bar_top,
        bar_bottom
    ));
    let just_detached_down = bar_bottom + TAB_DETACH_THRESHOLD_DOWN_PX + 1.0;
    assert!(should_detach_tab_from_strip(
        just_detached_down,
        bar_top,
        bar_bottom
    ));
    assert!(
        !is_point_in_tab_strip_dock_zone(
            200.0,
            just_detached_down,
            bar_left,
            bar_top,
            bar_right,
            bar_bottom
        ),
        "just-detached cursor below strip must not immediately re-enter dock zone"
    );

    let just_detached_up = bar_top - TAB_DETACH_THRESHOLD_UP_PX - 1.0;
    assert!(should_detach_tab_from_strip(
        just_detached_up,
        bar_top,
        bar_bottom
    ));
    assert!(
        !is_point_in_tab_strip_dock_zone(
            200.0,
            just_detached_up,
            bar_left,
            bar_top,
            bar_right,
            bar_bottom
        ),
        "just-detached cursor above strip must not immediately re-enter dock zone"
    );

    // Dock zone accepts cursor inside the strip and within comfortable magnetic margin.
    assert!(is_point_in_tab_strip_dock_zone(
        200.0, 20.0, bar_left, bar_top, bar_right, bar_bottom
    ));
    assert!(is_point_in_tab_strip_dock_zone(
        200.0,
        bar_bottom + 10.0,
        bar_left,
        bar_top,
        bar_right,
        bar_bottom
    ));
    assert!(!is_point_in_tab_strip_dock_zone(
        bar_right + 40.0,
        20.0,
        bar_left,
        bar_top,
        bar_right,
        bar_bottom
    ));

    // Dock insert index by tab midpoints.
    let bounds = vec![
        (TabId(1), 10.0, 100.0),  // mid = 60
        (TabId(2), 116.0, 100.0), // mid = 166
        (TabId(3), 222.0, 100.0), // mid = 272
    ];
    assert_eq!(compute_tab_dock_insert_index(20.0, &[]), 0);
    assert_eq!(compute_tab_dock_insert_index(50.0, &bounds), 0);
    assert_eq!(compute_tab_dock_insert_index(70.0, &bounds), 1);
    assert_eq!(compute_tab_dock_insert_index(170.0, &bounds), 2);
    assert_eq!(compute_tab_dock_insert_index(300.0, &bounds), 3);

    // Proportional grab offset when tearing a squeezed tab into a full-width detached tab.
    let grab_mid = compute_detached_tab_grab_x(30.0, 60.0, 220.0);
    assert!((grab_mid - 110.0).abs() < 1e-3);
    let grab_left_clamped = compute_detached_tab_grab_x(0.0, 60.0, 220.0);
    assert!((12.0..40.0).contains(&grab_left_clamped));
    let grab_right_clamped = compute_detached_tab_grab_x(60.0, 60.0, 220.0);
    assert!(grab_right_clamped <= 208.0 && grab_right_clamped > 180.0);
}

#[test]
fn detached_drag_hover_raise_dwell_and_reset() {
    use super::{DetachedDragHoverRaise, TAB_DRAG_HOVER_RAISE_DELAY};

    let mut state = DetachedDragHoverRaise::default();
    let t0 = Instant::now();

    // Hovering over nothing never triggers.
    assert_eq!(state.update(None, t0), None);
    assert!(!state.is_pending());

    // Entering target window A starts dwell timer without raising immediately.
    assert_eq!(state.update(Some(101), t0), None);
    assert!(state.is_pending());
    assert_eq!(state.target_hwnd(), Some(101));

    // Still inside dwell window: no raise yet.
    assert_eq!(
        state.update(Some(101), t0 + Duration::from_millis(200)),
        None
    );
    assert!(state.is_pending());

    // Once dwell threshold is reached, raises exactly once.
    assert_eq!(
        state.update(Some(101), t0 + TAB_DRAG_HOVER_RAISE_DELAY),
        Some(101)
    );
    assert!(!state.is_pending());

    // Continuing to hover over the same window does not re-raise.
    assert_eq!(
        state.update(
            Some(101),
            t0 + TAB_DRAG_HOVER_RAISE_DELAY + Duration::from_millis(500)
        ),
        None
    );

    // Leaving before dwell completes cancels raise cleanly.
    let t1 = t0 + Duration::from_secs(2);
    assert_eq!(state.update(Some(202), t1), None);
    assert_eq!(state.update(None, t1 + Duration::from_millis(150)), None);
    assert!(!state.is_pending());
    assert_eq!(
        state.update(Some(202), t1 + TAB_DRAG_HOVER_RAISE_DELAY),
        None,
        "re-entering after leaving must restart the dwell timer"
    );
    assert_eq!(
        state.update(
            Some(202),
            t1 + TAB_DRAG_HOVER_RAISE_DELAY + TAB_DRAG_HOVER_RAISE_DELAY
        ),
        Some(202)
    );
}

#[test]
fn window_controls_drag_stays_glued_across_side_flip() {
    use super::{WINDOW_CONTROLS_TOTAL_WIDTH_PX, compute_window_controls_drag_dx};
    use vetra_core::WindowControlsSide;

    let vp_w = 1000.0;
    let max_left = vp_w - WINDOW_CONTROLS_TOTAL_WIDTH_PX;
    // Grab controls near their center (offset = 68px from left edge).
    let grab_offset_x = 68.0;

    // Just before crossing midpoint (side = Right, anchor = max_left).
    let cur_before = 501.0;
    let dx_before =
        compute_window_controls_drag_dx(WindowControlsSide::Right, vp_w, cur_before, grab_offset_x);
    let visual_before = max_left + dx_before;

    // Just after crossing midpoint (side flips to Left, anchor = 0).
    let cur_after = 499.0;
    let dx_after =
        compute_window_controls_drag_dx(WindowControlsSide::Left, vp_w, cur_after, grab_offset_x);
    let visual_after = 0.0 + dx_after;

    // Visual left tracks the cursor 1:1 across the anchor flip with zero teleport.
    assert!((visual_before - (cur_before - grab_offset_x)).abs() < 1e-4);
    assert!((visual_after - (cur_after - grab_offset_x)).abs() < 1e-4);
    assert!((visual_before - visual_after - 2.0).abs() < 1e-4);
}

#[test]
fn tab_bar_vertical_padding_swaps_cleanly_when_below_url_bar() {
    use super::resolve_tab_bar_vertical_padding;
    use vetra_core::style::Edges;

    let tab_pad = Some(Edges {
        top: 8.0,
        right: 8.0,
        bottom: 0.0,
        left: 8.0,
    });
    let url_pad = Some(Edges {
        top: 6.0,
        right: 8.0,
        bottom: 6.0,
        left: 8.0,
    });

    assert_eq!(
        resolve_tab_bar_vertical_padding(tab_pad, url_pad, true),
        (8.0, 0.0)
    );
    assert_eq!(
        resolve_tab_bar_vertical_padding(tab_pad, url_pad, false),
        (0.0, 6.0)
    );
}

#[test]
fn compute_toolbar_insert_index_finds_slot_across_panel_bounds() {
    use super::{ToolbarItemKey, compute_toolbar_insert_index_by_key};
    use vetra_core::ToolbarItem;

    let k = |item| ToolbarItemKey {
        item,
        occurrence: 0,
    };
    let items = vec![
        k(ToolbarItem::Back),
        k(ToolbarItem::TabStrip),
        k(ToolbarItem::Menu),
    ];
    let bounds = vec![
        (k(ToolbarItem::Back), 8.0, 32.0),
        (k(ToolbarItem::TabStrip), 46.0, 400.0),
        (k(ToolbarItem::Menu), 452.0, 32.0),
    ];

    assert_eq!(
        compute_toolbar_insert_index_by_key(&items, 10.0, &bounds),
        0
    );
    assert_eq!(
        compute_toolbar_insert_index_by_key(&items, 100.0, &bounds),
        1
    );
    assert_eq!(
        compute_toolbar_insert_index_by_key(&items, 460.0, &bounds),
        2
    );
    assert_eq!(
        compute_toolbar_insert_index_by_key(&items, 600.0, &bounds),
        3
    );
}

#[test]
fn toolbar_resting_x_recovers_actual_slot_after_cross_panel_move() {
    use super::resolve_toolbar_item_resting_x;

    let applied_offset_x = 196.0;
    let actual_slot_left = 612.0;
    let painted_x = actual_slot_left + applied_offset_x;

    let recovered_slot_left = resolve_toolbar_item_resting_x(painted_x, applied_offset_x);
    assert!((recovered_slot_left - actual_slot_left).abs() < 1e-4);
}

#[test]
fn palette_lists_repeatable_and_removed_items_with_unique_spacer_keys() {
    use super::{ToolbarItemKey, available_palette_items, build_panel_item_keys};
    use vetra_core::ToolbarItem;

    let tab_items = vec![ToolbarItem::TabStrip, ToolbarItem::Spacer];
    let url_items = vec![
        ToolbarItem::AddressBar,
        ToolbarItem::Spacer,
        ToolbarItem::Spacer,
    ];

    let palette = available_palette_items(&tab_items, &url_items);
    assert!(palette.contains(&ToolbarItem::Spacer));
    assert!(palette.contains(&ToolbarItem::Back));
    assert!(palette.contains(&ToolbarItem::Forward));
    assert!(palette.contains(&ToolbarItem::Reload));
    assert!(palette.contains(&ToolbarItem::Menu));
    assert!(!palette.contains(&ToolbarItem::TabStrip));
    assert!(!palette.contains(&ToolbarItem::AddressBar));

    let url_keys = build_panel_item_keys(&url_items);
    assert_eq!(
        url_keys,
        vec![
            ToolbarItemKey {
                item: ToolbarItem::AddressBar,
                occurrence: 0,
            },
            ToolbarItemKey {
                item: ToolbarItem::Spacer,
                occurrence: 0,
            },
            ToolbarItemKey {
                item: ToolbarItem::Spacer,
                occurrence: 1,
            },
        ]
    );
}

#[test]
fn window_controls_rect_excludes_clicks_from_empty_area_drag() {
    use super::{WINDOW_CONTROLS_TOTAL_WIDTH_PX, window_controls_rect_contains_point};
    use vetra_core::WindowControlsSide;

    let vp_w = 1000.0;
    let ch = 36.0;
    let right_left = vp_w - WINDOW_CONTROLS_TOTAL_WIDTH_PX;
    assert!(window_controls_rect_contains_point(
        right_left,
        0.0,
        vp_w,
        ch,
        WindowControlsSide::Right
    ));
    assert!(window_controls_rect_contains_point(
        vp_w - 1.0,
        ch - 1.0,
        vp_w,
        ch,
        WindowControlsSide::Right
    ));
    assert!(!window_controls_rect_contains_point(
        right_left - 1.0,
        10.0,
        vp_w,
        ch,
        WindowControlsSide::Right
    ));
    assert!(!window_controls_rect_contains_point(
        right_left + 10.0,
        ch,
        vp_w,
        ch,
        WindowControlsSide::Right
    ));

    assert!(window_controls_rect_contains_point(
        0.0,
        0.0,
        vp_w,
        ch,
        WindowControlsSide::Left
    ));
    assert!(window_controls_rect_contains_point(
        WINDOW_CONTROLS_TOTAL_WIDTH_PX - 1.0,
        ch - 1.0,
        vp_w,
        ch,
        WindowControlsSide::Left
    ));
    assert!(!window_controls_rect_contains_point(
        WINDOW_CONTROLS_TOTAL_WIDTH_PX,
        10.0,
        vp_w,
        ch,
        WindowControlsSide::Left
    ));
}

#[test]
fn window_control_pills_fit_hitbox_slots_with_equal_gaps_and_outer_margin() {
    use super::WINDOW_CONTROL_BTN_WIDTH_PX;
    use super::render_chrome::{WINDOW_CONTROL_PILL_WIDTH_PX, window_control_pill_margins};

    let (ml0, mr0) = window_control_pill_margins(0);
    let (ml1, mr1) = window_control_pill_margins(1);
    let (ml2, mr2) = window_control_pill_margins(2);

    assert_eq!(
        ml0 + WINDOW_CONTROL_PILL_WIDTH_PX + mr0,
        WINDOW_CONTROL_BTN_WIDTH_PX
    );
    assert_eq!(
        ml1 + WINDOW_CONTROL_PILL_WIDTH_PX + mr1,
        WINDOW_CONTROL_BTN_WIDTH_PX
    );
    assert_eq!(
        ml2 + WINDOW_CONTROL_PILL_WIDTH_PX + mr2,
        WINDOW_CONTROL_BTN_WIDTH_PX
    );

    // Adjacent inter-pill gaps are equal and outer edge margins are symmetric.
    assert_eq!(mr0 + ml1, mr1 + ml2);
    assert_eq!(ml0, mr2);
}

#[test]
fn modal_scrim_geometry_insets_uniformly_inside_frameless_win11_border_and_rounds_all_corners() {
    use super::compute_modal_scrim_geometry;
    use crate::fullscreen_anim::PhysicalRect;

    let ext = PhysicalRect {
        left: 100,
        top: 100,
        width: 1000,
        height: 800,
    };
    // `gpui_platform_windows` `WM_NCCALCSIZE` insets left/right/bottom by 1px inside
    // `DWMWA_EXTENDED_FRAME_BOUNDS` while leaving `top == ext.top`.
    let client = PhysicalRect {
        left: 101,
        top: 100,
        width: 998,
        height: 799,
    };
    let geom = compute_modal_scrim_geometry(client, Some(ext), 1.0, false, false, false);
    assert_eq!(
        geom.rect,
        PhysicalRect {
            left: 101,
            top: 101,
            width: 998,
            height: 798,
        }
    );
    assert_eq!(geom.top_radius_px, 7.0);
    assert_eq!(geom.bottom_radius_px, 7.0);

    // At 150% DPI on Windows 11, DWM's border is still 1 physical pixel while outer corner
    // radius scales to 12px -> concentric inner radius = 11px.
    let ext_hidpi = PhysicalRect {
        left: 200,
        top: 150,
        width: 1500,
        height: 1200,
    };
    let client_hidpi = PhysicalRect {
        left: 201,
        top: 150,
        width: 1498,
        height: 1199,
    };
    let geom_hidpi =
        compute_modal_scrim_geometry(client_hidpi, Some(ext_hidpi), 1.5, false, false, false);
    assert_eq!(geom_hidpi.rect.top, 151);
    assert_eq!(geom_hidpi.top_radius_px, 11.0);
    assert_eq!(geom_hidpi.bottom_radius_px, 11.0);
}

#[test]
fn modal_scrim_geometry_keeps_top_square_under_system_titlebar_and_zeros_when_maximized() {
    use super::compute_modal_scrim_geometry;
    use crate::fullscreen_anim::PhysicalRect;

    let ext = PhysicalRect {
        left: 100,
        top: 100,
        width: 1000,
        height: 800,
    };
    let client_sys = PhysicalRect {
        left: 101,
        top: 132,
        width: 998,
        height: 767,
    };
    let geom_sys = compute_modal_scrim_geometry(client_sys, Some(ext), 1.0, true, false, false);
    assert_eq!(geom_sys.rect, client_sys);
    assert_eq!(geom_sys.top_radius_px, 0.0);
    assert_eq!(geom_sys.bottom_radius_px, 7.0);

    let geom_max = compute_modal_scrim_geometry(client_sys, Some(ext), 1.0, false, true, false);
    assert_eq!(geom_max.rect, client_sys);
    assert_eq!(geom_max.top_radius_px, 0.0);
    assert_eq!(geom_max.bottom_radius_px, 0.0);
}

#[test]
fn rounded_scrim_rasterizer_clears_exterior_corners_and_antialiases_symmetrically() {
    use super::fill_rounded_scrim_premultiplied_bgra;

    let (w, h) = (40usize, 30usize);
    let mut buf = vec![0u32; w * h];
    fill_rounded_scrim_premultiplied_bgra(&mut buf, w, h, 7.0, 7.0, 148);

    let alpha_at = |buf: &[u32], x: usize, y: usize| -> u8 { (buf[y * w + x] >> 24) as u8 };

    // All 4 exterior corner tips must be completely transparent.
    assert_eq!(alpha_at(&buf, 0, 0), 0);
    assert_eq!(alpha_at(&buf, w - 1, 0), 0);
    assert_eq!(alpha_at(&buf, 0, h - 1), 0);
    assert_eq!(alpha_at(&buf, w - 1, h - 1), 0);

    // Center and straight mid-edge pixels must carry full scrim alpha with zero RGB bleed.
    for &(x, y) in &[(20, 15), (0, 15), (w - 1, 15), (20, 0), (20, h - 1)] {
        assert_eq!(buf[y * w + x], 148u32 << 24);
    }

    // Subpixel arc pixels must be antialiased and 4-way symmetric.
    let aa_tl = alpha_at(&buf, 1, 2);
    assert!(
        aa_tl > 0 && aa_tl < 148,
        "expected antialiased arc alpha, got {aa_tl}"
    );
    assert_eq!(aa_tl, alpha_at(&buf, w - 2, 2));
    assert_eq!(aa_tl, alpha_at(&buf, 1, h - 3));
    assert_eq!(aa_tl, alpha_at(&buf, w - 2, h - 3));

    // System-titlebar mode: square top corners, rounded bottom corners.
    fill_rounded_scrim_premultiplied_bgra(&mut buf, w, h, 0.0, 7.0, 148);
    assert_eq!(alpha_at(&buf, 0, 0), 148);
    assert_eq!(alpha_at(&buf, w - 1, 0), 148);
    assert_eq!(alpha_at(&buf, 0, h - 1), 0);
    assert_eq!(alpha_at(&buf, w - 1, h - 1), 0);
}

#[test]
fn customize_scrim_geometry_starts_below_chrome_with_square_top_and_rounded_bottom() {
    use super::{compute_customize_scrim_geometry, compute_modal_scrim_geometry};
    use crate::fullscreen_anim::PhysicalRect;

    let ext = PhysicalRect {
        left: 100,
        top: 100,
        width: 1000,
        height: 800,
    };
    let client = PhysicalRect {
        left: 101,
        top: 100,
        width: 998,
        height: 799,
    };
    let full_windowed = compute_modal_scrim_geometry(client, Some(ext), 1.0, false, false, false);
    let cust_windowed = compute_customize_scrim_geometry(full_windowed, 178);
    assert_eq!(
        cust_windowed.rect,
        PhysicalRect {
            left: 101,
            top: 178,
            width: 998,
            height: 721,
        }
    );
    assert_eq!(cust_windowed.top_radius_px, 0.0);
    assert_eq!(cust_windowed.bottom_radius_px, 7.0);

    let full_max = compute_modal_scrim_geometry(client, Some(ext), 1.0, false, true, false);
    let cust_max = compute_customize_scrim_geometry(full_max, 178);
    assert_eq!(cust_max.top_radius_px, 0.0);
    assert_eq!(cust_max.bottom_radius_px, 0.0);
}

#[test]
fn local_utc_offset_minutes_is_bounded_and_consistent_with_civil_datetime() {
    use super::{current_unix_ms, local_utc_offset_minutes_for_unix_ms};
    use vetra_core::{civil_datetime_from_unix_ms, days_from_civil};

    let samples = [
        1_704_067_200_000_i64, // 2024-01-01T00:00:00Z (winter)
        1_719_792_000_000_i64, // 2024-07-01T00:00:00Z (summer / DST)
        current_unix_ms(),
    ];
    for ts in samples {
        let offset = local_utc_offset_minutes_for_unix_ms(ts);
        assert!(
            (-14 * 60..=14 * 60).contains(&offset),
            "expected valid UTC offset in minutes, got {offset}"
        );
        let utc = civil_datetime_from_unix_ms(ts, 0);
        let loc = civil_datetime_from_unix_ms(ts, offset);
        let utc_total =
            days_from_civil(utc.date) * 1440 + i64::from(utc.hour) * 60 + i64::from(utc.minute);
        let loc_total =
            days_from_civil(loc.date) * 1440 + i64::from(loc.hour) * 60 + i64::from(loc.minute);
        assert_eq!(loc_total - utc_total, i64::from(offset));
    }
}

#[cfg(target_os = "windows")]
#[test]
fn dimming_scrim_hwnd_supports_zero_copy_opacity_factor_updates_and_passthrough_transition() {
    use super::{
        DimmingScrimInput, MODAL_SCRIM_ALPHA, ModalScrimGeometry, destroy_dimming_scrim_hwnd,
        ensure_dimming_scrim_hwnd, present_dimming_scrim_hwnd_with_factor,
        set_dimming_scrim_opacity_factor, set_dimming_scrim_passthrough,
    };
    use crate::fullscreen_anim::PhysicalRect;
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, WS_EX_TRANSPARENT,
    };

    let scrim = ensure_dimming_scrim_hwnd(0, 0, DimmingScrimInput::Block);
    assert_ne!(scrim, 0);

    let ex_before = unsafe { GetWindowLongPtrW(scrim as HWND, GWL_EXSTYLE) };
    assert_eq!(ex_before & (WS_EX_TRANSPARENT as isize), 0);

    let geom = ModalScrimGeometry {
        rect: PhysicalRect {
            left: -30_500,
            top: -30_500,
            width: 24,
            height: 24,
        },
        top_radius_px: 7.0,
        bottom_radius_px: 7.0,
    };
    present_dimming_scrim_hwnd_with_factor(scrim, geom, MODAL_SCRIM_ALPHA, 0, false);
    assert!(set_dimming_scrim_opacity_factor(scrim, 128, false));
    assert!(set_dimming_scrim_opacity_factor(scrim, 255, false));
    assert!(set_dimming_scrim_opacity_factor(scrim, 0, false));

    set_dimming_scrim_passthrough(scrim);
    let ex_after = unsafe { GetWindowLongPtrW(scrim as HWND, GWL_EXSTYLE) };
    assert_ne!(ex_after & (WS_EX_TRANSPARENT as isize), 0);

    destroy_dimming_scrim_hwnd(scrim);
}

#[test]
fn alt_only_modifier_matches_only_bare_alt() {
    use super::tabs::is_alt_only_modifier;
    use gpui::Modifiers;

    assert!(is_alt_only_modifier(&Modifiers {
        alt: true,
        ..Modifiers::default()
    }));
    assert!(!is_alt_only_modifier(&Modifiers::default()));
    assert!(!is_alt_only_modifier(&Modifiers {
        alt: true,
        control: true,
        ..Modifiers::default()
    }));
    assert!(!is_alt_only_modifier(&Modifiers {
        alt: true,
        shift: true,
        ..Modifiers::default()
    }));
    assert!(!is_alt_only_modifier(&Modifiers {
        alt: true,
        platform: true,
        ..Modifiers::default()
    }));
}

#[test]
fn recently_closed_stack_orders_tabs_and_windows_lifo_skips_blank_and_caps() {
    use super::hub::{RecentlyClosedEntry, RecentlyClosedStack};
    use vetra_core::{ClosedTab, InternalPage, MAX_CLOSED_TABS, SavedTab, SavedWindowSession};

    let mut stack = RecentlyClosedStack::default();
    assert!(stack.is_empty());
    assert!(stack.pop().is_none());

    // Blank NewTab-only window and empty window are skipped.
    stack.push_window(SavedWindowSession {
        tabs: Vec::new(),
        active_index: 0,
        window: None,
    });
    stack.push_window(SavedWindowSession {
        tabs: vec![SavedTab::new(InternalPage::NewTab.url(), "New Tab", false)],
        active_index: 0,
        window: None,
    });
    assert!(stack.is_empty());

    // Mix a closed tab and a closed multi-tab window -> LIFO pops window first, then tab.
    stack.push_tab(ClosedTab {
        url: "https://tab.example".to_string(),
        title: "Tab".to_string(),
        index: 1,
        parent: None,
        favicon_png: None,
        nav_entries: Vec::new(),
        nav_index: 0,
        is_audio_muted: false,
    });
    stack.push_window(SavedWindowSession {
        tabs: vec![
            SavedTab::new("https://w1.example", "W1", false),
            SavedTab::new("https://w2.example", "W2", false),
        ],
        active_index: 1,
        window: None,
    });

    match stack.pop() {
        Some(RecentlyClosedEntry::Window(win)) => {
            assert_eq!(win.tabs.len(), 2);
            assert_eq!(win.active_index, 1);
            assert_eq!(win.tabs[0].url, "https://w1.example");
        }
        other => panic!("expected closed window, got {other:?}"),
    }
    match stack.pop() {
        Some(RecentlyClosedEntry::Tab(tab)) => {
            assert_eq!(tab.url, "https://tab.example");
            assert_eq!(tab.index, 1);
        }
        other => panic!("expected closed tab, got {other:?}"),
    }
    assert!(stack.is_empty());

    // Cap at MAX_CLOSED_TABS.
    for i in 0..(MAX_CLOSED_TABS + 3) {
        stack.push_tab(ClosedTab {
            url: format!("https://t{i}.example"),
            title: String::new(),
            index: 0,
            parent: None,
            favicon_png: None,
            nav_entries: Vec::new(),
            nav_index: 0,
            is_audio_muted: false,
        });
    }
    assert_eq!(stack.len(), MAX_CLOSED_TABS);
    match stack.pop() {
        Some(RecentlyClosedEntry::Tab(tab)) => {
            assert_eq!(tab.url, format!("https://t{}.example", MAX_CLOSED_TABS + 2));
        }
        other => panic!("expected most recent tab, got {other:?}"),
    }
}

#[test]
fn idle_unload_sweep_defaults_to_one_minute_and_30_minute_policy() {
    use super::{DEFAULT_IDLE_UNLOAD_SWEEP_INTERVAL, resolve_effective_unload_policy};
    use vetra_core::IdleUnloadTimeout;

    assert_eq!(DEFAULT_IDLE_UNLOAD_SWEEP_INTERVAL, Duration::from_secs(60));
    let default_policy = resolve_effective_unload_policy(IdleUnloadTimeout::default());
    assert!(default_policy.enabled);
    assert_eq!(
        default_policy.idle_unload_after,
        Duration::from_secs(30 * 60)
    );

    let never_policy = resolve_effective_unload_policy(IdleUnloadTimeout::Never);
    assert!(!never_policy.enabled);
}

#[test]
fn startup_window_order_selects_top_non_minimized_window_and_preserves_tiebreak_order() {
    use super::hub::plan_startup_window_order;

    // Taskbar order: [Win0 (z=0), Win1 (minimized, z=2), Win2 (maximized, z=1)].
    let (top, stack) =
        plan_startup_window_order(&[(false, Some(0)), (true, Some(2)), (false, Some(1))]);
    assert_eq!(top, Some(0));
    assert_eq!(stack, vec![0, 2]);

    // Taskbar order: [Win0 (maximized background, z=2), Win1 (minimized, z=0), Win2 (top, z=1)].
    let (top2, stack2) =
        plan_startup_window_order(&[(false, Some(2)), (true, Some(0)), (false, Some(1))]);
    assert_eq!(top2, Some(2));
    assert_eq!(stack2, vec![2, 0]);

    // Unranked legacy windows fall back to creation order behind explicitly ranked ones.
    let (top3, stack3) =
        plan_startup_window_order(&[(false, None), (false, Some(0)), (false, None)]);
    assert_eq!(top3, Some(1));
    assert_eq!(stack3, vec![1, 0, 2]);

    // All minimized -> no top non-minimized window and empty Z-order stack.
    let (top_all_min, stack_all_min) =
        plan_startup_window_order(&[(true, Some(0)), (true, Some(1))]);
    assert_eq!(top_all_min, None);
    assert!(stack_all_min.is_empty());
}

#[test]
fn startup_insert_after_places_each_window_directly_at_its_target_z_slot() {
    use super::hub::plan_startup_insert_after;

    // First window shown always goes to HWND_TOP (`None`).
    assert_eq!(plan_startup_insert_after(&[], (0, 0)), None);

    // Win0 (z=0, hwnd=10) is already shown; Win1 (z=2, hwnd=20) inserts beneath Win0.
    let shown = vec![((0, 0), 10)];
    assert_eq!(plan_startup_insert_after(&shown, (2, 1)), Some(10));

    // Win2 (z=1, hwnd=30) inserts between Win0 (z=0) and Win1 (z=2), directly beneath Win0.
    let shown2 = vec![((0, 0), 10), ((2, 1), 20)];
    assert_eq!(plan_startup_insert_after(&shown2, (1, 2)), Some(10));

    // A window with a higher rank (smaller z) than all shown windows goes to HWND_TOP (`None`).
    let shown_lower = vec![((1, 0), 10), ((2, 1), 20)];
    assert_eq!(plan_startup_insert_after(&shown_lower, (0, 2)), None);

    // Win3 (z=3) inserts beneath the lowest higher-Z shown window (z=2, hwnd=20).
    assert_eq!(plan_startup_insert_after(&shown_lower, (3, 2)), Some(20));

    // Tie-break by launch order when z ranks match.
    let shown_tie = vec![((0, 0), 10), ((0, 1), 20)];
    assert_eq!(plan_startup_insert_after(&shown_tie, (0, 2)), Some(20));
}

#[test]
fn browser_and_popup_window_options_disable_inactive_frame_throttle() {
    use super::{
        APP_NAME, ResolvedInitialWindow, browser_window_options, popup_overlay_window_options,
    };
    use gpui::{
        WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowKind, WindowOptions,
        bounds, point, px, size,
    };

    let gpui_defaults = WindowOptions::default();
    assert!(
        gpui_defaults.inactive_frame_interval.is_some(),
        "expected GPUI default to enable inactive_frame_interval"
    );

    let sample_rect = bounds(point(px(100.0), px(80.0)), size(px(1280.0), px(820.0)));
    let browser_opts = browser_window_options(
        ResolvedInitialWindow {
            window_bounds: WindowBounds::Windowed(sample_rect),
            display_id: None,
            minimized: false,
        },
        false,
        false,
        true,
        false,
        APP_NAME,
    );
    assert_eq!(browser_opts.inactive_frame_interval, None);
    assert_eq!(
        browser_opts.low_power_frame_interval,
        gpui_defaults.low_power_frame_interval
    );
    assert_eq!(
        browser_opts.thermal_frame_interval,
        gpui_defaults.thermal_frame_interval
    );
    assert_eq!(
        browser_opts.window_decorations,
        Some(WindowDecorations::Client)
    );
    assert!(browser_opts.focus);
    assert!(browser_opts.show);

    let deferred_opts = browser_window_options(
        ResolvedInitialWindow {
            window_bounds: WindowBounds::Windowed(sample_rect),
            display_id: None,
            minimized: false,
        },
        false,
        false,
        true,
        true,
        APP_NAME,
    );
    assert!(!deferred_opts.focus);
    assert!(!deferred_opts.show);

    let popup_opts = popup_overlay_window_options(
        bounds(point(px(40.0), px(60.0)), size(px(240.0), px(180.0))),
        "vetra-menu",
        false,
        None,
    );
    assert_eq!(popup_opts.inactive_frame_interval, None);
    assert_eq!(
        popup_opts.low_power_frame_interval,
        gpui_defaults.low_power_frame_interval
    );
    assert_eq!(
        popup_opts.thermal_frame_interval,
        gpui_defaults.thermal_frame_interval
    );
    assert_eq!(popup_opts.kind, WindowKind::PopUp);
    assert_eq!(
        popup_opts.window_background,
        WindowBackgroundAppearance::Transparent
    );
    assert!(!popup_opts.focus);
    assert!(!popup_opts.show);
}

#[test]
fn submenu_two_line_window_targets_measure_subtitle_and_two_line_height() {
    use crate::dialogs::{
        SubmenuEntry, SubmenuItemSpec, TabMoveWindowTarget, collect_submenu_measurement_rows,
        submenu_popup_height,
    };
    use crate::widgets::{
        IconGlyph, MenuItemSubtitle, MenuItemSubtitleLeading, MenuRowMeasure,
        menu_popup_height_with_two_line,
    };
    use std::rc::Rc;
    use vetra_core::Language;

    let strings = Language::English.strings();
    let target = TabMoveWindowTarget {
        host_id: 2,
        window_label: Language::English.format_window_with_tabs(5).into(),
        active_tab_title: "History".into(),
        favicon: None,
        icon: Some(IconGlyph::History),
    };

    assert_eq!(target.window_label.as_ref(), "Window with 5 tabs");
    assert_eq!(target.active_tab_title.as_ref(), "History");

    let noop: Rc<dyn Fn(&mut gpui::App)> = Rc::new(|_| {});
    let entries = vec![
        SubmenuEntry::Item(SubmenuItemSpec {
            id: "tab-move-end".into(),
            label: strings.tab_menu_move_to_end.into(),
            hint: None,
            subtitle: None,
            icon: None,
            image: None,
            disabled: false,
            on_click: noop.clone(),
        }),
        SubmenuEntry::Divider,
        SubmenuEntry::Item(SubmenuItemSpec {
            id: "tab-move-win-0".into(),
            label: target.window_label,
            hint: None,
            subtitle: Some(MenuItemSubtitle {
                text: target.active_tab_title,
                leading: target.icon.map(MenuItemSubtitleLeading::Icon),
            }),
            icon: None,
            image: None,
            disabled: false,
            on_click: noop,
        }),
    ];

    assert_eq!(
        submenu_popup_height(&entries),
        menu_popup_height_with_two_line(1, 1, 1)
    );

    let (rows, has_leading) = collect_submenu_measurement_rows(&entries);
    assert!(
        !has_leading,
        "subtitle favicon must not force an empty outer leading gutter on sibling 1-line rows"
    );
    assert_eq!(
        rows,
        vec![
            MenuRowMeasure {
                label: "To end",
                hint: None,
                subtitle: None,
                subtitle_has_leading: false,
            },
            MenuRowMeasure {
                label: "Window with 5 tabs",
                hint: None,
                subtitle: Some("History"),
                subtitle_has_leading: true,
            },
        ]
    );
}

#[test]
fn settings_persistence_coalesces_writes_and_filters_own_watcher_echoes() {
    use super::SettingsPersistence;
    use vetra_core::{AppSettings, MenuButtonIcon};

    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("vetra_settings_persist_test_{unique}"));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let path = dir.join("settings.cfg");

    let persistence = SettingsPersistence::new(path.clone());

    let s1 = AppSettings {
        menu_button_icon: MenuButtonIcon::Logo,
        menu_button_logo_chevron: true,
        ..Default::default()
    };
    assert!(
        persistence.stage_for_background_write(s1.clone()),
        "first staged write should request spawning a background writer"
    );

    // While `s2` is staged in memory before disk catches up, a stale watcher read of `s1`
    // must never overwrite newer in-memory state.
    let mut s2 = s1.clone();
    s2.menu_button_logo_chevron = false;
    s2.menu_button_logo_color = true;
    assert!(
        !persistence.stage_for_background_write(s2.clone()),
        "second staged write while writer is armed must coalesce without spawning duplicate writers"
    );
    assert_eq!(
        persistence.parse_if_external_change(&s1.serialize()),
        None,
        "stale disk content must be ignored while a newer in-app write is pending"
    );

    persistence.drain_pending_writes();
    let on_disk_raw = std::fs::read_to_string(&path).expect("settings.cfg written");
    let on_disk = AppSettings::parse(&on_disk_raw);
    assert_eq!(on_disk.menu_button_icon, MenuButtonIcon::Logo);
    assert!(!on_disk.menu_button_logo_chevron);
    assert!(on_disk.menu_button_logo_color);

    // Watcher echo of our own write must be filtered out.
    assert_eq!(
        persistence.parse_if_external_change(&on_disk_raw),
        None,
        "own written bytes must not trigger a redundant hot-reload"
    );

    // Genuine external edit in a text editor must still hot-reload immediately.
    let mut external = s2;
    external.menu_button_icon = MenuButtonIcon::VerticalDots;
    let external_raw = external.serialize();
    std::fs::write(&path, &external_raw).expect("external write");
    let parsed_external = persistence
        .parse_if_external_change(&external_raw)
        .expect("external edit must be accepted");
    assert_eq!(
        parsed_external.menu_button_icon,
        MenuButtonIcon::VerticalDots
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn customize_parent_geometry_cache_detects_stationary_and_changed_frames() {
    use super::CustomizeParentGeometryKey;
    use gpui::{bounds, point, px, size};

    let b1 = bounds(point(px(100.0), px(80.0)), size(px(1280.0), px(820.0)));
    let vp1 = size(px(1280.0), px(820.0));
    let k1 = CustomizeParentGeometryKey::new(b1, vp1, 1.25, 76.0, 310.0, false);
    let k_same = CustomizeParentGeometryKey::new(b1, vp1, 1.25, 76.0, 310.0, false);
    assert_eq!(k1, k_same);

    let b_moved = bounds(point(px(101.0), px(80.0)), size(px(1280.0), px(820.0)));
    assert_ne!(
        k1,
        CustomizeParentGeometryKey::new(b_moved, vp1, 1.25, 76.0, 310.0, false)
    );
    assert_ne!(
        k1,
        CustomizeParentGeometryKey::new(b1, vp1, 1.5, 76.0, 310.0, false)
    );
    assert_ne!(
        k1,
        CustomizeParentGeometryKey::new(b1, vp1, 1.25, 40.0, 310.0, false)
    );
    assert_ne!(
        k1,
        CustomizeParentGeometryKey::new(b1, vp1, 1.25, 76.0, 386.0, false)
    );
    assert_ne!(
        k1,
        CustomizeParentGeometryKey::new(b1, vp1, 1.25, 76.0, 310.0, true)
    );
}

#[test]
fn customize_toolbar_snapshot_reverts_only_customization_fields() {
    use super::drag::CustomizeToolbarSnapshot;
    use vetra_core::{
        AppSettings, Language, MenuButtonIcon, TabAudioIconPosition, TabMinWidth, ToolbarItem,
        WindowControlsSide,
    };

    let original = AppSettings {
        tab_bar_items: vec![ToolbarItem::Menu, ToolbarItem::TabStrip],
        url_bar_items: vec![ToolbarItem::Back, ToolbarItem::AddressBar],
        tab_bar_above_url_bar: false,
        window_controls_side: WindowControlsSide::Left,
        menu_button_icon: MenuButtonIcon::Logo,
        menu_button_logo_color: true,
        menu_button_logo_chevron: false,
        hide_back_when_empty: true,
        hide_forward_when_empty: false,
        auto_hide_tabs: true,
        tab_min_width: TabMinWidth::Px(72),
        tab_max_width_px: 260,
        tab_audio_icon_position: TabAudioIconPosition::RightOfSiteIcon,
        ..AppSettings::default()
    };

    let snapshot = CustomizeToolbarSnapshot::from_settings(&original);
    let mut unchanged = original.clone();
    assert!(!snapshot.apply_to(&mut unchanged));

    let mut edited = original.clone();
    edited.tab_bar_items = ToolbarItem::default_tab_bar_order();
    edited.url_bar_items = ToolbarItem::default_order();
    edited.tab_bar_above_url_bar = true;
    edited.window_controls_side = WindowControlsSide::Right;
    edited.menu_button_icon = MenuButtonIcon::Bars;
    edited.menu_button_logo_color = false;
    edited.menu_button_logo_chevron = true;
    edited.hide_back_when_empty = false;
    edited.hide_forward_when_empty = true;
    edited.auto_hide_tabs = false;
    edited.tab_min_width = TabMinWidth::Auto;
    edited.tab_max_width_px = 240;
    edited.tab_audio_icon_position = TabAudioIconPosition::LeftOfCloseButton;
    // Unrelated settings must stay intact when canceling customization.
    edited.language = Language::Russian;

    assert!(snapshot.apply_to(&mut edited));
    assert_eq!(edited.tab_bar_items, original.tab_bar_items);
    assert_eq!(edited.url_bar_items, original.url_bar_items);
    assert_eq!(edited.tab_bar_above_url_bar, original.tab_bar_above_url_bar);
    assert_eq!(edited.window_controls_side, original.window_controls_side);
    assert_eq!(edited.menu_button_icon, original.menu_button_icon);
    assert_eq!(
        edited.menu_button_logo_color,
        original.menu_button_logo_color
    );
    assert_eq!(
        edited.menu_button_logo_chevron,
        original.menu_button_logo_chevron
    );
    assert_eq!(edited.hide_back_when_empty, original.hide_back_when_empty);
    assert_eq!(
        edited.hide_forward_when_empty,
        original.hide_forward_when_empty
    );
    assert_eq!(edited.auto_hide_tabs, original.auto_hide_tabs);
    assert_eq!(edited.tab_min_width, original.tab_min_width);
    assert_eq!(edited.tab_max_width_px, original.tab_max_width_px);
    assert_eq!(
        edited.tab_audio_icon_position,
        original.tab_audio_icon_position
    );
    assert_eq!(edited.language, Language::Russian);
}

#[test]
fn pump_frame_pacing_boosts_during_active_animations_and_relaxes_when_idle() {
    use super::{
        FAST_ANIMATION_PUMP_INTERVAL, IDLE_PUMP_INTERVAL, UI_ANIMATION_BOOST_HOLD,
        resolve_pump_max_interval,
    };
    use std::time::{Duration, Instant};

    let t0 = Instant::now();
    assert_eq!(
        resolve_pump_max_interval(false, false, None, t0),
        IDLE_PUMP_INTERVAL
    );
    assert_eq!(
        resolve_pump_max_interval(true, false, None, t0),
        FAST_ANIMATION_PUMP_INTERVAL
    );
    assert_eq!(
        resolve_pump_max_interval(false, true, None, t0),
        FAST_ANIMATION_PUMP_INTERVAL,
        "active sequential close/exit batch must boost pump & 1ms timer resolution so <1ms IPC replies never sleep 15.6ms"
    );

    let boost_until = Some(t0 + UI_ANIMATION_BOOST_HOLD);
    assert_eq!(
        resolve_pump_max_interval(false, false, boost_until, t0 + Duration::from_millis(120)),
        FAST_ANIMATION_PUMP_INTERVAL
    );
    assert_eq!(
        resolve_pump_max_interval(
            false,
            false,
            boost_until,
            t0 + UI_ANIMATION_BOOST_HOLD + Duration::from_millis(5)
        ),
        IDLE_PUMP_INTERVAL
    );
}

#[test]
fn periodic_session_stage_throttles_rapid_idle_ticks_but_allows_event_ticks() {
    use super::{PERIODIC_SESSION_STAGE_INTERVAL, should_stage_periodic_session_snapshot};
    use std::time::{Duration, Instant};

    let t0 = Instant::now();
    assert!(should_stage_periodic_session_snapshot(None, t0, false));
    assert!(
        !should_stage_periodic_session_snapshot(Some(t0), t0 + Duration::from_millis(2), false),
        "1-2ms idle CEF pump ticks must not re-clone session state and walk desktop Z-order"
    );
    assert!(
        should_stage_periodic_session_snapshot(Some(t0), t0 + Duration::from_millis(2), true),
        "ticks that processed session-relevant engine events must stage immediately"
    );
    assert!(should_stage_periodic_session_snapshot(
        Some(t0),
        t0 + PERIODIC_SESSION_STAGE_INTERVAL,
        false
    ));
}

#[test]
fn push_unique_paint_target_deduplicates_and_merges_force_flush() {
    use super::push_unique_paint_target;

    let mut out = Vec::new();
    push_unique_paint_target(&mut out, 0, true);
    assert!(out.is_empty(), "zero HWND must never be queued");

    push_unique_paint_target(&mut out, 101, false);
    push_unique_paint_target(&mut out, 202, false);
    push_unique_paint_target(&mut out, 101, true);
    push_unique_paint_target(&mut out, 202, false);
    push_unique_paint_target(&mut out, 303, false);

    assert_eq!(out, vec![(101, true), (202, false), (303, false)]);
}

#[test]
fn spawn_child_tab_for_link_loads_background_web_tabs_immediately_in_click_order() {
    use super::tabs::spawn_child_tab_in_state;
    use vetra_core::{BrowserState, TabLifecycle};
    use vetra_engine::{StubEngine, WebEngine};

    let mut state = BrowserState::default();
    let engine = StubEngine::default();
    let source = state.open_tab("https://forum.example", true);
    let tail = state.open_tab("https://other.example", false);
    let _ = state.load_tab_in_place(source);
    let _ = engine.ensure_tab_loaded(source, "https://forum.example");
    let _ = engine.set_active_tab(Some(source));
    let _ = engine.drain_events();

    // Open two web links and one internal page in the background from `source`.
    let bg1 = spawn_child_tab_in_state(
        &mut state,
        &engine,
        true,
        Some(source),
        "https://forum.example/post-1".to_string(),
        false,
    );
    let bg2 = spawn_child_tab_in_state(
        &mut state,
        &engine,
        true,
        Some(source),
        "https://forum.example/post-2".to_string(),
        false,
    );
    let bg_credits = spawn_child_tab_in_state(
        &mut state,
        &engine,
        true,
        Some(source),
        "vetra://credits".to_string(),
        false,
    );

    assert_eq!(state.active_tab, Some(source));
    assert_eq!(
        state.tabs.iter().map(|t| t.id).collect::<Vec<_>>(),
        vec![source, bg1, bg2, bg_credits, tail]
    );
    assert_eq!(state.tab_mut(bg1).unwrap().lifecycle, TabLifecycle::Loaded);
    assert_eq!(state.tab_mut(bg2).unwrap().lifecycle, TabLifecycle::Loaded);
    assert_eq!(
        state.tab_mut(bg_credits).unwrap().lifecycle,
        TabLifecycle::Loaded
    );
    assert!(state.tab_mut(bg1).unwrap().engine_bridge.is_some());
    assert!(state.tab_mut(bg2).unwrap().engine_bridge.is_some());

    let events = engine.drain_events();
    assert!(events.contains(&vetra_engine::EngineEvent::UrlChanged {
        tab_id: bg1,
        url: "https://forum.example/post-1".to_string(),
    }));
    assert!(events.contains(&vetra_engine::EngineEvent::UrlChanged {
        tab_id: bg2,
        url: "https://forum.example/post-2".to_string(),
    }));
}

#[test]
fn anonymous_theme_palette_title_and_recently_closed_isolation_work() {
    use super::{RecentlyClosedStack, format_anonymous_window_title};
    use crate::widgets::UiPalette;
    use vetra_core::{ClosedTab, Language, StyleSheet};
    use vetra_engine::{EngineHostId, WebEngine};

    let sheet = StyleSheet::default_theme();
    let regular_root = sheet.resolve(Some("root"), &[]);
    let anon_root = sheet.resolve(Some("root"), &["anonymous"]);
    assert_ne!(
        regular_root.background, anon_root.background,
        "anonymous window #root must have a distinct background color"
    );

    let regular_active = sheet.resolve(None, &["tab", "active"]);
    let anon_active = sheet.resolve(None, &["tab", "active", "anonymous"]);
    assert_ne!(
        regular_active.background, anon_active.background,
        "anonymous active tab must use the distinct anonymous accent"
    );

    let regular_palette = UiPalette::from_stylesheet_for_mode(&sheet, false);
    let anon_palette = UiPalette::from_stylesheet_for_mode(&sheet, true);
    assert_ne!(regular_palette.window_bg, anon_palette.window_bg);
    assert_ne!(regular_palette.accent_bg, anon_palette.accent_bg);

    assert_eq!(
        format_anonymous_window_title(Language::English),
        "Anonymous window • Vetra"
    );
    assert_eq!(
        format_anonymous_window_title(Language::Russian),
        "Анонимное окно • Vetra"
    );

    let mut stack = RecentlyClosedStack::default();
    assert!(stack.is_empty());
    stack.push_tab(ClosedTab {
        url: "https://secret.example".to_string(),
        title: "Secret".to_string(),
        index: 0,
        parent: None,
        favicon_png: None,
        nav_entries: Vec::new(),
        nav_index: 0,
        is_audio_muted: false,
    });
    assert!(!stack.is_empty());
    stack.clear();
    assert!(stack.is_empty());
    assert!(stack.pop().is_none());

    let stub = vetra_engine::StubEngine::default();
    let h1 = EngineHostId(10);
    let h2 = EngineHostId(11);
    stub.set_host_anonymous(h1, true);
    stub.set_host_anonymous(h2, false);
    assert!(stub.is_host_anonymous(h1));
    assert!(!stub.is_host_anonymous(h2));
    let _ = stub.detach_host(h1);
    assert!(!stub.is_host_anonymous(h1));
}

#[test]
fn reload_button_ctrl_click_and_context_menu_layout_support_ignore_cache() {
    use super::{
        MenuButtonIconConfig, ToolbarWidgetSettingsState, should_reload_button_click_ignore_cache,
        toolbar_context_menu_height, toolbar_widget_popover_height,
    };
    use crate::widgets::menu_popup_height;
    use gpui::{
        Bounds, ClickEvent, KeyboardButton, KeyboardClickEvent, Modifiers, MouseButton,
        MouseClickEvent, MouseDownEvent, MouseUpEvent, point, px,
    };
    use vetra_core::TabId;
    use vetra_core::ToolbarItem;
    use vetra_engine::WebEngine;

    let make_mouse_click = |modifiers: Modifiers| {
        ClickEvent::Mouse(MouseClickEvent {
            down: MouseDownEvent {
                button: MouseButton::Left,
                position: point(px(12.0), px(8.0)),
                modifiers,
                click_count: 1,
                first_mouse: false,
            },
            up: MouseUpEvent {
                button: MouseButton::Left,
                position: point(px(12.0), px(8.0)),
                modifiers,
                click_count: 1,
            },
        })
    };

    let plain = Modifiers::default();
    let shift = Modifiers {
        shift: true,
        ..plain
    };
    let ctrl = Modifiers {
        control: true,
        ..plain
    };
    let cmd = Modifiers {
        platform: true,
        ..plain
    };
    let ctrl_shift = Modifiers {
        control: true,
        shift: true,
        ..plain
    };

    assert!(!should_reload_button_click_ignore_cache(&make_mouse_click(
        plain
    )));
    assert!(!should_reload_button_click_ignore_cache(&make_mouse_click(
        shift
    )));
    assert!(should_reload_button_click_ignore_cache(&make_mouse_click(
        ctrl
    )));
    assert!(should_reload_button_click_ignore_cache(&make_mouse_click(
        cmd
    )));
    assert!(should_reload_button_click_ignore_cache(&make_mouse_click(
        ctrl_shift
    )));
    assert!(!should_reload_button_click_ignore_cache(
        &ClickEvent::Keyboard(KeyboardClickEvent {
            button: KeyboardButton::Enter,
            bounds: Bounds::default(),
        })
    ));

    // Toolbar context menu heights:
    // - Normal mode on ordinary button or empty bar -> 1 item ("Customize toolbar" / "Done"), 0 dividers.
    // - Normal mode on Reload button -> 2 items ("Reload without cache", "Customize toolbar"), 1 divider.
    assert_eq!(toolbar_context_menu_height(false), menu_popup_height(1, 0));
    assert_eq!(toolbar_context_menu_height(true), menu_popup_height(2, 1));

    // Customize-mode per-widget popover heights scale with widget settings.
    assert!(
        toolbar_widget_popover_height(
            ToolbarItem::Menu,
            &ToolbarWidgetSettingsState::Menu(MenuButtonIconConfig {
                icon: vetra_core::MenuButtonIcon::Logo,
                logo_color: false,
                logo_chevron: true,
            }),
        ) > toolbar_widget_popover_height(
            ToolbarItem::Menu,
            &ToolbarWidgetSettingsState::Menu(MenuButtonIconConfig::default()),
        )
    );
    assert!(
        toolbar_widget_popover_height(
            ToolbarItem::TabStrip,
            &ToolbarWidgetSettingsState::TabStrip {
                auto_hide_tabs: true,
                tab_min_width_lower_px: 34,
                tab_min_width: vetra_core::TabMinWidth::Auto,
                tab_max_width_px: 240,
                tab_audio_icon_position: vetra_core::TabAudioIconPosition::LeftOfCloseButton,
            },
        ) > toolbar_widget_popover_height(ToolbarItem::Reload, &ToolbarWidgetSettingsState::None,)
    );

    let stub = vetra_engine::StubEngine::default();
    stub.reload(TabId(1)).expect("normal reload");
    stub.reload_ignore_cache(TabId(1)).expect("hard reload");
    assert_eq!(
        stub.take_reloads(),
        vec![(TabId(1), false), (TabId(1), true)]
    );
}

#[cfg(target_os = "windows")]
#[test]
fn owned_modal_dialog_configures_frameless_size_and_position_while_hidden_before_show() {
    use crate::platform::configure_owned_modal_dialog_hwnd;
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CW_USEDEFAULT, CreateWindowExW, DestroyWindow, GWL_STYLE, GetWindowLongPtrW, GetWindowRect,
        IsWindowVisible, WS_BORDER, WS_CAPTION, WS_OVERLAPPEDWINDOW, WS_POPUP, WS_THICKFRAME,
    };

    let class_wide: Vec<u16> = "STATIC\0".encode_utf16().collect();
    let title_wide: Vec<u16> = "vetra-modal-test\0".encode_utf16().collect();
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let owner = CreateWindowExW(
            0,
            class_wide.as_ptr(),
            title_wide.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        let modal = CreateWindowExW(
            0,
            class_wide.as_ptr(),
            title_wide.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        assert!(!owner.is_null() && !modal.is_null());

        configure_owned_modal_dialog_hwnd(
            modal as usize,
            owner as usize,
            -28_000,
            -27_500,
            420.0,
            172.0,
            1.25,
            false,
        );

        assert_eq!(
            IsWindowVisible(modal),
            0,
            "configure_owned_modal_dialog_hwnd must keep modal hidden until attach_host_overlay finishes"
        );
        let style = GetWindowLongPtrW(modal, GWL_STYLE) as u32;
        assert_ne!(style & WS_POPUP, 0);
        assert_eq!(style & (WS_CAPTION | WS_THICKFRAME | WS_BORDER), 0);

        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        assert_ne!(GetWindowRect(modal, &mut rc), 0);
        assert_eq!(rc.left, -28_000);
        assert_eq!(rc.top, -27_500);
        assert_eq!(rc.right - rc.left, 525);
        assert_eq!(rc.bottom - rc.top, 215);

        let _ = DestroyWindow(modal);
        let _ = DestroyWindow(owner);
    }
}

#[test]
fn address_inline_pills_fit_inside_address_input_and_freeze_closing_snapshot() {
    use super::render_chrome::{ADDRESS_INLINE_PILL_HEIGHT_PX, resolve_frozen_badge_snapshot};
    use crate::widgets::IconGlyph;
    use gpui::SharedString;
    use std::cell::RefCell;

    // Inline address-bar pills (zoom & blocked popups) must never exceed `NAV_CONTROL_INNER_HEIGHT_PX`
    // (18.0px), otherwise showing or hiding them expands `#address-input`, `#url-bar`, and `#chrome`
    // vertically and triggers a `SetWindowPos` jump on the live web viewport.
    assert_eq!(ADDRESS_INLINE_PILL_HEIGHT_PX, NAV_CONTROL_INNER_HEIGHT_PX);

    let slot: RefCell<Option<(IconGlyph, SharedString)>> = RefCell::new(None);
    let shown =
        resolve_frozen_badge_snapshot(&slot, true, (IconGlyph::ZoomIn, SharedString::from("110%")));
    assert_eq!(shown, (IconGlyph::ZoomIn, SharedString::from("110%")));

    // When `Ctrl+0` resets zoom to `100%` while the popup is closed (`open == false`),
    // the collapsing pill keeps its `(ZoomIn, "110%")` snapshot instead of flashing `(Search, "100%")`.
    let closing = resolve_frozen_badge_snapshot(
        &slot,
        false,
        (IconGlyph::Search, SharedString::from("100%")),
    );
    assert_eq!(closing, (IconGlyph::ZoomIn, SharedString::from("110%")));
}

#[test]
fn decoded_favicon_cache_reuses_decoded_entries_caches_failures_and_evicts_fifo() {
    use super::DecodedFaviconCache;

    let mut cache: DecodedFaviconCache<u32> = DecodedFaviconCache::with_capacity(2);
    let mut decode_calls = 0usize;

    let first = cache.get_or_insert_with(11, || {
        decode_calls += 1;
        Some(101)
    });
    assert_eq!(first, Some(101));
    assert_eq!(decode_calls, 1);

    // Cache hit must not re-invoke decoder.
    let repeat = cache.get_or_insert_with(11, || {
        decode_calls += 1;
        Some(999)
    });
    assert_eq!(repeat, Some(101));
    assert_eq!(decode_calls, 1);

    // Failed decode (`None`) is also cached so corrupt bytes are not retried every frame.
    let bad = cache.get_or_insert_with(22, || {
        decode_calls += 1;
        None
    });
    assert_eq!(bad, None);
    let bad_repeat = cache.get_or_insert_with(22, || {
        decode_calls += 1;
        Some(202)
    });
    assert_eq!(bad_repeat, None);
    assert_eq!(decode_calls, 2);

    // Inserting a 3rd entry evicts oldest (11) while retaining 22.
    let third = cache.get_or_insert_with(33, || {
        decode_calls += 1;
        Some(303)
    });
    assert_eq!(third, Some(303));
    assert_eq!(decode_calls, 3);

    let reloaded_first = cache.get_or_insert_with(11, || {
        decode_calls += 1;
        Some(111)
    });
    assert_eq!(reloaded_first, Some(111));
    assert_eq!(decode_calls, 4);
}

#[test]
fn local_day_bucket_rolls_over_at_local_midnight() {
    use super::local_day_bucket;

    // 2026-06-15 20:59:59 UTC in UTC+3 (+180 min) is 23:59:59 local time.
    let just_before_midnight = 1_781_557_199_000i64;
    let just_after_midnight = just_before_midnight + 2_000;
    assert_eq!(
        local_day_bucket(just_before_midnight, 180) + 1,
        local_day_bucket(just_after_midnight, 180)
    );
    // In UTC+0 the same 2 seconds stay in the same day.
    assert_eq!(
        local_day_bucket(just_before_midnight, 0),
        local_day_bucket(just_after_midnight, 0)
    );
}

#[test]
fn coalesced_background_writer_coalesces_staged_snapshots_and_flushes_latest() {
    use super::CoalescedBackgroundWriter;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static WRITE_COUNT: AtomicUsize = AtomicUsize::new(0);
    WRITE_COUNT.store(0, Ordering::SeqCst);

    fn write_string(val: &String, path: &std::path::Path) -> std::io::Result<()> {
        WRITE_COUNT.fetch_add(1, Ordering::SeqCst);
        std::fs::write(path, val)
    }

    let dir = std::env::temp_dir().join(format!("vetra-coalesced-writer-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("out.txt");
    let writer = CoalescedBackgroundWriter::new(path.clone(), "test", write_string);

    assert!(writer.stage_for_background_write("first".to_string()));
    assert!(
        !writer.stage_for_background_write("second".to_string()),
        "second staged write while armed must coalesce without spawning another worker"
    );
    writer.drain_pending_writes();
    assert_eq!(WRITE_COUNT.load(Ordering::SeqCst), 1);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "second");

    writer.flush_now(Some("final".to_string()));
    assert_eq!(WRITE_COUNT.load(Ordering::SeqCst), 2);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "final");

    let _ = std::fs::remove_dir_all(&dir);
}
