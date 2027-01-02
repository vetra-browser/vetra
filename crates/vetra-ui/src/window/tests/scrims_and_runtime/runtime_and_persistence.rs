use super::super::super::*;

#[test]
fn local_utc_offset_minutes_is_bounded_and_consistent_with_civil_datetime() {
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

#[test]
fn alt_only_modifier_matches_only_bare_alt() {
    use super::super::super::tabs::is_alt_only_modifier;
    use gpui::Modifiers;

    assert!(is_alt_only_modifier(Modifiers {
        alt: true,
        ..Modifiers::default()
    }));
    assert!(!is_alt_only_modifier(Modifiers::default()));
    assert!(!is_alt_only_modifier(Modifiers {
        alt: true,
        control: true,
        ..Modifiers::default()
    }));
    assert!(!is_alt_only_modifier(Modifiers {
        alt: true,
        shift: true,
        ..Modifiers::default()
    }));
    assert!(!is_alt_only_modifier(Modifiers {
        alt: true,
        platform: true,
        ..Modifiers::default()
    }));
}

#[test]
fn recently_closed_stack_orders_tabs_and_windows_lifo_skips_blank_and_caps() {
    use super::super::super::hub::{RecentlyClosedEntry, RecentlyClosedStack};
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
        pinned: false,
        pinned_show_title: false,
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
            pinned: false,
            pinned_show_title: false,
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
    use vetra_core::IdleUnloadTimeout;

    assert_eq!(DEFAULT_IDLE_UNLOAD_SWEEP_INTERVAL, Duration::from_secs(60));
    let default_policy = resolve_effective_unload_policy(IdleUnloadTimeout::default());
    assert!(default_policy.enabled);
    assert_eq!(default_policy.idle_unload_after, Duration::from_mins(30));

    let never_policy = resolve_effective_unload_policy(IdleUnloadTimeout::Never);
    assert!(!never_policy.enabled);
}

#[test]
fn startup_window_order_selects_top_non_minimized_window_and_preserves_tiebreak_order() {
    use super::super::super::hub::plan_startup_window_order;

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
    assert_eq!(stack_all_min, Vec::<usize>::new());
}

#[test]
fn startup_insert_after_places_each_window_directly_at_its_target_z_slot() {
    use super::super::super::hub::plan_startup_insert_after;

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
    let browser_opts = browser_window_options(BrowserWindowOptionsSpec {
        resolved_initial_window: ResolvedInitialWindow {
            window_bounds: WindowBounds::Windowed(sample_rect),
            display_id: None,
            minimized: false,
        },
        system_window_frame: false,
        background_test: false,
        focus_window: true,
        defer_show: false,
        title: APP_NAME.into(),
    });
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

    let deferred_opts = browser_window_options(BrowserWindowOptionsSpec {
        resolved_initial_window: ResolvedInitialWindow {
            window_bounds: WindowBounds::Windowed(sample_rect),
            display_id: None,
            minimized: false,
        },
        system_window_frame: false,
        background_test: false,
        focus_window: true,
        defer_show: true,
        title: APP_NAME.into(),
    });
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
    use super::super::super::hub::SettingsPersistence;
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
fn pump_frame_pacing_boosts_during_active_animations_and_relaxes_when_idle() {
    use super::super::super::hub::{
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
    use super::super::super::hub::PERIODIC_SESSION_STAGE_INTERVAL;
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
    use super::super::super::hub::push_unique_paint_target;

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
    use super::super::super::tabs::spawn_child_tab_in_state;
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
    use super::super::super::hub::RecentlyClosedStack;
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
        pinned: false,
        pinned_show_title: false,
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
fn reload_button_ctrl_click_triggers_ignore_cache_and_engine_reload() {
    use gpui::{
        Bounds, ClickEvent, KeyboardButton, KeyboardClickEvent, Modifiers, MouseButton,
        MouseClickEvent, MouseDownEvent, MouseUpEvent, point, px,
    };
    use vetra_core::TabId;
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
    let cases = [
        (plain, false),
        (
            Modifiers {
                shift: true,
                ..plain
            },
            false,
        ),
        (
            Modifiers {
                control: true,
                ..plain
            },
            true,
        ),
        (
            Modifiers {
                platform: true,
                ..plain
            },
            true,
        ),
        (
            Modifiers {
                control: true,
                shift: true,
                ..plain
            },
            true,
        ),
    ];
    for (mods, expected) in cases {
        assert_eq!(
            should_reload_button_click_ignore_cache(&make_mouse_click(mods)),
            expected
        );
    }
    assert!(!should_reload_button_click_ignore_cache(
        &ClickEvent::Keyboard(KeyboardClickEvent {
            button: KeyboardButton::Enter,
            bounds: Bounds::default(),
        })
    ));

    let stub = vetra_engine::StubEngine::default();
    stub.reload(TabId(1)).expect("normal reload");
    stub.reload_ignore_cache(TabId(1)).expect("hard reload");
    assert_eq!(
        stub.take_reloads(),
        vec![(TabId(1), false), (TabId(1), true)]
    );
}

#[test]
fn address_inline_pills_fit_inside_address_input_and_freeze_closing_snapshot() {
    use super::super::super::render_chrome::{
        ADDRESS_INLINE_PILL_HEIGHT_PX, resolve_frozen_badge_snapshot,
    };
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
    use super::super::super::hub::CoalescedBackgroundWriter;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static WRITE_COUNT: AtomicUsize = AtomicUsize::new(0);

    fn write_string(val: &String, path: &std::path::Path) -> std::io::Result<()> {
        WRITE_COUNT.fetch_add(1, Ordering::SeqCst);
        std::fs::write(path, val)
    }

    WRITE_COUNT.store(0, Ordering::SeqCst);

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
