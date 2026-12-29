use super::controls::{configure_sidebar_nav_motion, resolve_sidebar_nav_item_visuals};
use super::scrollbar::resolve_tab_strip_overlay_scroll_bounds;
use super::*;
use crate::motion::{InteractiveMotion, InteractiveMotionState, MotionFrame};
use gpui::{
    DevicePixels, Hsla, ScrollDelta, SharedString, SvgRenderer, SvgSize, TransformationMatrix, div,
    point, px, rgba, size,
};
use std::sync::Arc;
use std::time::{Duration, Instant};
use vetra_core::parse_stylesheet;

#[test]
fn computes_exact_menu_popup_pixel_height() {
    assert_eq!(menu_popup_height(2, 1), 81.0);
    assert_eq!(menu_popup_height(3, 1), 113.0);
    assert_eq!(menu_popup_height(1, 0), 42.0);
}

#[test]
fn popup_menu_reserves_leading_gutter_only_when_any_item_has_check_or_icon() {
    let plain = vec![MenuItem::new("a", "Open"), MenuItem::new("b", "Close")];
    assert!(!menu_should_reserve_leading_slot(&plain));

    let with_unchecked = vec![
        MenuItem::new("a", "Open"),
        MenuItem::new("b", "Hide when empty").checked(false),
    ];
    assert!(menu_should_reserve_leading_slot(&with_unchecked));

    let with_checked = vec![
        MenuItem::new("a", "Open"),
        MenuItem::new("b", "Pin").checked(true),
    ];
    assert!(menu_should_reserve_leading_slot(&with_checked));

    let with_icon = vec![
        MenuItem::new("a", "Open").icon(IconGlyph::Globe),
        MenuItem::new("b", "Customize"),
    ];
    assert!(menu_should_reserve_leading_slot(&with_icon));
}

#[test]
fn computes_select_popup_height_and_caps_at_max_visible_items() {
    assert_eq!(select_popup_height(2), 74.0);
    assert_eq!(select_popup_height(5), 170.0);
    assert_eq!(select_popup_height(SELECT_MAX_VISIBLE_ITEMS), 266.0);
    assert_eq!(select_popup_height(14), 266.0);
}

#[test]
fn select_resolves_selected_option_label_or_placeholder() {
    let with_selection = Select::new("lang", false)
        .placeholder("Choose language")
        .option(SelectOption::new("en", "English", false))
        .option(SelectOption::new("ru", "Русский", true));
    assert_eq!(with_selection.selected_label().as_ref(), "Русский");

    let fallback = Select::new("lang", false)
        .placeholder("Choose language")
        .option(SelectOption::new("en", "English", false))
        .option(SelectOption::new("ru", "Русский", false));
    assert_eq!(fallback.selected_label().as_ref(), "Choose language");
}

#[test]
fn select_state_toggles_switches_active_dropdown_and_dismisses() {
    let mut state = SelectState::new();
    assert!(!state.has_open());
    assert!(!state.is_open("setting-language-select"));
    assert!(!state.dismiss());

    assert!(state.toggle("setting-language-select"));
    assert!(state.has_open());
    assert!(state.is_open("setting-language-select"));

    assert!(state.toggle("setting-search-select"));
    assert!(!state.is_open("setting-language-select"));
    assert!(state.is_open("setting-search-select"));

    assert!(!state.toggle("setting-search-select"));
    assert!(!state.has_open());
    assert!(!state.is_open("setting-search-select"));

    assert!(state.toggle("setting-language-select"));
    assert!(state.dismiss());
    assert!(!state.has_open());
    assert!(!state.dismiss());
}

#[test]
fn palette_inherits_solid_colors_from_stylesheet_and_keeps_accent_for_gradients() {
    let css = r"
            #root {
                background: #101218;
                color: #eef2ff;
            }
            .nav-btn {
                background: #222836;
                border: 1px solid #333c52;
            }
            .nav-btn:hover {
                background: #2f384d;
            }
            .tab.active {
                background: linear-gradient(135deg, #334066 0%, #273252 100%);
            }
        ";
    let sheet = parse_stylesheet(css).expect("valid stylesheet");
    let palette = UiPalette::from_stylesheet(&sheet);

    assert_eq!(palette.window_bg, Hsla::from(rgba(0x10_12_18_ff)));
    assert_eq!(palette.text_primary, Hsla::from(rgba(0xee_f2_ff_ff)));
    assert_eq!(palette.control_bg, Hsla::from(rgba(0x22_28_36_ff)));
    assert_eq!(palette.control_border, Hsla::from(rgba(0x33_3c_52_ff)));
    assert_eq!(palette.control_hover_bg, Hsla::from(rgba(0x2f_38_4d_ff)));
    // Gradient active tab keeps crisp blue accent for checkboxes/primary buttons
    assert_eq!(palette.accent_bg, UiPalette::dark().accent_bg);
    assert_eq!(palette.link, UiPalette::dark().link);

    let light_sheet =
        parse_stylesheet("#root { background: #f8fafc; color: #0f172a; }").expect("light css");
    let light_palette = UiPalette::from_stylesheet(&light_sheet);
    assert_eq!(light_palette.link, Hsla::from(rgba(0x25_63_eb_ff)));
    assert_eq!(light_palette.link_hover, Hsla::from(rgba(0x1d_4e_d8_ff)));
}

#[test]
fn all_vector_icon_svgs_parse_and_rasterize_cleanly() {
    assert!(IconGlyph::ALL.contains(&IconGlyph::ChevronDown));
    assert!(IconGlyph::ALL.contains(&IconGlyph::ChevronUp));
    assert!(IconGlyph::ALL.contains(&IconGlyph::AppWindow));
    assert!(IconGlyph::ALL.contains(&IconGlyph::LogOut));
    let renderer = gpui::SvgRenderer::new(std::sync::Arc::new(()));
    let mut seen_keys = std::collections::HashSet::new();

    for &glyph in IconGlyph::ALL {
        assert!(
            seen_keys.insert(glyph.cache_key()),
            "duplicate cache key for {glyph:?}"
        );
        let image = renderer
            .render_single_frame(glyph.svg_bytes(), 1.0)
            .unwrap_or_else(|err| panic!("failed to rasterize {glyph:?}: {err}"));
        let size = image.size(0);
        assert!(
            i32::from(size.width) > 0 && i32::from(size.height) > 0,
            "zero-sized rasterization for {glyph:?}: {size:?}"
        );
        let bytes = image
            .as_bytes(0)
            .unwrap_or_else(|| panic!("missing frame bytes for {glyph:?}"));
        assert!(
            bytes.as_chunks::<4>().0.iter().any(|bgra| bgra[3] > 0),
            "rasterized icon {glyph:?} had no visible alpha pixels"
        );
    }
}

#[test]
fn optical_baseline_delta_centers_segoe_ui_labels_in_tabs_and_buttons() {
    // DirectWrite Segoe UI design metrics (unitsPerEm = 2048):
    // ascent = 2210, descent = 514, capHeight = 1434, xHeight = 1024.
    for (font_px, box_height_px) in [
        (16.0_f32, 26.0_f32),
        (14.0, 20.0),
        (13.0, 18.0),
        (12.0, 17.0),
    ] {
        let scale = font_px / 2048.0;
        let ascent = px(2210.0 * scale);
        let descent = px(514.0 * scale);
        let cap_height = px(1434.0 * scale);
        let x_height = px(1024.0 * scale);
        let line_height = px(box_height_px);

        let delta = optical_baseline_delta(ascent, descent, cap_height, x_height);
        assert!(
            delta < px(-1.0),
            "expected upward optical shift < -1px for Segoe UI at {font_px}px, got {delta:?}"
        );

        let bounds = gpui::bounds(
            point(px(12.0), px(41.0)),
            gpui::size(px(120.0), line_height),
        );
        let shifted = UiLabel::shift_bounds(bounds, delta);
        assert_eq!(shifted.origin.x, bounds.origin.x);
        assert_eq!(shifted.size, bounds.size);

        // GPUI's paint_line places baseline at `origin.y + (line_height - ascent - descent)/2 + ascent`.
        let painted_baseline = shifted.origin.y + (line_height - ascent - descent) * 0.5 + ascent;
        let box_center_y = bounds.origin.y + line_height * 0.5;
        let expected_optical_height = (cap_height * 2.0 + x_height) / 3.0;
        let optical_band_center_y = painted_baseline - expected_optical_height * 0.5;

        assert!(
            (f32::from(optical_band_center_y) - f32::from(box_center_y)).abs() < 0.01,
            "expected optical glyph center {optical_band_center_y:?} to match box center {box_center_y:?} at {font_px}px"
        );
    }

    // Fallbacks when x_height or cap_height are absent in custom/symbol fonts.
    let cap_only = optical_baseline_delta(px(17.0), px(4.0), px(11.0), px(0.0));
    assert!((f32::from(cap_only) - (-1.0)).abs() < 0.01);
    assert_eq!(
        optical_baseline_delta(px(17.0), px(4.0), px(0.0), px(0.0)),
        px(0.0)
    );
}

#[test]
fn rotation_matrix_keeps_icon_center_stationary_and_rotates_quadrants() {
    assert!(IconGlyph::ALL.contains(&IconGlyph::LoaderCircle));

    let apply = |m: TransformationMatrix, x: f32, y: f32| -> (f32, f32) {
        (
            m.rotation_scale[0][0] * x + m.rotation_scale[0][1] * y + m.translation[0],
            m.rotation_scale[1][0] * x + m.rotation_scale[1][1] * y + m.translation[1],
        )
    };

    for scale in [1.0_f32, 1.25, 1.5, 2.0] {
        let center = point(px(24.0), px(15.0));
        let m = icon_rotation_matrix(center, scale, std::f32::consts::FRAC_PI_2);

        let center_phys = (24.0 * scale, 15.0 * scale);
        let (rx, ry) = apply(m, center_phys.0, center_phys.1);
        assert!(
            (rx - center_phys.0).abs() < 1e-3 && (ry - center_phys.1).abs() < 1e-3,
            "expected center ({}, {}) to stay fixed at scale {scale}, got ({rx}, {ry})",
            center_phys.0,
            center_phys.1
        );

        // 90 deg clockwise turns (cx + r, cy) -> (cx, cy + r).
        let r = 6.0 * scale;
        let (qx, qy) = apply(m, center_phys.0 + r, center_phys.1);
        assert!(
            (qx - center_phys.0).abs() < 1e-3 && (qy - (center_phys.1 + r)).abs() < 1e-3,
            "expected right edge to rotate clockwise to bottom edge at scale {scale}, got ({qx}, {qy})"
        );
    }
}

#[test]
fn app_icon_rasterizes_full_color_frameless_gradient_at_exact_dpi_and_caches_frames() {
    let renderer = SvgRenderer::new(Arc::new(()));
    let icon = AppIcon::new(ABOUT_APP_ICON_SIZE_PX);
    assert_eq!(icon.size_px(), 64.0);

    for (scale, expected_phys) in [(1.0_f32, 64_i32), (1.25, 80), (1.5, 96), (2.0, 128)] {
        let frame_image = icon
            .rasterize(scale, &renderer)
            .unwrap_or_else(|| panic!("expected AppIcon frame at scale {scale}"));
        let frame_size = frame_image.size(0);
        assert_eq!(
            (i32::from(frame_size.width), i32::from(frame_size.height)),
            (expected_phys, expected_phys),
            "expected exact {expected_phys}x{expected_phys} physical pixels at scale {scale}"
        );

        let bytes = frame_image
            .as_bytes(0)
            .expect("expected BGRA pixel buffer for AppIcon");
        // Top-left corner of the frameless icon must remain transparent.
        let corner = &bytes[0..4];
        assert_eq!(
            corner[3], 0,
            "expected transparent corner pixel on frameless AppIcon, got BGRA={corner:?}"
        );

        // Spiral ribbon pixels must carry full-color blue gradients (B > G > R, alpha > 0),
        // rather than a monochrome mask.
        let has_blue_gradient_pixel = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .any(|bgra| bgra[3] > 200 && bgra[0] > bgra[1] && bgra[1] > bgra[2] && bgra[2] > 0);
        assert!(
            has_blue_gradient_pixel,
            "expected full-color blue gradient pixels (B > G > R > 0) at scale {scale}"
        );

        let cached = icon
            .rasterize(scale, &renderer)
            .expect("expected cached AppIcon frame");
        assert!(
            Arc::ptr_eq(&frame_image, &cached),
            "expected repeated rasterize at scale {scale} to reuse cached RenderImage"
        );
    }

    let dpr1 = icon.rasterize(1.0, &renderer).unwrap();
    let dpr2 = icon.rasterize(2.0, &renderer).unwrap();
    assert!(
        !Arc::ptr_eq(&dpr1, &dpr2),
        "expected distinct cached RenderImages for 1x and 2x DPI scales"
    );
}

#[test]
fn scrollbar_thumb_hides_when_content_fits_and_tracks_top_mid_bottom_offsets() {
    assert_eq!(compute_scrollbar_thumb(600.0, 0.0, 0.0, 4.0), None);
    assert_eq!(compute_scrollbar_thumb(600.0, 0.3, 0.0, 4.0), None);

    // Viewport 600px, max_scroll 600px -> total content 1200px, track = 592px -> thumb = 296px, travel = 296px.
    let top = compute_scrollbar_thumb(600.0, 600.0, 0.0, 4.0)
        .expect("expected thumb when content overflows");
    assert!((top.thumb_height_px - 296.0).abs() < 0.01);
    assert!((top.travel_px - 296.0).abs() < 0.01);
    assert!((top.thumb_top_offset_px - 4.0).abs() < 0.01);

    let mid = compute_scrollbar_thumb(600.0, 600.0, -300.0, 4.0).unwrap();
    assert!((mid.thumb_top_offset_px - 152.0).abs() < 0.01);

    let bot = compute_scrollbar_thumb(600.0, 600.0, -600.0, 4.0).unwrap();
    assert!((bot.thumb_top_offset_px - 300.0).abs() < 0.01);
}

#[test]
fn scrollbar_mode_defaults_to_permanent_fluent_unless_explicitly_overridden() {
    assert_eq!(parse_overlay_scrollbar_override("1"), Some(true));
    assert_eq!(parse_overlay_scrollbar_override(" true "), Some(true));
    assert_eq!(parse_overlay_scrollbar_override("0"), Some(false));
    assert_eq!(parse_overlay_scrollbar_override("FALSE"), Some(false));
    assert_eq!(parse_overlay_scrollbar_override("auto"), None);

    // Permanent Vivaldi-style Fluent scrollbar (`overlay == false`) is the default everywhere
    // when no explicit test override is set.
    if std::env::var_os("VETRA_TEST_OVERLAY_SCROLLBARS").is_none() {
        assert!(!system_prefers_overlay_scrollbars());
    }
}

#[test]
fn fluent_scrollbar_layout_matches_chromium_overlay_and_classic_dimensions_without_vertical_jump() {
    assert_eq!(
        compute_fluent_scrollbar_layout(600.0, 0.0, 0.0, true, 0.0, false),
        None
    );

    let minimal = compute_fluent_scrollbar_layout(600.0, 600.0, -300.0, true, 0.0, false)
        .expect("expected overlay minimal layout");
    let expanded = compute_fluent_scrollbar_layout(600.0, 600.0, -300.0, true, 1.0, false)
        .expect("expected overlay expanded layout");
    let pressed = compute_fluent_scrollbar_layout(600.0, 600.0, -300.0, true, 1.0, true)
        .expect("expected overlay pressed layout");
    let classic = compute_fluent_scrollbar_layout(600.0, 600.0, -300.0, false, 0.0, false)
        .expect("expected classic layout");

    assert_eq!(minimal.strip_width_px, 15.0);
    assert_eq!(minimal.capsule_inset_px, 1.0);
    assert_eq!(minimal.capsule_width_px, 13.0);
    assert_eq!(minimal.button_height_px, 18.0);
    assert!((minimal.thumb_width_px - 4.0).abs() < 0.01);
    assert!((expanded.thumb_width_px - 9.0).abs() < 0.01);
    assert!((expanded.thumb_right_offset_px - 3.0).abs() < 0.01);
    assert!((pressed.thumb_width_px - 10.0).abs() < 0.01);
    assert!((pressed.thumb_right_offset_px - 2.5).abs() < 0.01);

    // Hovering to expand the capsule and reveal arrows must not jump the thumb vertically.
    assert!((minimal.thumb_top_px - expanded.thumb_top_px).abs() < 0.001);
    assert!((minimal.thumb_height_px - expanded.thumb_height_px).abs() < 0.001);

    // Classic non-overlay scrollbar paints a full 15px capsule with 0px inset and 9px centered thumb.
    assert_eq!(classic.capsule_inset_px, 0.0);
    assert_eq!(classic.capsule_width_px, 15.0);
    assert_eq!(classic.button_height_px, 18.0);
    assert!((classic.thumb_width_px - 9.0).abs() < 0.01);

    // Compact viewports (< 72px) omit arrow buttons so the thumb still has travel room.
    let compact = compute_fluent_scrollbar_layout(56.0, 200.0, 0.0, true, 1.0, false)
        .expect("expected compact layout");
    assert_eq!(compact.button_height_px, 0.0);
}

#[test]
fn fluent_scrollbar_hit_testing_and_arrow_or_page_steps_follow_desktop_behavior() {
    let layout = compute_fluent_scrollbar_layout(400.0, 1200.0, -400.0, true, 1.0, false)
        .expect("expected layout");
    assert_eq!(
        hit_test_fluent_scrollbar(8.0, &layout),
        ScrollbarPart::UpButton
    );
    assert_eq!(
        hit_test_fluent_scrollbar(392.0, &layout),
        ScrollbarPart::DownButton
    );
    assert_eq!(
        hit_test_fluent_scrollbar(layout.thumb_top_px + 4.0, &layout),
        ScrollbarPart::Thumb
    );
    assert_eq!(
        hit_test_fluent_scrollbar(layout.track_top_px + 2.0, &layout),
        ScrollbarPart::TrackAbove
    );
    assert_eq!(
        hit_test_fluent_scrollbar(layout.thumb_top_px + layout.thumb_height_px + 10.0, &layout),
        ScrollbarPart::TrackBelow
    );

    // Arrow buttons step by 40px and clamp at bounds.
    assert_eq!(
        step_scroll_for_scrollbar_part(
            ScrollbarPart::UpButton,
            400.0,
            1200.0,
            400.0,
            None,
            &layout,
            false
        ),
        Some(360.0)
    );
    assert_eq!(
        step_scroll_for_scrollbar_part(
            ScrollbarPart::DownButton,
            400.0,
            1200.0,
            400.0,
            None,
            &layout,
            false
        ),
        Some(440.0)
    );

    // Track click steps by 87.5% of viewport (350px) and stops auto-repeating once thumb reaches cursor.
    let below_y = layout.thumb_top_px + layout.thumb_height_px + 20.0;
    assert_eq!(
        step_scroll_for_scrollbar_part(
            ScrollbarPart::TrackBelow,
            400.0,
            1200.0,
            400.0,
            Some(below_y),
            &layout,
            false
        ),
        Some(750.0)
    );
    assert_eq!(
        step_scroll_for_scrollbar_part(
            ScrollbarPart::TrackBelow,
            400.0,
            1200.0,
            400.0,
            Some(layout.thumb_top_px + 2.0),
            &layout,
            false
        ),
        None
    );

    // Shift+Click jumps thumb center directly to click coordinate.
    let mid_track_y = layout.track_top_px + layout.track_height_px * 0.5;
    let jumped = step_scroll_for_scrollbar_part(
        ScrollbarPart::TrackBelow,
        0.0,
        1200.0,
        400.0,
        Some(mid_track_y),
        &layout,
        true,
    )
    .expect("expected Shift+Click jump");
    assert!(
        (jumped - 600.0).abs() < 1.0,
        "expected midpoint jump ~600px, got {jumped}"
    );
}

#[test]
fn smooth_scroll_accumulates_100px_wheel_notches_without_overshoot_and_respects_reduce_motion_and_trackpad()
 {
    let mut smooth = SmoothScrollState::default();
    // One standard Windows wheel notch down (`lines_y = -3.0`) targets +100px smoothly.
    let target1 = smooth.apply_wheel_lines(-3.0, 0.0, 1000.0, false);
    assert!((target1 - 100.0).abs() < 0.05);
    assert!(smooth.active);

    // Rapid second notch mid-flight accumulates to +200px without losing the first notch.
    let (mid_pos, still_active) = smooth.step(1.0 / 120.0, 1000.0, false);
    assert!(still_active && mid_pos > 0.0 && mid_pos < 100.0);
    let target2 = smooth.apply_wheel_lines(-3.0, mid_pos, 1000.0, false);
    assert!((target2 - 200.0).abs() < 0.05);

    // Converges smoothly to 200px with zero overshoot (> 200.01).
    let mut cur = mid_pos;
    let mut settled = false;
    for _ in 0..60 {
        let (pos, active) = smooth.step(1.0 / 120.0, 1000.0, false);
        assert!(
            pos <= 200.05,
            "wheel smooth scroll must not overshoot: {pos}"
        );
        cur = pos;
        if !active {
            settled = true;
            break;
        }
    }
    assert!(settled && (cur - 200.0).abs() < 0.5);

    // Precision trackpad pixels apply directly and cancel any in-flight wheel spring.
    smooth.apply_wheel_lines(-3.0, cur, 1000.0, false);
    let direct = smooth.apply_precise_pixels(-24.5, cur, 1000.0);
    assert!((direct - 224.5).abs() < 0.05);
    assert!(!smooth.active);

    // With `reduce_motion = true`, wheel notch snaps immediately with `active == false`.
    let mut reduced = SmoothScrollState::default();
    let snapped = reduced.apply_wheel_lines(-3.0, 0.0, 1000.0, true);
    assert!((snapped - 100.0).abs() < 0.05);
    assert!(!reduced.active);
}

#[test]
fn internal_page_keyboard_scroll_maps_arrows_pages_space_home_and_end() {
    assert_eq!(
        keyboard_scroll_target_top("down", false, 100.0, 400.0, 1200.0),
        Some(140.0)
    );
    assert_eq!(
        keyboard_scroll_target_top("up", false, 100.0, 400.0, 1200.0),
        Some(60.0)
    );
    assert_eq!(
        keyboard_scroll_target_top("pagedown", false, 100.0, 400.0, 1200.0),
        Some(450.0)
    );
    assert_eq!(
        keyboard_scroll_target_top("space", false, 100.0, 400.0, 1200.0),
        Some(450.0)
    );
    assert_eq!(
        keyboard_scroll_target_top("pageup", false, 500.0, 400.0, 1200.0),
        Some(150.0)
    );
    assert_eq!(
        keyboard_scroll_target_top("space", true, 500.0, 400.0, 1200.0),
        Some(150.0)
    );
    assert_eq!(
        keyboard_scroll_target_top("home", false, 500.0, 400.0, 1200.0),
        Some(0.0)
    );
    assert_eq!(
        keyboard_scroll_target_top("end", false, 500.0, 400.0, 1200.0),
        Some(1200.0)
    );
    assert_eq!(
        keyboard_scroll_target_top("a", false, 500.0, 400.0, 1200.0),
        None
    );
}

#[test]
fn fluent_scrollbar_carets_span_full_9px_thumb_width_with_crisp_base() {
    let renderer = SvgRenderer::new(Arc::new(()));
    let target = SvgSize::ExactSize(size(DevicePixels(9), DevicePixels(9)));

    for (glyph, base_row) in [
        (IconGlyph::ScrollbarCaretUp, 7_usize),
        (IconGlyph::ScrollbarCaretDown, 1_usize),
    ] {
        let parsed = renderer
            .parse_svg(glyph.svg_bytes())
            .unwrap_or_else(|err| panic!("failed to parse {glyph:?}: {err}"));
        let frame_image = renderer
            .render_parsed(&parsed, target)
            .unwrap_or_else(|err| panic!("failed to render 9x9 {glyph:?}: {err}"));
        let bytes = frame_image
            .as_bytes(0)
            .unwrap_or_else(|| panic!("missing BGRA bytes for {glyph:?}"));
        let alpha_at = |x: usize, y: usize| -> u8 { bytes[(y * 9 + x) * 4 + 3] };

        // Top and bottom border rows (y = 0 and y = 8) stay completely clear so the flat
        // base lands cleanly on an integer pixel row without bleeding toward the thumb.
        for x in 0..9 {
            assert_eq!(
                alpha_at(x, 0),
                0,
                "expected row 0 col {x} of {glyph:?} to stay transparent"
            );
            assert_eq!(
                alpha_at(x, 8),
                0,
                "expected row 8 col {x} of {glyph:?} to stay transparent"
            );
        }

        // Base row spans all 9 columns (matching the 9px thumb width beneath/above it).
        for x in 0..9 {
            let a = alpha_at(x, base_row);
            assert!(
                a >= 64,
                "expected base row {base_row} col {x} of {glyph:?} to be visibly filled (>=64), got {a}"
            );
        }

        // Caret body spans 7 vertical rows (y = 1..=7) inside the 9x9 box, matching Chromium.
        let active_rows: Vec<usize> = (0..9)
            .filter(|&y| (0..9).any(|x| alpha_at(x, y) >= 32))
            .collect();
        assert_eq!(
            active_rows,
            vec![1, 2, 3, 4, 5, 6, 7],
            "expected 7 active rows 1..=7 for {glyph:?}, got {active_rows:?}"
        );
    }

    let palette = UiPalette::dark();
    let rest = resolve_fluent_scrollbar_visuals(
        palette,
        false,
        FluentScrollbarMotion {
            visibility: 1.0,
            expand: 1.0,
            thumb_hover: 0.0,
            thumb_press: 0.0,
            up_hover: 0.0,
            up_press: 0.0,
            down_hover: 0.0,
            down_press: 0.0,
        },
    );
    // Permanent mode has no left divider border, keeps browser-theme track tint, and matches
    // resting arrow colors 1:1 with resting thumb color without boundary dimming.
    assert!(!rest.track_has_border);
    assert_eq!(rest.up_arrow_color, rest.thumb_color);
    assert_eq!(rest.down_arrow_color, rest.thumb_color);
    assert_eq!(rest.up_arrow_size_px, 9.0);
    assert_eq!(rest.down_arrow_size_px, 9.0);

    let active = resolve_fluent_scrollbar_visuals(
        palette,
        true,
        FluentScrollbarMotion {
            visibility: 1.0,
            expand: 1.0,
            thumb_hover: 1.0,
            thumb_press: 0.0,
            up_hover: 1.0,
            up_press: 1.0,
            down_hover: 0.0,
            down_press: 0.5,
        },
    );
    assert!(active.track_has_border);
    assert_eq!(active.up_arrow_color, active.thumb_color);
    assert!((active.up_arrow_size_px - 8.0).abs() < 1e-4);
    assert!((active.down_arrow_size_px - 8.5).abs() < 1e-4);
}

#[test]
fn slider_math_maps_clamps_and_rounds_cleanly() {
    assert!((slider_ratio_for_value(40, 40, 240) - 0.0).abs() < 1e-5);
    assert!((slider_ratio_for_value(80, 40, 240) - 0.2).abs() < 1e-5);
    assert!((slider_ratio_for_value(140, 40, 240) - 0.5).abs() < 1e-5);
    assert!((slider_ratio_for_value(240, 40, 240) - 1.0).abs() < 1e-5);
    assert!((slider_ratio_for_value(100, 100, 100) - 0.0).abs() < 1e-5);

    assert_eq!(slider_value_for_local_x(-25.0, 200.0, 40, 240), 40);
    assert_eq!(slider_value_for_local_x(0.0, 200.0, 40, 240), 40);
    assert_eq!(slider_value_for_local_x(40.0, 200.0, 40, 240), 80);
    assert_eq!(slider_value_for_local_x(100.0, 200.0, 40, 240), 140);
    assert_eq!(slider_value_for_local_x(200.0, 200.0, 40, 240), 240);
    assert_eq!(slider_value_for_local_x(260.0, 200.0, 40, 240), 240);

    assert_eq!(
        format_slider_readout(66, 66, Some("пикс."), Some("Авто")),
        "Авто"
    );
    assert_eq!(
        format_slider_readout(67, 66, Some("пикс."), Some("Авто")),
        "67 пикс."
    );
    assert_eq!(format_slider_readout(240, 66, Some("px"), None), "240 px");

    assert_eq!(
        slider_value_for_local_x_stepped(0.0, 200.0, 34, 240, 10),
        34
    );
    assert_eq!(
        slider_value_for_local_x_stepped(200.0, 200.0, 34, 240, 10),
        240
    );
    assert_eq!(
        slider_value_for_local_x_stepped(100.0, 200.0, 40, 240, 10),
        140
    );
    assert_eq!(
        slider_value_for_local_x_stepped(104.0, 200.0, 40, 240, 10),
        140
    );
    assert_eq!(
        slider_value_for_local_x_stepped(106.0, 200.0, 40, 240, 10),
        150
    );
    assert_eq!(
        format_slider_readout_with_bounds(
            240,
            34,
            240,
            Some("пикс."),
            Some("Без текста"),
            Some("Не сжимать"),
        ),
        "Не сжимать"
    );
    assert_eq!(
        format_slider_readout_with_bounds(
            34,
            34,
            34,
            Some("пикс."),
            Some("Без текста"),
            Some("Не сжимать"),
        ),
        "Без текста"
    );
}

#[test]
fn horizontal_wheel_gesture_maps_both_vertical_wheel_and_trackpad_horizontal_swipe() {
    // Standard vertical mouse wheel down (`lines.y = -3.0`) scrolls tab strip right (`-3.0`).
    assert_eq!(
        resolve_horizontal_wheel_gesture(ScrollDelta::Lines(point(0.0, -3.0))),
        Some(HorizontalWheelGesture::Lines(-3.0))
    );
    // Horizontal tilt wheel (`lines.x = -2.0`) scrolls right (`-2.0`).
    assert_eq!(
        resolve_horizontal_wheel_gesture(ScrollDelta::Lines(point(-2.0, 0.0))),
        Some(HorizontalWheelGesture::Lines(-2.0))
    );
    // Precision trackpad horizontal swipe (`px.x = -24.0`, slight vertical drift `px.y = -3.0`)
    // prefers the dominant axis (`-24.0`).
    assert_eq!(
        resolve_horizontal_wheel_gesture(ScrollDelta::Pixels(point(px(-24.0), px(-3.0)))),
        Some(HorizontalWheelGesture::Pixels(-24.0))
    );
    assert_eq!(
        resolve_horizontal_wheel_gesture(ScrollDelta::Lines(point(0.0, 0.0))),
        None
    );
}

#[test]
fn tab_strip_overlay_ignores_subpixel_scroll_handle_noise_when_not_scrollable() {
    // Non-overflowing strip (`scrollable = false`) must never activate hitbox or paint a dark
    // right-edge fade gradient even if GPUI's scroll handle reports transient overflow.
    assert_eq!(
        resolve_tab_strip_overlay_scroll_bounds(false, 0.0, 0.0, 9.6),
        None
    );
    // Overflowing strip activates cleanly and respects live/target bounds.
    assert_eq!(
        resolve_tab_strip_overlay_scroll_bounds(true, 180.0, 240.0, 176.0),
        Some((180.0, 240.0))
    );
}

#[test]
fn disclosure_card_header_uses_concentric_inner_radii_and_transparent_resting_fill() {
    let palette = UiPalette::dark();
    assert_eq!(
        disclosure_header_corner_radii_px(false),
        (
            DISCLOSURE_CARD_HEADER_INNER_RADIUS_PX,
            DISCLOSURE_CARD_HEADER_INNER_RADIUS_PX,
            DISCLOSURE_CARD_HEADER_INNER_RADIUS_PX,
            DISCLOSURE_CARD_HEADER_INNER_RADIUS_PX,
        )
    );
    assert_eq!(
        disclosure_header_corner_radii_px(true),
        (
            DISCLOSURE_CARD_HEADER_INNER_RADIUS_PX,
            DISCLOSURE_CARD_HEADER_INNER_RADIUS_PX,
            0.0,
            0.0,
        )
    );
    assert_eq!(
        DISCLOSURE_CARD_OUTER_RADIUS_PX - 1.0,
        DISCLOSURE_CARD_HEADER_INNER_RADIUS_PX
    );

    // Resting collapsed card paints no opaque child fill over the 1px curved border.
    assert_eq!(disclosure_header_fill(palette, 0.0, 0.0, 0.0), None);
    // Hover, active (expanded), or press smoothly reveals the header tint.
    assert!(disclosure_header_fill(palette, 1.0, 0.0, 0.0).is_some());
    assert!(disclosure_header_fill(palette, 0.0, 1.0, 0.0).is_some());
    assert!(disclosure_header_fill(palette, 0.0, 0.0, 1.0).is_some());

    // Header bottom corners must stay flush (`0.0px`) whenever the visible body below is
    // `>= 9.0px` tall (no premature rounded pill inside an open card), and across the final
    // `9.0px -> 0.0px` must track `(9.0 - h)` so they never bleed outside the `1px` arc.
    assert_eq!(
        disclosure_header_corner_radii_for_body_height(0.0),
        (9.0, 9.0, 9.0, 9.0)
    );
    assert_eq!(
        disclosure_header_corner_radii_for_body_height(4.0),
        (9.0, 9.0, 5.0, 5.0)
    );
    assert_eq!(
        disclosure_header_corner_radii_for_body_height(9.0),
        (9.0, 9.0, 0.0, 0.0)
    );
    assert_eq!(
        disclosure_header_corner_radii_for_body_height(84.0),
        (9.0, 9.0, 0.0, 0.0)
    );

    let r = DISCLOSURE_CARD_HEADER_INNER_RADIUS_PX;
    for h in [0.0_f32, 1.0, 2.5, 4.5, 7.0, 8.5] {
        let dy = r - h;
        let wall_inset = r - (r * r - dy * dy).max(0.0).sqrt();
        let (_, _, br, bl) = disclosure_header_corner_radii_for_body_height(h);
        assert!(
            br >= wall_inset - 1e-4 && bl >= wall_inset - 1e-4,
            "header bottom radius {br} at h={h} must not poke outside outer arc inset {wall_inset}"
        );
        let (div_inset, div_opacity) = disclosure_divider_docking_metrics(h);
        assert!(
            div_inset >= wall_inset - 1e-4,
            "divider inset {div_inset} at h={h} must stay inside outer arc inset {wall_inset}"
        );
        if h == 0.0 {
            assert_eq!(div_opacity, 0.0);
        }
    }
    assert_eq!(disclosure_divider_docking_metrics(24.0), (0.0, 1.0));
}

#[test]
fn active_sidebar_nav_item_suppresses_click_press_and_hover_brightening() {
    let palette = UiPalette::dark();
    let t0 = Instant::now();
    let nav_motion = configure_sidebar_nav_motion(
        InteractiveMotion::new("settings-nav-shortcuts", |_| div()),
        true,
    );
    assert!(
        !nav_motion.is_pressable(),
        "sidebar section items are selection switches and must not flash press feedback"
    );

    let mut state = InteractiveMotionState::new(true, t0);
    // Pointer enters the already-selected sidebar item and settles hover=1.0.
    assert!(InteractiveMotion::handle_pointer_down(
        false,
        state.flags(),
        true,
    ));
    let mut now = t0;
    for _ in 0..16 {
        now += Duration::from_millis(16);
        let (f, _) = nav_motion.step_state(&mut state, now, false);
        assert_eq!(f.press, 0.0);
    }
    // Clicking the already-hovered selected sidebar item must not trigger press state or frames.
    assert!(!InteractiveMotion::handle_pointer_down(
        nav_motion.is_pressable(),
        state.flags(),
        true,
    ));
    let (clicked_frame, settled) =
        nav_motion.step_state(&mut state, now + Duration::from_millis(32), false);
    assert_eq!(clicked_frame.press, 0.0);
    assert!(
        settled,
        "clicking an already-selected sidebar item must stay settled"
    );

    let active_rest = resolve_sidebar_nav_item_visuals(
        &palette,
        MotionFrame {
            hover: 0.0,
            press: 0.0,
            active: 1.0,
        },
    );
    for hover_t in [0.0_f32, 0.25, 0.5, 0.75, 1.0] {
        for press_t in [0.0_f32, 0.5, 1.0] {
            let sample = resolve_sidebar_nav_item_visuals(
                &palette,
                MotionFrame {
                    hover: hover_t,
                    press: press_t,
                    active: 1.0,
                },
            );
            assert_eq!(
                sample, active_rest,
                "active sidebar item must stay invariant across hover={hover_t} press={press_t}"
            );
        }
    }

    // Inactive items still show subtle hover feedback when hovered.
    let idle_rest = resolve_sidebar_nav_item_visuals(
        &palette,
        MotionFrame {
            hover: 0.0,
            press: 0.0,
            active: 0.0,
        },
    );
    let idle_hovered = resolve_sidebar_nav_item_visuals(
        &palette,
        MotionFrame {
            hover: 1.0,
            press: 0.0,
            active: 0.0,
        },
    );
    assert_eq!(idle_rest.bg, None);
    assert_eq!(idle_hovered.bg, Some(palette.card_hover_bg));
}

#[test]
fn shortcut_chip_and_row_animate_recording_remove_slot_value_change_pulse_and_border() {
    let p = UiPalette::dark();
    let t0 = Instant::now();

    // 1. Mid-flight recording (`active = 0.5`) smoothly interpolates border and `×` width (`12px`).
    let mid = resolve_shortcut_chip_visuals(
        &p,
        false,
        true,
        MotionFrame {
            hover: 0.0,
            press: 0.0,
            active: 0.5,
        },
        0.0,
    );
    assert!(
        (mid.remove_width_px - 12.0).abs() < 0.5,
        "remove button width must interpolate smoothly at active=0.5, got {}",
        mid.remove_width_px
    );
    assert_ne!(mid.outer_border, p.control_border);
    assert_ne!(mid.outer_border, p.accent_border);

    // Dropdown-open chip (`keep_remove_when_active = true`) highlights border in accent while
    // keeping its `×` remove slot steady at full width so opening the menu never twitches width.
    let menu_vis = super::shortcut_editor::resolve_shortcut_chip_visuals_with_menu(
        &p,
        false,
        true,
        true,
        MotionFrame {
            hover: 0.0,
            press: 0.0,
            active: 1.0,
        },
        0.0,
    );
    assert_eq!(menu_vis.outer_border, p.accent_border);
    assert_eq!(menu_vis.remove_width_px, 24.0);
    assert_eq!(menu_vis.remove_opacity, 1.0);

    // 2. Initial mount of a chip produces zero pulse, whereas changing its shortcut (e.g. Reset
    //    `"Alt+T"` -> `"Ctrl+T"`) triggers a smooth accent confirmation pulse that settles to 0.
    let mut pulse_state = ChipValuePulseState::new();
    let l_custom = SharedString::from("Alt+T");
    let l_rec = SharedString::from("Press keys...");
    let l_default = SharedString::from("Ctrl+T");

    let (p0, s0) = pulse_state.step(&l_custom, false, t0, false);
    assert_eq!((p0, s0), (0.0, true));

    // Resetting or replacing directly (`"Alt+T"` -> `"Ctrl+T"`) pulses smoothly!
    let (p_change, s_change) =
        pulse_state.step(&l_default, false, t0 + Duration::from_secs(2), false);
    assert!(
        p_change > 0.5 && !s_change,
        "changing a shortcut value must trigger an animated confirmation pulse, got ({p_change}, {s_change})"
    );
    let pulsed_vis =
        resolve_shortcut_chip_visuals(&p, false, true, MotionFrame::default(), p_change);
    assert_ne!(pulsed_vis.outer_border, p.control_border);

    // Recording -> canceling with unchanged `"Ctrl+T"` must NOT false-pulse, whereas recording ->
    // capturing `"Alt+T"` settles cleanly.
    let mut now = t0 + Duration::from_secs(2);
    for _ in 0..24 {
        now += Duration::from_millis(16);
        let _ = pulse_state.step(&l_default, false, now, false);
    }
    let _ = pulse_state.step(&l_rec, true, now + Duration::from_secs(1), false);
    let (p_cancel, s_cancel) =
        pulse_state.step(&l_default, false, now + Duration::from_secs(2), false);
    assert_eq!(
        (p_cancel, s_cancel),
        (0.0, true),
        "canceling recording without changing the binding must not trigger a change pulse"
    );

    // 3. Row border springs smoothly between resting, recording, and conflict colors.
    let mut row_border = ShortcutRowBorderMotionState::new(false, false, t0);
    let (b_mid, b_settled) = row_border.step(&p, true, false, t0 + Duration::from_secs(1), false);
    assert!(
        !b_settled && b_mid != p.card_border && b_mid != p.accent_border,
        "row border must animate smoothly into recording state instead of snapping"
    );

    // 4. Newly appended chip mounted directly in recording mode (`"+" -> "Press keys..."`)
    //    must still trigger a confirmation pulse when it captures `"Ctrl+Shift+N"`.
    let mut append_pulse = ChipValuePulseState::new();
    let (ap0, as0) = append_pulse.step(&l_rec, true, t0, false);
    assert_eq!((ap0, as0), (0.0, true));
    let l_captured = SharedString::from("Ctrl+Shift+N");
    let (ap1, as1) = append_pulse.step(&l_captured, false, t0 + Duration::from_millis(600), false);
    assert!(
        ap1 > 0.5 && !as1,
        "capturing a shortcut into an append-recording chip must fire confirmation pulse, got ({ap1}, {as1})"
    );
}

#[test]
fn shortcut_row_reconciler_promotes_append_slot_in_place_and_closes_removed_slots_in_position() {
    let mut rec = ShortcutChipSlotReconciler::new();
    let b2 = vec!["ctrl+t".to_string(), "ctrl+n".to_string()];

    // Initial mount creates two settled slots without mount animation.
    rec.reconcile(&b2, false);
    assert_eq!(rec.slots().len(), 2);
    let u1 = rec.slots()[0].uid;
    let u2 = rec.slots()[1].uid;
    assert!(!rec.slots()[0].animate_on_mount && !rec.slots()[1].animate_on_mount);

    // Clicking `+` appends a single live AppendRecording slot (`animate_on_mount = true`).
    rec.reconcile(&b2, true);
    assert_eq!(rec.slots().len(), 3);
    let u_append = rec.slots()[2].uid;
    assert_eq!(rec.slots()[2].kind, ChipSlotKind::AppendRecording);
    assert!(rec.slots()[2].animate_on_mount && !rec.slots()[2].closing);

    // Capturing `Ctrl+Shift+N` MUST promote `u_append` IN PLACE (zero simultaneous closing
    // `"Press keys..."` chip next to `"Ctrl+Shift+N"`, which caused the row to jump!).
    let b3 = vec![
        "ctrl+t".to_string(),
        "ctrl+n".to_string(),
        "ctrl+shift+n".to_string(),
    ];
    rec.reconcile(&b3, false);
    assert_eq!(
        rec.slots().len(),
        3,
        "append capture must promote the append slot in place without leaving a 4th shrinking chip"
    );
    assert_eq!(rec.slots()[0].uid, u1);
    assert_eq!(rec.slots()[1].uid, u2);
    assert_eq!(rec.slots()[2].uid, u_append);
    assert_eq!(
        rec.slots()[2].kind,
        ChipSlotKind::Binding("ctrl+shift+n".to_string())
    );
    assert!(!rec.slots()[2].closing);

    // Removing the FIRST binding (`Ctrl+T`) marks `u1` closing AT INDEX 0 while `u2` and
    // `u_append` keep their exact UIDs without teleporting or morphing labels.
    let after_rem_first = vec!["ctrl+n".to_string(), "ctrl+shift+n".to_string()];
    rec.reconcile(&after_rem_first, false);
    assert_eq!(rec.slots().len(), 3);
    assert_eq!(rec.slots()[0].uid, u1);
    assert!(rec.slots()[0].closing);
    assert_eq!(rec.slots()[1].uid, u2);
    assert!(!rec.slots()[1].closing);
    assert_eq!(rec.slots()[2].uid, u_append);
    assert!(!rec.slots()[2].closing);

    // Once `u1`'s collapse finishes, pruning drops `u1` cleanly.
    rec.prune_settled_closed(&[u1]);
    rec.reconcile(&after_rem_first, false);
    assert_eq!(rec.slots().len(), 2);
    assert_eq!(rec.slots()[0].uid, u2);
    assert_eq!(rec.slots()[1].uid, u_append);

    // Replacing `ctrl+n` in place with `alt+n` preserves `u2` without spawning a ghost.
    let replaced = vec!["alt+n".to_string(), "ctrl+shift+n".to_string()];
    rec.reconcile(&replaced, false);
    assert_eq!(rec.slots().len(), 2);
    assert_eq!(rec.slots()[0].uid, u2);
    assert_eq!(
        rec.slots()[0].kind,
        ChipSlotKind::Binding("alt+n".to_string())
    );
    assert!(!rec.slots()[0].closing);

    // Removing down to empty (`[]`) morphs the surviving first slot in place to `Empty` while
    // closing the extra slot.
    rec.reconcile(&[], false);
    assert_eq!(rec.slots()[0].uid, u2);
    assert_eq!(rec.slots()[0].kind, ChipSlotKind::Empty);
    assert!(!rec.slots()[0].closing);
    assert_eq!(rec.slots()[1].uid, u_append);
    assert!(rec.slots()[1].closing);
}

#[test]
fn chip_width_spring_holds_previous_width_on_change_frame_and_springs_smoothly_to_new_target() {
    let t0 = Instant::now();
    let mut ws = ChipWidthSpringState::new();
    let l_rec = SharedString::from("Press keys...");
    let l_combo = SharedString::from("Ctrl+Shift+N");

    // Initial mount renders at natural auto width (`None`, settled) while `prepaint` measures 70px.
    assert_eq!(ws.step(&l_rec, true, false, None, t0, false), (None, true));
    let prev_outer = shortcut_chip_target_outer_width(70.0, true, false); // 92.0px
    let target_outer = shortcut_chip_target_outer_width(73.0, false, true); // 116.0px
    assert_eq!(prev_outer, 92.0);
    assert_eq!(target_outer, 116.0);

    // On Frame 0 of capturing `"Ctrl+Shift+N"`, `measured_label_w` in the cell is still 70.0px
    // from `"Press keys..."` until `prepaint` runs; the chip MUST hold 92.0px (`!settled`) so
    // it never flashes 116.0px prematurely.
    let t_capture = t0 + Duration::from_millis(500);
    let (w_f0, s_f0) = ws.step(&l_combo, false, true, Some(70.0), t_capture, false);
    assert_eq!(w_f0, Some(prev_outer));
    assert!(!s_f0);

    // Frame 1 (`+16ms`) receives `prepaint`'s new 73.0px measurement and steps smoothly
    // between 92.0px and 116.0px!
    let (w_f1, s_f1) = ws.step(
        &l_combo,
        false,
        true,
        Some(73.0),
        t_capture + Duration::from_millis(16),
        false,
    );
    let w1 = w_f1.expect("chip width must stay spring-controlled while mid-flight");
    assert!(
        w1 > prev_outer + 0.5 && w1 < target_outer - 1.0 && !s_f1,
        "Frame 1 must interpolate smoothly between {prev_outer} and {target_outer}, got {w1}"
    );

    // Stepping forward ~260ms settles cleanly back to auto-width (`None`, `true`).
    let mut now = t_capture + Duration::from_millis(16);
    let mut last = (w_f1, s_f1);
    for _ in 0..20 {
        now += Duration::from_millis(16);
        last = ws.step(&l_combo, false, true, Some(73.0), now, false);
    }
    assert_eq!(last, (None, true));
}

#[test]
fn large_button_size_matches_select_trigger_height_radius_and_typography() {
    let lg = button_size_metrics(ButtonSize::Lg);
    assert_eq!(lg.fixed_height_px, Some(SELECT_TRIGGER_HEIGHT_PX));
    assert_eq!(lg.radius_px, 7.0);
    assert_eq!(lg.text_px, 14.0);
    assert_eq!(lg.line_height_px, 20.0);
    assert_eq!(lg.icon_px, 15.0);
}

fn make_test_mouse_click(
    down_btn: gpui::MouseButton,
    up_btn: gpui::MouseButton,
    modifiers: gpui::Modifiers,
) -> gpui::ClickEvent {
    gpui::ClickEvent::Mouse(gpui::MouseClickEvent {
        down: gpui::MouseDownEvent {
            button: down_btn,
            position: point(px(12.0), px(8.0)),
            modifiers,
            click_count: 1,
            first_mouse: false,
        },
        up: gpui::MouseUpEvent {
            button: up_btn,
            position: point(px(12.0), px(8.0)),
            modifiers,
            click_count: 1,
        },
    })
}

#[test]
fn link_click_disposition_maps_primary_and_middle_clicks_and_rejects_non_middle_aux() {
    use gpui::{Bounds, ClickEvent, KeyboardButton, KeyboardClickEvent, Modifiers, MouseButton};
    use vetra_core::LinkClickGesture;

    let plain = Modifiers::default();
    let ctrl = Modifiers {
        control: true,
        ..plain
    };
    let cmd = Modifiers {
        platform: true,
        ..plain
    };
    let shift = Modifiers {
        shift: true,
        ..plain
    };
    let ctrl_shift = Modifiers {
        control: true,
        shift: true,
        ..plain
    };
    let cmd_shift = Modifiers {
        platform: true,
        shift: true,
        ..plain
    };

    let primary = |mods| {
        LinkClickDisposition::from_primary_click(&make_test_mouse_click(
            MouseButton::Left,
            MouseButton::Left,
            mods,
        ))
    };
    let aux = |down, up, mods| {
        LinkClickDisposition::from_aux_click(&make_test_mouse_click(down, up, mods))
    };

    assert_eq!(primary(plain), LinkClickDisposition::Default);
    assert_eq!(
        LinkClickDisposition::from_primary_click(&ClickEvent::Keyboard(KeyboardClickEvent {
            button: KeyboardButton::Enter,
            bounds: Bounds::default(),
        })),
        LinkClickDisposition::Default
    );
    assert_eq!(
        primary(ctrl),
        LinkClickDisposition::Gesture(LinkClickGesture::CtrlClick)
    );
    assert_eq!(
        primary(cmd),
        LinkClickDisposition::Gesture(LinkClickGesture::CtrlClick)
    );
    assert_eq!(
        primary(ctrl_shift),
        LinkClickDisposition::Gesture(LinkClickGesture::CtrlShiftClick)
    );
    assert_eq!(
        primary(cmd_shift),
        LinkClickDisposition::Gesture(LinkClickGesture::CtrlShiftClick)
    );
    assert_eq!(
        primary(shift),
        LinkClickDisposition::Gesture(LinkClickGesture::ShiftClick)
    );

    // Middle-click -> MiddleClick; Shift + Middle-click -> ShiftMiddleClick.
    assert_eq!(
        aux(MouseButton::Middle, MouseButton::Middle, plain),
        Some(LinkClickDisposition::Gesture(LinkClickGesture::MiddleClick))
    );
    assert_eq!(
        aux(MouseButton::Middle, MouseButton::Middle, shift),
        Some(LinkClickDisposition::Gesture(
            LinkClickGesture::ShiftMiddleClick
        ))
    );

    // Right-click or mismatched down/up buttons must be ignored.
    assert_eq!(aux(MouseButton::Right, MouseButton::Right, plain), None);
    assert_eq!(aux(MouseButton::Middle, MouseButton::Right, plain), None);
}

#[test]
fn link_click_disposition_resolves_default_custom_and_unbound_bindings() {
    let defaults = vetra_core::LinkClickBindings::default();
    assert_eq!(
        LinkClickDisposition::Default.resolve_link_click(&defaults, None),
        super::ResolvedLinkClick::Default
    );
    assert_eq!(
        LinkClickDisposition::Gesture(vetra_core::LinkClickGesture::ShiftClick)
            .resolve_link_click(&defaults, None),
        super::ResolvedLinkClick::Open(vetra_engine::OpenTabDisposition::NewWindow)
    );

    let mut vivaldi = defaults.clone();
    vivaldi.set_action(
        vetra_core::LinkClickGesture::ShiftClick,
        Some(vetra_core::LinkOpenAction::ForegroundTab),
    );
    vivaldi.set_action(
        vetra_core::LinkClickGesture::CtrlShiftClick,
        Some(vetra_core::LinkOpenAction::NewWindow),
    );
    assert_eq!(
        LinkClickDisposition::Gesture(vetra_core::LinkClickGesture::ShiftClick)
            .resolve_link_click(&vivaldi, None),
        super::ResolvedLinkClick::Open(vetra_engine::OpenTabDisposition::ForegroundTab)
    );
    assert_eq!(
        LinkClickDisposition::Gesture(vetra_core::LinkClickGesture::CtrlShiftClick)
            .resolve_link_click(&vivaldi, None),
        super::ResolvedLinkClick::Open(vetra_engine::OpenTabDisposition::NewWindow)
    );

    // Unbinding a modified gesture must resolve to `ResolvedLinkClick::Ignored` (never falling
    // back to same-tab `Default` navigation on internal pages).
    let mut unbound = vetra_core::LinkClickBindings::default();
    assert!(unbound.remove_gesture_at(vetra_core::LinkOpenAction::NewWindow, 0));
    assert_eq!(
        LinkClickDisposition::Default.resolve_link_click(&unbound, None),
        super::ResolvedLinkClick::Default
    );
    assert_eq!(
        LinkClickDisposition::Gesture(vetra_core::LinkClickGesture::MiddleClick)
            .resolve_link_click(&unbound, None),
        super::ResolvedLinkClick::Open(vetra_engine::OpenTabDisposition::BackgroundTab)
    );
    assert_eq!(
        LinkClickDisposition::Gesture(vetra_core::LinkClickGesture::ShiftClick)
            .resolve_link_click(&unbound, None),
        super::ResolvedLinkClick::Ignored
    );
}

#[gpui::test]
fn sync_window_hover_state_keeps_cursor_during_external_file_drag(cx: &mut gpui::TestAppContext) {
    struct HoverSyncTestView;

    impl gpui::Render for HoverSyncTestView {
        fn render(
            &mut self,
            window: &mut gpui::Window,
            cx: &mut gpui::Context<Self>,
        ) -> impl gpui::IntoElement {
            sync_window_hover_state(window, cx);
            gpui::div()
        }
    }

    let window = cx.add_window(|_window, _cx| HoverSyncTestView);
    let drag_pos = gpui::point(gpui::px(140.0), gpui::px(22.0));
    let off = gpui::point(
        gpui::px(OFF_WINDOW_CURSOR_COORD),
        gpui::px(OFF_WINDOW_CURSOR_COORD),
    );

    window
        .update(cx, |_, window, cx| {
            window.dispatch_event(
                gpui::PlatformInput::FileDrop(gpui::FileDropEvent::Entered {
                    position: drag_pos,
                    paths: gpui::ExternalPaths(vec![std::path::PathBuf::from("demo.mhtml")].into()),
                }),
                cx,
            );
        })
        .expect("dispatch entered");
    cx.run_until_parked();

    window
        .update(cx, |_, window, cx| {
            assert!(cx.has_active_drag());
            assert_eq!(window.mouse_position(), drag_pos);
        })
        .expect("window update");

    window
        .update(cx, |_, window, cx| {
            window.dispatch_event(
                gpui::PlatformInput::FileDrop(gpui::FileDropEvent::Exited),
                cx,
            );
        })
        .expect("dispatch exited");
    cx.run_until_parked();

    window
        .update(cx, |_, window, cx| {
            assert!(!cx.has_active_drag());
            assert_eq!(window.mouse_position(), off);
        })
        .expect("window update");
}
