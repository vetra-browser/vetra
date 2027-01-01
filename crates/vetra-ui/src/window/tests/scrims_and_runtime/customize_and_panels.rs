use super::super::super::*;

#[test]
fn customize_parent_geometry_cache_detects_stationary_and_changed_frames() {
    use gpui::{px, size};

    let origin1 = (125, 100);
    let vp1 = size(px(1280.0), px(820.0));
    let k1 = CustomizeParentGeometryKey::new(
        origin1, vp1, 1.25, 76.0, -1.0, -1.0, 496.0, 310.0, false, false,
    );
    let k_same = CustomizeParentGeometryKey::new(
        origin1, vp1, 1.25, 76.0, -1.0, -1.0, 496.0, 310.0, false, false,
    );
    assert_eq!(k1, k_same);

    let origin_moved = (126, 100);
    assert_ne!(
        k1,
        CustomizeParentGeometryKey::new(
            origin_moved,
            vp1,
            1.25,
            76.0,
            -1.0,
            -1.0,
            496.0,
            310.0,
            false,
            false,
        )
    );
    assert_ne!(
        k1,
        CustomizeParentGeometryKey::new(
            origin1, vp1, 1.5, 76.0, -1.0, -1.0, 496.0, 310.0, false, false,
        )
    );
    assert_ne!(
        k1,
        CustomizeParentGeometryKey::new(
            origin1, vp1, 1.25, 40.0, -1.0, -1.0, 496.0, 310.0, false, false,
        )
    );
    assert_ne!(
        k1,
        CustomizeParentGeometryKey::new(
            origin1, vp1, 1.25, 76.0, 740.0, -1.0, 496.0, 310.0, false, false,
        )
    );
    assert_ne!(
        k1,
        CustomizeParentGeometryKey::new(
            origin1, vp1, 1.25, 76.0, -1.0, 740.0, 496.0, 310.0, false, false,
        )
    );
    assert_ne!(
        k1,
        CustomizeParentGeometryKey::new(
            origin1, vp1, 1.25, 76.0, -1.0, -1.0, 344.0, 310.0, false, false,
        )
    );
    assert_ne!(
        k1,
        CustomizeParentGeometryKey::new(
            origin1, vp1, 1.25, 76.0, -1.0, -1.0, 496.0, 386.0, false, false,
        )
    );
    assert_ne!(
        k1,
        CustomizeParentGeometryKey::new(
            origin1, vp1, 1.25, 76.0, -1.0, -1.0, 496.0, 310.0, true, false,
        )
    );
    assert_ne!(
        k1,
        CustomizeParentGeometryKey::new(
            origin1, vp1, 1.25, 76.0, -1.0, -1.0, 496.0, 310.0, false, true,
        )
    );
}

#[test]
fn customize_toolbar_snapshot_reverts_only_customization_fields() {
    use super::super::super::drag::CustomizeToolbarSnapshot;
    use vetra_core::{
        AppSettings, Language, MenuButtonIcon, TabAudioIconPosition, TabMinWidth, ToolbarItem,
    };

    let original = AppSettings {
        panels: vec![
            vetra_core::ChromePanelConfig {
                id: "url-bar".to_string(),
                edge: vetra_core::PanelEdge::Top,
                auto_hide: false,
                items: vec![
                    ToolbarItem::WindowControls,
                    ToolbarItem::Back,
                    ToolbarItem::AddressBar,
                ],
                width_px: None,
                full_height: false,
            },
            vetra_core::ChromePanelConfig {
                id: "tab-bar".to_string(),
                edge: vetra_core::PanelEdge::Bottom,
                auto_hide: true,
                items: vec![ToolbarItem::Menu, ToolbarItem::TabStrip],
                width_px: None,
                full_height: false,
            },
        ],
        menu_button_icon: MenuButtonIcon::Logo,
        menu_button_logo_color: true,
        menu_button_logo_chevron: false,
        hide_back_when_empty: true,
        hide_forward_when_empty: false,
        tab_min_width: TabMinWidth::Px(72),
        tab_max_width_px: 260,
        tab_audio_icon_position: TabAudioIconPosition::RightOfSiteIcon,
        ..AppSettings::default()
    };

    let snapshot = CustomizeToolbarSnapshot::from_settings(&original);
    let mut unchanged = original.clone();
    assert!(!snapshot.apply_to(&mut unchanged));

    let mut edited = original.clone();
    edited.panels = vetra_core::ChromePanelConfig::default_panels();
    edited.menu_button_icon = MenuButtonIcon::Bars;
    edited.menu_button_logo_color = false;
    edited.menu_button_logo_chevron = true;
    edited.hide_back_when_empty = false;
    edited.hide_forward_when_empty = true;
    edited.tab_min_width = TabMinWidth::Auto;
    edited.tab_max_width_px = 240;
    edited.tab_audio_icon_position = TabAudioIconPosition::LeftOfCloseButton;
    // Unrelated settings must stay intact when canceling customization.
    edited.language = Language::Russian;

    assert!(snapshot.apply_to(&mut edited));
    assert_eq!(edited.panels, original.panels);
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
    assert_eq!(edited.tab_min_width, original.tab_min_width);
    assert_eq!(edited.tab_max_width_px, original.tab_max_width_px);
    assert_eq!(
        edited.tab_audio_icon_position,
        original.tab_audio_icon_position
    );
    assert_eq!(edited.language, Language::Russian);
}

#[test]
fn toolbar_context_menu_and_popover_heights_scale_with_widget_options() {
    use crate::widgets::menu_popup_height;
    use vetra_core::ToolbarItem;

    // Toolbar context menu heights:
    // - Normal mode on ordinary button or empty bar -> 1 item ("Customize interface" / "Done"), 0 dividers.
    // - Normal mode on Reload button -> 2 items ("Reload without cache", "Customize interface"), 1 divider.
    assert_eq!(
        toolbar_context_menu_height(ToolbarContextMenuKind::Default),
        menu_popup_height(1, 0)
    );
    assert_eq!(
        toolbar_context_menu_height(ToolbarContextMenuKind::ReloadIgnoreCache),
        menu_popup_height(2, 1)
    );
    assert_eq!(
        toolbar_context_menu_height(ToolbarContextMenuKind::Panel {
            has_move_to_other_edge: true,
            is_vertical: false,
        }),
        menu_popup_height(5, 2)
    );
    assert_eq!(
        toolbar_context_menu_height(ToolbarContextMenuKind::Panel {
            has_move_to_other_edge: false,
            is_vertical: false,
        }),
        menu_popup_height(4, 2)
    );
    assert_eq!(
        toolbar_context_menu_height(ToolbarContextMenuKind::Panel {
            has_move_to_other_edge: true,
            is_vertical: true,
        }),
        menu_popup_height(6, 2)
    );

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
    let horizontal_tab_strip_h = toolbar_widget_popover_height(
        ToolbarItem::TabStrip,
        &ToolbarWidgetSettingsState::TabStrip {
            is_vertical: false,
            tab_min_width_lower_px: 34,
            tab_min_width: vetra_core::TabMinWidth::Auto,
            tab_max_width_px: 240,
            tab_audio_icon_position: vetra_core::TabAudioIconPosition::LeftOfCloseButton,
            show_new_tab_label: true,
        },
    );
    let vertical_tab_strip_h = toolbar_widget_popover_height(
        ToolbarItem::TabStrip,
        &ToolbarWidgetSettingsState::TabStrip {
            is_vertical: true,
            tab_min_width_lower_px: 34,
            tab_min_width: vetra_core::TabMinWidth::Auto,
            tab_max_width_px: 240,
            tab_audio_icon_position: vetra_core::TabAudioIconPosition::LeftOfCloseButton,
            show_new_tab_label: true,
        },
    );
    assert!(
        horizontal_tab_strip_h
            > toolbar_widget_popover_height(ToolbarItem::Reload, &ToolbarWidgetSettingsState::None)
    );
    assert!(
        vertical_tab_strip_h > horizontal_tab_strip_h,
        "vertical tab strip popover must allocate space for the new-tab label checkbox"
    );
}

#[test]
fn widget_popover_origin_adapts_to_all_four_panel_edges() {
    use crate::dialogs::WIDGET_POPOVER_GAP_BELOW_ITEM_PX;
    use crate::window::customize::compute_widget_popover_origin;

    let item = Bounds::new(point(px(20.0), px(80.0)), size(px(220.0), px(600.0)));
    let (popup_w, popup_h) = (340.0, 290.0);

    let (left_x, left_y) =
        compute_widget_popover_origin(vetra_core::PanelEdge::Left, item, popup_w, popup_h);
    assert!((left_x - (240.0 + WIDGET_POPOVER_GAP_BELOW_ITEM_PX)).abs() < 0.01);
    assert!((left_y - 80.0).abs() < 0.01);

    let right_item = Bounds::new(point(px(1000.0), px(80.0)), size(px(220.0), px(600.0)));
    let (right_x, right_y) =
        compute_widget_popover_origin(vetra_core::PanelEdge::Right, right_item, popup_w, popup_h);
    assert!((right_x - (1000.0 - popup_w - WIDGET_POPOVER_GAP_BELOW_ITEM_PX)).abs() < 0.01);
    assert!((right_y - 80.0).abs() < 0.01);

    let top_item = Bounds::new(point(px(100.0), px(8.0)), size(px(400.0), px(34.0)));
    let (top_x, top_y) =
        compute_widget_popover_origin(vetra_core::PanelEdge::Top, top_item, popup_w, popup_h);
    assert!((top_x - (300.0 - popup_w * 0.5)).abs() < 0.01);
    assert!((top_y - (42.0 + WIDGET_POPOVER_GAP_BELOW_ITEM_PX)).abs() < 0.01);

    let bottom_item = Bounds::new(point(px(100.0), px(680.0)), size(px(400.0), px(34.0)));
    let (bottom_x, bottom_y) =
        compute_widget_popover_origin(vetra_core::PanelEdge::Bottom, bottom_item, popup_w, popup_h);
    assert!((bottom_x - (300.0 - popup_w * 0.5)).abs() < 0.01);
    assert!((bottom_y - (680.0 - popup_h - WIDGET_POPOVER_GAP_BELOW_ITEM_PX)).abs() < 0.01);
}

#[test]
fn side_panel_resize_handle_renders_when_expanded_including_customize_mode() {
    assert!(VetraWindow::should_render_side_panel_resize_handle(
        true, false, false
    ));
    assert!(!VetraWindow::should_render_side_panel_resize_handle(
        true, false, true
    ));
    assert!(!VetraWindow::should_render_side_panel_resize_handle(
        true, true, false
    ));
    assert!(!VetraWindow::should_render_side_panel_resize_handle(
        false, false, false
    ));
}

#[test]
fn panel_customize_outline_only_shows_for_empty_panels() {
    use super::super::super::render_chrome::ChromePanelRenderCtx;

    assert!(ChromePanelRenderCtx::should_render_panel_customize_outline(
        true, true
    ));
    assert!(!ChromePanelRenderCtx::should_render_panel_customize_outline(true, false));
    assert!(!ChromePanelRenderCtx::should_render_panel_customize_outline(false, true));
}

#[test]
fn customize_snapshot_tracks_side_panel_width_changes() {
    use super::super::super::drag::CustomizeToolbarSnapshot;

    let mut settings = AppSettings::default();
    settings.panels.push(vetra_core::ChromePanelConfig {
        id: "side-left".to_string(),
        edge: PanelEdge::Left,
        auto_hide: false,
        items: Vec::new(),
        width_px: Some(240),
        full_height: false,
    });

    let before = CustomizeToolbarSnapshot::from_settings(&settings);
    settings
        .panel_by_id_mut("side-left")
        .unwrap()
        .set_width_px(320);
    let after = CustomizeToolbarSnapshot::from_settings(&settings);
    assert_ne!(before, after);

    assert!(before.apply_to(&mut settings));
    assert_eq!(
        settings
            .panel_by_id("side-left")
            .unwrap()
            .1
            .resolved_width_px(),
        240
    );
}

#[test]
fn side_panel_auto_hide_toggle_updates_both_setting_and_panel_visibility() {
    let mut settings = AppSettings::default();
    settings.panels.push(vetra_core::ChromePanelConfig {
        id: "side-left".to_string(),
        edge: PanelEdge::Left,
        auto_hide: false,
        items: vec![ToolbarItem::TabStrip],
        width_px: Some(240),
        full_height: false,
    });
    let mut state = BrowserState::new(vetra_core::UnloadPolicy::default());
    assert!(state.is_panel_visible("side-left"));

    let toggled_on = super::super::super::input::apply_side_panels_auto_hide_toggle(
        &mut settings,
        &mut state,
        None,
    );
    assert_eq!(toggled_on, Some(true));
    assert!(settings.panel_by_id("side-left").unwrap().1.auto_hide);
    assert!(
        !state.is_panel_visible("side-left"),
        "toggling side-panel auto_hide on must mark panel hidden so it actually collapses"
    );

    let toggled_off = super::super::super::input::apply_side_panels_auto_hide_toggle(
        &mut settings,
        &mut state,
        Some(PanelEdge::Left),
    );
    assert_eq!(toggled_off, Some(false));
    assert!(!settings.panel_by_id("side-left").unwrap().1.auto_hide);
    assert!(
        state.is_panel_visible("side-left"),
        "toggling side-panel auto_hide off must restore panel visibility"
    );
}

#[test]
fn side_and_bottom_edge_hover_respects_vertical_band_and_leave_poll() {
    let geometry = SideAndBottomEdgeGeometry {
        viewport_width: 1200.0,
        viewport_height: 800.0,
        top_chrome_bottom_y: 42.0,
        bottom_chrome_top_y: None,
        real_bottom_chrome_top_y: None,
        left_chrome_right_x: Some(50.0),
        right_chrome_left_x: Some(1150.0),
        left_full_height: false,
        right_full_height: false,
    };

    // Hovering top-left toolbar button (y < top_chrome_bottom_y) must NOT trigger left panel
    // when the left panel sits between top and bottom chrome.
    let over_top_bar = compute_side_and_bottom_edge_hover(
        EdgeHoverState::default(),
        Some((20.0, 20.0)),
        geometry,
        false,
    );
    assert!(!over_top_bar.near_left);
    assert!(!over_top_bar.near_right);

    // When the left panel is full window height, hovering the top-left corner DOES trigger it.
    let full_height_left_geom = SideAndBottomEdgeGeometry {
        left_full_height: true,
        ..geometry
    };
    let over_top_left_full = compute_side_and_bottom_edge_hover(
        EdgeHoverState::default(),
        Some((20.0, 20.0)),
        full_height_left_geom,
        false,
    );
    assert!(over_top_left_full.near_left);
    assert!(!over_top_left_full.near_right);

    // Hovering the collapsed left rail inside the side vertical band triggers near_left.
    let over_left_rail = compute_side_and_bottom_edge_hover(
        EdgeHoverState::default(),
        Some((24.0, 200.0)),
        geometry,
        false,
    );
    assert!(over_left_rail.near_left);
    assert!(!over_left_rail.near_right);

    // Once expanded (left_chrome_right_x = 240), moving onto the CEF web page (x = 300)
    // must clear near_left so the side panel collapses back.
    let expanded_geom = SideAndBottomEdgeGeometry {
        left_chrome_right_x: Some(240.0),
        ..geometry
    };
    let moved_to_page = compute_side_and_bottom_edge_hover(
        over_left_rail,
        Some((300.0, 200.0)),
        expanded_geom,
        false,
    );
    assert!(!moved_to_page.near_left);

    // Leaving the window completely (sample = None) clears near_left unless a popup menu is open.
    let left_window =
        compute_side_and_bottom_edge_hover(over_left_rail, None, expanded_geom, false);
    assert!(!left_window.near_left);

    let left_window_with_menu =
        compute_side_and_bottom_edge_hover(over_left_rail, None, expanded_geom, true);
    assert!(left_window_with_menu.near_left);
}

fn build_auto_hide_side_panels_test_settings(base: &AppSettings) -> AppSettings {
    let mut next = base.clone();
    next.animations = true;
    next.panels = vec![
        vetra_core::ChromePanelConfig {
            id: "url-bar".to_string(),
            edge: PanelEdge::Top,
            auto_hide: false,
            items: vec![
                ToolbarItem::Back,
                ToolbarItem::Forward,
                ToolbarItem::Reload,
                ToolbarItem::AddressBar,
                ToolbarItem::WindowControls,
            ],
            width_px: None,
            full_height: false,
        },
        vetra_core::ChromePanelConfig {
            id: "side-tabs".to_string(),
            edge: PanelEdge::Left,
            auto_hide: true,
            items: vec![ToolbarItem::TabStrip],
            width_px: Some(220),
            full_height: false,
        },
        vetra_core::ChromePanelConfig {
            id: "side-bookmarks".to_string(),
            edge: PanelEdge::Right,
            auto_hide: true,
            items: vec![ToolbarItem::BookmarksBar],
            width_px: Some(200),
            full_height: false,
        },
    ];
    next
}

fn open_auto_hide_side_panels_customize_test_window(
    cx: &mut gpui::TestAppContext,
) -> (
    gpui::Entity<VetraWindow>,
    &mut gpui::VisualTestContext,
    std::path::PathBuf,
) {
    use std::sync::atomic::AtomicU64;

    static DIR_COUNTER: AtomicU64 = AtomicU64::new(1);
    let dir = std::env::temp_dir().join(format!(
        "vetra-customize-side-exit-{}-{}",
        std::process::id(),
        DIR_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::create_dir_all(&dir);
    let config = AppConfig {
        theme_path: dir.join("theme.css"),
        script_path: dir.join("init.js"),
        settings_path: dir.join("settings.cfg"),
        session_path: dir.join("session.cfg"),
        app_version: "test".to_string(),
        initial_urls: vec![InternalPage::NewTab.url().to_string()],
    };
    let mut store = vetra_core::BookmarkStore::new();
    let _ = store.add_bookmark(
        vetra_core::BookmarkId::ROOT,
        "Rust",
        "https://www.rust-lang.org",
        1,
    );
    let (view, vcx) = cx.add_window_view(move |window, cx| {
        hub::create_test_vetra_window(config, Some(store), window, cx)
    });
    vcx.simulate_resize(size(px(1200.0), px(720.0)));
    vcx.run_until_parked();
    view.update(vcx, |w, cx| {
        let next = build_auto_hide_side_panels_test_settings(&w.settings);
        w.apply_loaded_settings(next, cx);
        cx.notify();
    });
    let _ = vcx.refresh();
    (view, vcx, dir)
}

fn set_side_panel_slides_phase(w: &mut VetraWindow, visible: bool) {
    let now = Instant::now();
    for id in ["side-tabs", "side-bookmarks"] {
        w.chrome_metrics.panel_slides.insert(
            id.to_string(),
            crate::motion::TabBarSlideState::new_with_dynamics(
                visible,
                crate::motion::PanelSlideDynamics::SideOverlay,
                now,
            ),
        );
    }
}

#[gpui::test]
fn exiting_customize_collapses_auto_hide_side_panels_inline_without_overlay_or_dwell(
    cx: &mut gpui::TestAppContext,
) {
    let (view, vcx, dir) = open_auto_hide_side_panels_customize_test_window(cx);

    // Enter Customize mode and let both side panels reach fully expanded inline width.
    view.update(vcx, |w, cx| {
        w.set_customize_toolbar_active(true, cx);
        set_side_panel_slides_phase(w, true);
        cx.notify();
    });
    let _ = vcx.refresh();

    let (expanded_left, expanded_right, expanded_vp_bounds) = view.read_with(vcx, |w, _| {
        (
            *w.chrome_metrics.real_left_chrome_right_x.borrow(),
            *w.chrome_metrics.real_right_chrome_left_x.borrow(),
            w.chrome_metrics.latest_viewport_bounds.get(),
        )
    });
    assert!(expanded_left.is_some_and(|x| x >= 210.0));
    assert!(expanded_right.is_some_and(|x| x <= 1010.0));
    let expanded_vb = expanded_vp_bounds.expect("prepaint must capture live viewport bounds");
    assert!(
        f32::from(expanded_vb.origin.x) >= 210.0
            && f32::from(expanded_vb.origin.x + expanded_vb.size.width) <= 1010.0
    );

    // Exit Customize mode and render the very next frame.
    view.update(vcx, |w, cx| {
        w.set_customize_toolbar_active(false, cx);
    });
    let _ = vcx.refresh();

    let (exit_left_x, exit_right_x, left_target, right_target, hover_left_armed, collapsing_count) =
        view.read_with(vcx, |w, _| {
            (
                *w.chrome_metrics.real_left_chrome_right_x.borrow(),
                *w.chrome_metrics.real_right_chrome_left_x.borrow(),
                w.chrome_metrics
                    .panel_slides
                    .get("side-tabs")
                    .map(crate::motion::TabBarSlideState::target_visible),
                w.chrome_metrics
                    .panel_slides
                    .get("side-bookmarks")
                    .map(crate::motion::TabBarSlideState::target_visible),
                w.chrome_metrics.left_hover_left_at.is_some()
                    || w.chrome_metrics.right_hover_left_at.is_some(),
                w.chrome_metrics.side_panels_collapsing_from_customize.len(),
            )
        });
    assert_eq!(left_target, Some(false));
    assert_eq!(right_target, Some(false));
    assert!(!hover_left_armed);
    assert_eq!(collapsing_count, 2);
    assert!(exit_left_x.is_some_and(|x| x > 140.0));
    assert!(exit_right_x.is_some_and(|x| x < 1080.0));

    // Once both slides finish collapsing to 0.0, inline collapse state clears cleanly.
    view.update(vcx, |w, cx| {
        set_side_panel_slides_phase(w, false);
        cx.notify();
    });
    let _ = vcx.refresh();
    let (settled_collapsing, settled_left_x, settled_right_x) = view.read_with(vcx, |w, _| {
        (
            w.chrome_metrics.side_panels_collapsing_from_customize.len(),
            *w.chrome_metrics.real_left_chrome_right_x.borrow(),
            *w.chrome_metrics.real_right_chrome_left_x.borrow(),
        )
    });
    assert_eq!(settled_collapsing, 0);
    assert!(settled_left_x.is_some_and(|x| x <= 60.0));
    assert!(settled_right_x.is_some_and(|x| x >= 1140.0));

    view.update(vcx, |w, cx| {
        w.close_customize_toolbar_bar(cx);
    });
    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn entering_customize_creates_and_presents_scrim_on_frame_zero_before_palette_spawns(
    cx: &mut gpui::TestAppContext,
) {
    let (view, vcx, dir) = open_auto_hide_side_panels_customize_test_window(cx);

    // Trigger Customize mode and render exactly Frame 0 (do not park async palette open).
    view.update(vcx, |w, cx| {
        w.set_customize_toolbar_active(true, cx);
        cx.notify();
    });
    let _ = vcx.refresh();

    let (bar_window_open, bar_opening, scrim_hwnd, scrim_rect) = view.read_with(vcx, |w, _| {
        (
            w.toolbar.bar_window.is_some(),
            w.toolbar.bar_opening,
            w.toolbar.scrim_hwnd,
            w.toolbar.scrim_last_rect.get(),
        )
    });
    assert!(
        !bar_window_open && bar_opening,
        "palette popup should still be opening asynchronously on Frame 0"
    );
    #[cfg(target_os = "windows")]
    assert_ne!(
        scrim_hwnd, 0,
        "dimming scrim HWND must be created immediately on Frame 0 without waiting for palette open"
    );
    #[cfg(target_os = "windows")]
    assert!(
        scrim_rect.is_some(),
        "Frame 0 prepaint must compute and stage dimming scrim geometry immediately"
    );
    #[cfg(not(target_os = "windows"))]
    let _ = (scrim_hwnd, scrim_rect);

    // Rapid exit before the palette popup finishes opening must cleanly release the scrim.
    view.update(vcx, |w, cx| {
        w.set_customize_toolbar_active(false, cx);
        cx.notify();
    });
    let _ = vcx.refresh();
    let active_scrim_after_exit = view.read_with(vcx, |w, _| w.toolbar.scrim_hwnd);
    assert_eq!(active_scrim_after_exit, 0);

    view.update(vcx, |w, cx| {
        w.close_customize_toolbar_bar(cx);
    });
    let _ = std::fs::remove_dir_all(&dir);
}
