use super::super::*;

#[test]
fn unloaded_tabs_use_unloaded_css_class_have_no_snowflake_glyph_and_hydrate_cached_favicons() {
    use super::super::*;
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
fn tab_context_menu_height_accounts_for_mute_and_pinned_rows() {
    use crate::dialogs::tab_context_menu_height;
    use crate::widgets::menu_popup_height;

    assert_eq!(
        tab_context_menu_height(false, false),
        menu_popup_height(16, 4)
    );
    assert_eq!(
        tab_context_menu_height(true, false),
        menu_popup_height(17, 4)
    );
    assert_eq!(
        tab_context_menu_height(false, true),
        menu_popup_height(17, 4)
    );
    assert_eq!(
        tab_context_menu_height(true, true),
        menu_popup_height(18, 4)
    );
}

#[test]
fn tab_context_menu_flags_cover_all_tab_states() {
    use crate::dialogs::{TabContextMenuFlags, resolve_tab_context_menu_flags};

    let mut state = BrowserState::default();
    let t1 = state.open_tab("https://one.test", true);

    let single_flags = resolve_tab_context_menu_flags(&state, t1).expect("flags for t1");
    assert_eq!(
        single_flags,
        TabContextMenuFlags {
            show_mute_tab: false,
            is_audio_muted: false,
            is_pinned: false,
            pinned_show_title: false,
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
            is_vertical_tabs: false,
        }
    );
    assert!(!single_flags.can_move());
    let mut single_with_other_win = single_flags;
    single_with_other_win.has_other_windows = true;
    assert!(single_with_other_win.can_move());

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
    state.set_tab_media_state(t1, false, false);
    assert_eq!(
        resolve_tab_context_menu_flags(&state, t1).map(|f| f.show_mute_tab),
        Some(false)
    );

    let t2_unloaded = state.open_tab("https://two.test", false);
    let t3_settings = state.open_tab("vetra://settings", false);

    let t2_flags = resolve_tab_context_menu_flags(&state, t2_unloaded).expect("t2 flags");
    assert_eq!(
        t2_flags,
        TabContextMenuFlags {
            show_mute_tab: false,
            is_audio_muted: false,
            is_pinned: false,
            pinned_show_title: false,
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
            is_vertical_tabs: false,
        }
    );
    assert!(t2_flags.can_move());

    assert_eq!(
        resolve_tab_context_menu_flags(&state, t3_settings),
        Some(TabContextMenuFlags {
            show_mute_tab: false,
            is_audio_muted: false,
            is_pinned: false,
            pinned_show_title: false,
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
            is_vertical_tabs: false,
        })
    );

    state.close_tab(t2_unloaded);
    assert_eq!(
        resolve_tab_context_menu_flags(&state, t3_settings).map(|f| f.can_reopen_closed),
        Some(true)
    );
}

#[test]
fn tab_context_menu_flags_respect_pinned_tab_boundaries() {
    use crate::dialogs::resolve_tab_context_menu_flags;

    let mut state = BrowserState::default();
    let t1 = state.open_tab("https://one.test", true);
    let t2 = state.open_tab("https://two.test", false);
    let t3 = state.open_tab("https://three.test", false);

    state.set_tab_pinned(t1, true);
    let pinned_t1_flags = resolve_tab_context_menu_flags(&state, t1).expect("pinned t1 flags");
    assert!(pinned_t1_flags.is_pinned);
    assert!(!pinned_t1_flags.pinned_show_title);
    assert!(!pinned_t1_flags.can_move_left);
    assert!(!pinned_t1_flags.can_move_right);

    state.toggle_tab_pinned_show_title(t1);
    let pinned_t1_title_flags =
        resolve_tab_context_menu_flags(&state, t1).expect("pinned t1 with title flags");
    assert!(pinned_t1_title_flags.is_pinned);
    assert!(pinned_t1_title_flags.pinned_show_title);
    state.toggle_tab_pinned_show_title(t1);
    assert!(pinned_t1_flags.can_close_others);
    assert!(pinned_t1_flags.can_close_right);

    let first_unpinned_flags =
        resolve_tab_context_menu_flags(&state, t2).expect("first unpinned t2 flags");
    assert!(!first_unpinned_flags.is_pinned);
    assert!(!first_unpinned_flags.can_move_left);
    assert!(first_unpinned_flags.can_move_right);
    assert!(first_unpinned_flags.can_close_others);
    assert!(first_unpinned_flags.can_close_right);

    let last_unpinned_flags =
        resolve_tab_context_menu_flags(&state, t3).expect("last unpinned t3 flags");
    assert!(!last_unpinned_flags.is_pinned);
    assert!(last_unpinned_flags.can_move_left);
    assert!(!last_unpinned_flags.can_move_right);
    assert!(last_unpinned_flags.can_close_others);
    assert!(!last_unpinned_flags.can_close_right);
}

#[test]
fn tab_context_menu_origin_clamps_to_viewport_edges() {
    use crate::dialogs::{
        TAB_CONTEXT_MENU_WIDTH, clamp_context_menu_origin, tab_context_menu_height,
    };

    let h_silent = tab_context_menu_height(false, false);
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
    use super::super::*;
    use super::RecordingEngine;

    let mut state = BrowserState::default();
    let t1 = state.open_tab("https://live.example", true);
    let t2 = state.open_tab("https://sleeping.example", false);
    let engine = RecordingEngine::default();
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
    use super::super::active_tab_shows_stop_button;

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
    let mid_counter_cw = sample_icon_swap(0.35, false);
    assert!(mid_cw.out_rotation_rad > 0.0);
    assert!(mid_counter_cw.out_rotation_rad < 0.0);
    assert!(mid_cw.in_rotation_rad < 0.0);
    assert!(mid_counter_cw.in_rotation_rad > 0.0);

    let end = sample_icon_swap(1.0, true);
    assert!(end.out_opacity.abs() < 1e-5);
    assert!((end.in_opacity - 1.0).abs() < 1e-5);
    assert!((end.in_scale - 1.0).abs() < 1e-5);
    assert!(end.in_rotation_rad.abs() < 1e-5);
}

#[test]
fn switching_settings_section_resets_scroll_and_cancels_open_dropdown_or_shortcut_capture() {
    use super::super::{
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
    use super::super::{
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
    use super::super::detect_favicon_image_format;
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
    use super::super::{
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
    use super::super::{
        NAV_HISTORY_TOGGLE_DEBOUNCE, NavHistoryDirection, was_nav_menu_recently_closed,
    };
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
    use super::super::{align_popup_hwnd_origin_for_cursor, clamp_context_menu_origin};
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
