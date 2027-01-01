use super::super::*;

#[test]
fn modal_scrim_geometry_insets_uniformly_inside_frameless_win11_border_and_rounds_all_corners() {
    use crate::fullscreen_anim::PhysicalRect;
    use crate::platform::compute_modal_scrim_geometry;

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
    use crate::fullscreen_anim::PhysicalRect;
    use crate::platform::compute_modal_scrim_geometry;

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
    use crate::platform::fill_rounded_scrim_premultiplied_bgra;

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
    use super::super::compute_customize_scrim_geometry;
    use crate::fullscreen_anim::PhysicalRect;
    use crate::platform::compute_modal_scrim_geometry;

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
    let cust_windowed = compute_customize_scrim_geometry(full_windowed, 178, None);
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

    // With a bottom chrome area starting at y=840, scrim stops above it with square bottom corners.
    let cust_with_bottom = compute_customize_scrim_geometry(full_windowed, 178, Some(840));
    assert_eq!(
        cust_with_bottom.rect,
        PhysicalRect {
            left: 101,
            top: 178,
            width: 998,
            height: 662,
        }
    );
    assert_eq!(cust_with_bottom.top_radius_px, 0.0);
    assert_eq!(cust_with_bottom.bottom_radius_px, 0.0);

    let full_max = compute_modal_scrim_geometry(client, Some(ext), 1.0, false, true, false);
    let cust_max = compute_customize_scrim_geometry(full_max, 178, None);
    assert_eq!(cust_max.top_radius_px, 0.0);
    assert_eq!(cust_max.bottom_radius_px, 0.0);
}

#[test]
fn local_utc_offset_minutes_is_bounded_and_consistent_with_civil_datetime() {
    use super::super::{current_unix_ms, local_utc_offset_minutes_for_unix_ms};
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
    use super::super::{
        DimmingScrimInput, MODAL_SCRIM_ALPHA, ModalScrimGeometry, destroy_dimming_scrim_hwnd,
        ensure_dimming_scrim_hwnd, present_dimming_scrim_hwnd_with_factor,
        set_dimming_scrim_opacity_factor,
    };
    use crate::fullscreen_anim::PhysicalRect;
    use crate::platform::set_dimming_scrim_passthrough;
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, WS_EX_TRANSPARENT,
    };

    let scrim = ensure_dimming_scrim_hwnd(0, 0, DimmingScrimInput::Block);
    assert_ne!(scrim, 0);

    let ex_before = unsafe { GetWindowLongPtrW(scrim as HWND, GWL_EXSTYLE) };
    assert_eq!(
        ex_before & vetra_core::num::u32_to_isize(WS_EX_TRANSPARENT),
        0
    );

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
    assert_ne!(
        ex_after & vetra_core::num::u32_to_isize(WS_EX_TRANSPARENT),
        0
    );

    destroy_dimming_scrim_hwnd(scrim);
}

#[cfg(target_os = "windows")]
#[test]
fn dimming_scrim_click_activates_and_focuses_unfocused_owner_window() {
    use super::super::{DimmingScrimInput, destroy_dimming_scrim_hwnd, ensure_dimming_scrim_hwnd};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetActiveWindow, GetFocus, SetActiveWindow, SetFocus,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, SendMessageW, WM_LBUTTONDOWN, WM_MOUSEACTIVATE,
        WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
    };

    let class_static: Vec<u16> = "STATIC\0".encode_utf16().collect();
    unsafe {
        let other = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_static.as_ptr(),
            std::ptr::null(),
            WS_POPUP | WS_VISIBLE,
            -30_500,
            -30_500,
            80,
            60,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        let owner = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_static.as_ptr(),
            std::ptr::null(),
            WS_POPUP | WS_VISIBLE,
            -30_400,
            -30_500,
            120,
            90,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        assert!(!other.is_null() && !owner.is_null());

        let _ = SetActiveWindow(other);
        let _ = SetFocus(other);
        assert_eq!(GetActiveWindow(), other);

        let scrim = ensure_dimming_scrim_hwnd(0, owner as usize, DimmingScrimInput::Block);
        assert_ne!(scrim, 0);

        let _ = SendMessageW(scrim as HWND, WM_MOUSEACTIVATE, owner as usize, 0x0201_0001);
        let _ = SendMessageW(scrim as HWND, WM_LBUTTONDOWN, 1, 0);

        let active_after = GetActiveWindow();
        let focus_after = GetFocus();

        destroy_dimming_scrim_hwnd(scrim);
        let _ = DestroyWindow(owner);
        let _ = DestroyWindow(other);

        assert_eq!(
            active_after, owner,
            "clicking dimming scrim must activate its unfocused owner window"
        );
        assert_eq!(
            focus_after, owner,
            "clicking dimming scrim must transfer keyboard focus to its owner window"
        );
    }
}

#[cfg(target_os = "windows")]
unsafe fn is_hwnd_below_in_z_order(
    upper: windows_sys::Win32::Foundation::HWND,
    lower: windows_sys::Win32::Foundation::HWND,
) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GW_HWNDNEXT, GetWindow};

    unsafe {
        let mut cur = GetWindow(upper, GW_HWNDNEXT);
        while !cur.is_null() {
            if cur == lower {
                return true;
            }
            cur = GetWindow(cur, GW_HWNDNEXT);
        }
        false
    }
}

#[cfg(target_os = "windows")]
unsafe fn create_offscreen_customize_scrim_fixture() -> (
    windows_sys::Win32::Foundation::HWND,
    windows_sys::Win32::Foundation::HWND,
    usize,
) {
    use super::super::{
        CUSTOMIZE_SCRIM_ALPHA, DimmingScrimInput, ModalScrimGeometry,
        configure_owned_floating_panel_hwnd, ensure_dimming_scrim_hwnd, present_dimming_scrim_hwnd,
    };
    use crate::fullscreen_anim::PhysicalRect;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
    };

    let class_static: Vec<u16> = "STATIC\0".encode_utf16().collect();
    unsafe {
        let owner = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_static.as_ptr(),
            std::ptr::null(),
            WS_POPUP | WS_VISIBLE,
            -30_500,
            -30_500,
            200,
            160,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        let overlay = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_static.as_ptr(),
            std::ptr::null(),
            WS_POPUP,
            -30_500,
            -30_500,
            120,
            80,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        assert!(!owner.is_null() && !overlay.is_null());

        let scrim = ensure_dimming_scrim_hwnd(0, owner as usize, DimmingScrimInput::Block);
        configure_owned_floating_panel_hwnd(
            overlay as usize,
            owner as usize,
            -30_500,
            -30_500,
            120.0,
            80.0,
            1.0,
            false,
        );
        let initial_geom = ModalScrimGeometry {
            rect: PhysicalRect {
                left: -30_500,
                top: -30_500,
                width: 200,
                height: 140,
            },
            top_radius_px: 0.0,
            bottom_radius_px: 7.0,
        };
        present_dimming_scrim_hwnd(scrim, initial_geom, CUSTOMIZE_SCRIM_ALPHA, false);
        (owner, overlay, scrim)
    }
}

#[cfg(target_os = "windows")]
#[test]
fn presenting_dimming_scrim_never_rises_above_customize_overlay_popup_in_z_order() {
    use super::super::destroy_dimming_scrim_hwnd;
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow;

    unsafe {
        let (owner, overlay, scrim) = create_offscreen_customize_scrim_fixture();
        let found_scrim_below_overlay = is_hwnd_below_in_z_order(overlay, scrim as HWND);

        destroy_dimming_scrim_hwnd(scrim);
        let _ = DestroyWindow(overlay);
        let _ = DestroyWindow(owner);

        assert!(
            found_scrim_below_overlay,
            "dimming scrim rose above customize overlay popup in Win32 Z-order"
        );
    }
}

#[cfg(target_os = "windows")]
#[test]
fn staged_customize_overlay_flush_moves_resizes_and_preserves_z_order() {
    use super::super::{
        CUSTOMIZE_SCRIM_ALPHA, ModalScrimGeometry, StagedCustomizeOverlaySync,
        destroy_dimming_scrim_hwnd, flush_staged_customize_overlay_syncs,
        stage_customize_overlay_sync,
    };
    use crate::fullscreen_anim::PhysicalRect;
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyWindow, GetWindowRect};

    unsafe {
        let (owner, overlay, scrim) = create_offscreen_customize_scrim_fixture();
        let resized_scrim_geom = ModalScrimGeometry {
            rect: PhysicalRect {
                left: -30_320,
                top: -30_360,
                width: 160,
                height: 110,
            },
            top_radius_px: 0.0,
            bottom_radius_px: 7.0,
        };
        stage_customize_overlay_sync(StagedCustomizeOverlaySync {
            owner_hwnd_raw: owner as usize,
            bar_hwnd_raw: overlay as usize,
            bar_rect_px: Some((-30_312, -30_344, 144, 72)),
            scrim_hwnd_raw: scrim,
            scrim_update: Some((resized_scrim_geom, CUSTOMIZE_SCRIM_ALPHA, 255)),
            background_test: false,
        });
        flush_staged_customize_overlay_syncs();

        let mut overlay_rc: RECT = std::mem::zeroed();
        let mut scrim_rc: RECT = std::mem::zeroed();
        let _ = GetWindowRect(overlay, &raw mut overlay_rc);
        let _ = GetWindowRect(scrim as HWND, &raw mut scrim_rc);
        let found_scrim_below = is_hwnd_below_in_z_order(overlay, scrim as HWND);

        destroy_dimming_scrim_hwnd(scrim);
        let _ = DestroyWindow(overlay);
        let _ = DestroyWindow(owner);

        assert_eq!(
            (
                overlay_rc.left,
                overlay_rc.top,
                overlay_rc.right - overlay_rc.left,
                overlay_rc.bottom - overlay_rc.top,
            ),
            (-30_312, -30_344, 144, 72)
        );
        assert_eq!(
            (
                scrim_rc.left,
                scrim_rc.top,
                scrim_rc.right - scrim_rc.left,
                scrim_rc.bottom - scrim_rc.top,
            ),
            (-30_320, -30_360, 160, 110)
        );
        assert!(found_scrim_below);
    }
}

#[cfg(target_os = "windows")]
#[derive(Clone, Copy, Default)]
struct ModalResizeSimState {
    overlay: usize,
    scrim: usize,
    sampled_overlay_during_drag: (i32, i32, i32, i32),
    sampled_scrim_during_drag: (i32, i32, i32, i32),
    scrim_below_during_drag: bool,
}

#[cfg(target_os = "windows")]
std::thread_local! {
    static MODAL_RESIZE_SIM: std::cell::Cell<ModalResizeSimState> =
        const { std::cell::Cell::new(ModalResizeSimState {
            overlay: 0,
            scrim: 0,
            sampled_overlay_during_drag: (0, 0, 0, 0),
            sampled_scrim_during_drag: (0, 0, 0, 0),
            scrim_below_during_drag: false,
        }) };
}

#[cfg(target_os = "windows")]
unsafe fn stage_modal_resize_sim_overlay(
    hwnd: windows_sys::Win32::Foundation::HWND,
    st: ModalResizeSimState,
) {
    use super::super::{
        CUSTOMIZE_SCRIM_ALPHA, ModalScrimGeometry, StagedCustomizeOverlaySync,
        stage_customize_overlay_sync,
    };
    use crate::fullscreen_anim::PhysicalRect;
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;

    if st.overlay == 0 || st.scrim == 0 {
        return;
    }
    let mut client_rc: RECT = unsafe { std::mem::zeroed() };
    let mut origin = POINT { x: 0, y: 0 };
    if unsafe {
        GetClientRect(hwnd, &raw mut client_rc) != 0 && ClientToScreen(hwnd, &raw mut origin) != 0
    } {
        let cw = (client_rc.right - client_rc.left).max(1);
        let ch = (client_rc.bottom - client_rc.top).max(1);
        let bar_x = origin.x + (cw - 120) / 2;
        let bar_y = origin.y + (ch - 80) / 2;
        let scrim_geom = ModalScrimGeometry {
            rect: PhysicalRect {
                left: origin.x,
                top: origin.y,
                width: cw,
                height: ch,
            },
            top_radius_px: 0.0,
            bottom_radius_px: 0.0,
        };
        stage_customize_overlay_sync(StagedCustomizeOverlaySync {
            owner_hwnd_raw: hwnd as usize,
            bar_hwnd_raw: st.overlay,
            bar_rect_px: Some((bar_x, bar_y, 120, 80)),
            scrim_hwnd_raw: st.scrim,
            scrim_update: Some((scrim_geom, CUSTOMIZE_SCRIM_ALPHA, 255)),
            background_test: false,
        });
    }
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn modal_resize_inner_wndproc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> windows_sys::Win32::Foundation::LRESULT {
    use std::cell::Cell;
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DefWindowProcW, GetWindowRect, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, WM_MOVE,
        WM_NCLBUTTONDOWN, WM_SIZE,
    };

    match msg {
        WM_MOVE | WM_SIZE => {
            let st = MODAL_RESIZE_SIM.with(Cell::get);
            unsafe { stage_modal_resize_sim_overlay(hwnd, st) };
            0
        }
        WM_NCLBUTTONDOWN => {
            unsafe {
                let _ = SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    -30_180,
                    -30_240,
                    320,
                    220,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            MODAL_RESIZE_SIM.with(|cell| {
                let mut st = cell.get();
                let mut ov_rc: RECT = unsafe { std::mem::zeroed() };
                let mut sc_rc: RECT = unsafe { std::mem::zeroed() };
                unsafe {
                    let _ = GetWindowRect(st.overlay as HWND, &raw mut ov_rc);
                    let _ = GetWindowRect(st.scrim as HWND, &raw mut sc_rc);
                    st.sampled_overlay_during_drag = (
                        ov_rc.left,
                        ov_rc.top,
                        ov_rc.right - ov_rc.left,
                        ov_rc.bottom - ov_rc.top,
                    );
                    st.sampled_scrim_during_drag = (
                        sc_rc.left,
                        sc_rc.top,
                        sc_rc.right - sc_rc.left,
                        sc_rc.bottom - sc_rc.top,
                    );
                    st.scrim_below_during_drag =
                        is_hwnd_below_in_z_order(st.overlay as HWND, st.scrim as HWND);
                }
                cell.set(st);
            });
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

#[cfg(target_os = "windows")]
unsafe fn create_modal_resize_sim_fixture() -> (
    windows_sys::Win32::Foundation::HWND,
    windows_sys::Win32::Foundation::HWND,
    usize,
) {
    use super::super::{
        CUSTOMIZE_SCRIM_ALPHA, DimmingScrimInput, ModalScrimGeometry,
        configure_owned_floating_panel_hwnd, ensure_dimming_scrim_hwnd,
        ensure_window_controls_diag_hook, present_dimming_scrim_hwnd,
    };
    use crate::fullscreen_anim::PhysicalRect;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, RegisterClassExW, WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
    };

    let host_class: Vec<u16> = "VetraModalResizeSimHost\0".encode_utf16().collect();
    let static_class: Vec<u16> = "STATIC\0".encode_utf16().collect();
    unsafe {
        let wc = WNDCLASSEXW {
            cbSize: vetra_core::num::usize_to_u32(std::mem::size_of::<WNDCLASSEXW>()),
            lpfnWndProc: Some(modal_resize_inner_wndproc),
            lpszClassName: host_class.as_ptr(),
            ..std::mem::zeroed()
        };
        let _ = RegisterClassExW(&raw const wc);

        let owner = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            host_class.as_ptr(),
            std::ptr::null(),
            WS_POPUP | WS_VISIBLE,
            -30_500,
            -30_500,
            400,
            280,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        let overlay = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            static_class.as_ptr(),
            std::ptr::null(),
            WS_POPUP,
            -30_500,
            -30_500,
            120,
            80,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        assert!(!owner.is_null() && !overlay.is_null());
        ensure_window_controls_diag_hook(owner as usize);

        let scrim = ensure_dimming_scrim_hwnd(0, owner as usize, DimmingScrimInput::Block);
        configure_owned_floating_panel_hwnd(
            overlay as usize,
            owner as usize,
            -30_360,
            -30_400,
            120.0,
            80.0,
            1.0,
            false,
        );
        present_dimming_scrim_hwnd(
            scrim,
            ModalScrimGeometry {
                rect: PhysicalRect {
                    left: -30_500,
                    top: -30_500,
                    width: 400,
                    height: 280,
                },
                top_radius_px: 0.0,
                bottom_radius_px: 0.0,
            },
            CUSTOMIZE_SCRIM_ALPHA,
            false,
        );
        (owner, overlay, scrim)
    }
}

#[cfg(target_os = "windows")]
#[test]
fn modal_resize_inside_nc_lbuttondown_flushes_staged_customize_overlay_immediately() {
    use super::super::destroy_dimming_scrim_hwnd;
    use std::cell::Cell;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DestroyWindow, SendMessageW, WM_NCLBUTTONDOWN,
    };

    unsafe {
        let (owner, overlay, scrim) = create_modal_resize_sim_fixture();
        MODAL_RESIZE_SIM.with(|cell| {
            cell.set(ModalResizeSimState {
                overlay: overlay as usize,
                scrim,
                ..ModalResizeSimState::default()
            });
        });

        // HTLEFT = 10: triggers simulated live border-drag resize inside WM_NCLBUTTONDOWN.
        let _ = SendMessageW(owner, WM_NCLBUTTONDOWN, 10, 0);
        let result = MODAL_RESIZE_SIM.with(Cell::get);
        MODAL_RESIZE_SIM.with(|cell| cell.set(ModalResizeSimState::default()));

        destroy_dimming_scrim_hwnd(scrim);
        let _ = DestroyWindow(overlay);
        let _ = DestroyWindow(owner);

        assert_eq!(
            result.sampled_overlay_during_drag,
            (-30_080, -30_170, 120, 80),
            "customize palette did not move synchronously during modal WM_NCLBUTTONDOWN border resize"
        );
        assert_eq!(
            result.sampled_scrim_during_drag,
            (-30_180, -30_240, 320, 220),
            "dimming scrim did not move/resize synchronously during modal WM_NCLBUTTONDOWN border resize"
        );
        assert!(
            result.scrim_below_during_drag,
            "dimming scrim rose above customize palette during modal WM_NCLBUTTONDOWN border resize"
        );
    }
}

#[cfg(target_os = "windows")]
#[test]
fn clicking_submenu_owned_by_noactivate_menu_preserves_active_main_window() {
    use crate::platform::ensure_noactivate_popup_hwnd;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, SetActiveWindow};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, SendMessageW, WM_LBUTTONDOWN, WM_LBUTTONUP,
        WS_EX_TOOLWINDOW, WS_OVERLAPPEDWINDOW, WS_POPUP, WS_VISIBLE,
    };

    let class_static: Vec<u16> = "STATIC\0".encode_utf16().collect();
    unsafe {
        let main_win = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_static.as_ptr(),
            std::ptr::null(),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            -30_600,
            -30_600,
            240,
            180,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        let parent_menu = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_static.as_ptr(),
            std::ptr::null(),
            WS_POPUP | WS_VISIBLE,
            -30_550,
            -30_550,
            120,
            120,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        ensure_noactivate_popup_hwnd(parent_menu);
        let submenu = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_static.as_ptr(),
            std::ptr::null(),
            WS_POPUP | WS_VISIBLE,
            -30_430,
            -30_550,
            120,
            100,
            parent_menu,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        ensure_noactivate_popup_hwnd(submenu);

        let _ = SetActiveWindow(main_win);
        assert_eq!(GetActiveWindow(), main_win);

        let _ = SendMessageW(submenu, WM_LBUTTONDOWN, 1, 0x000A_000A);
        let active_during_down = GetActiveWindow();
        let _ = SendMessageW(submenu, WM_LBUTTONUP, 0, 0x000A_000A);
        let active_after_up = GetActiveWindow();

        let _ = DestroyWindow(submenu);
        let _ = DestroyWindow(parent_menu);
        let _ = DestroyWindow(main_win);

        assert_eq!(
            active_during_down, main_win,
            "clicking submenu owned by noactivate menu must never deactivate main browser window"
        );
        assert_eq!(active_after_up, main_win);
    }
}

#[test]
fn alt_only_modifier_matches_only_bare_alt() {
    use super::super::tabs::is_alt_only_modifier;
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
    use super::super::hub::{RecentlyClosedEntry, RecentlyClosedStack};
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
    use super::super::{DEFAULT_IDLE_UNLOAD_SWEEP_INTERVAL, resolve_effective_unload_policy};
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
    use super::super::hub::plan_startup_window_order;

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
    use super::super::hub::plan_startup_insert_after;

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
    use super::super::{
        APP_NAME, BrowserWindowOptionsSpec, ResolvedInitialWindow, browser_window_options,
        popup_overlay_window_options,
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
    use super::super::hub::SettingsPersistence;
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
    use super::super::CustomizeParentGeometryKey;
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
    use super::super::drag::CustomizeToolbarSnapshot;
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
fn pump_frame_pacing_boosts_during_active_animations_and_relaxes_when_idle() {
    use super::super::hub::{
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
    use super::super::hub::PERIODIC_SESSION_STAGE_INTERVAL;
    use super::super::should_stage_periodic_session_snapshot;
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
    use super::super::hub::push_unique_paint_target;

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
    use super::super::tabs::spawn_child_tab_in_state;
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
    use super::super::format_anonymous_window_title;
    use super::super::hub::RecentlyClosedStack;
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
fn reload_button_ctrl_click_triggers_ignore_cache_and_engine_reload() {
    use super::super::should_reload_button_click_ignore_cache;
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
fn toolbar_context_menu_and_popover_heights_scale_with_widget_options() {
    use super::super::{
        MenuButtonIconConfig, ToolbarContextMenuKind, ToolbarWidgetSettingsState,
        toolbar_context_menu_height, toolbar_widget_popover_height,
    };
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
        let style = vetra_core::num::isize_to_u32_low(GetWindowLongPtrW(modal, GWL_STYLE));
        assert_ne!(style & WS_POPUP, 0);
        assert_eq!(style & (WS_CAPTION | WS_THICKFRAME | WS_BORDER), 0);

        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        assert_ne!(GetWindowRect(modal, &raw mut rc), 0);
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
    use super::super::render_chrome::{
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
    use super::super::DecodedFaviconCache;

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
    use super::super::local_day_bucket;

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
    use super::super::hub::CoalescedBackgroundWriter;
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
    use super::super::render_chrome::ChromePanelRenderCtx;

    assert!(ChromePanelRenderCtx::should_render_panel_customize_outline(
        true, true
    ));
    assert!(!ChromePanelRenderCtx::should_render_panel_customize_outline(true, false));
    assert!(!ChromePanelRenderCtx::should_render_panel_customize_outline(false, true));
}

#[test]
fn customize_snapshot_tracks_side_panel_width_changes() {
    use super::super::drag::CustomizeToolbarSnapshot;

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

    let toggled_on =
        super::super::input::apply_side_panels_auto_hide_toggle(&mut settings, &mut state, None);
    assert_eq!(toggled_on, Some(true));
    assert!(settings.panel_by_id("side-left").unwrap().1.auto_hide);
    assert!(
        !state.is_panel_visible("side-left"),
        "toggling side-panel auto_hide on must mark panel hidden so it actually collapses"
    );

    let toggled_off = super::super::input::apply_side_panels_auto_hide_toggle(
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

#[cfg(target_os = "windows")]
unsafe fn create_offscreen_test_popup(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    visible: bool,
) -> windows_sys::Win32::Foundation::HWND {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
    };

    let class_static: Vec<u16> = "STATIC\0".encode_utf16().collect();
    let style = if visible {
        WS_POPUP | WS_VISIBLE
    } else {
        WS_POPUP
    };
    unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_static.as_ptr(),
            std::ptr::null(),
            style,
            x,
            y,
            w,
            h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    }
}

#[cfg(target_os = "windows")]
#[test]
fn owned_floating_panel_for_background_window_does_not_raise_owner_above_foreground_window() {
    use crate::platform::{
        configure_owned_floating_panel_hwnd, configure_owned_floating_panel_hwnd_hidden,
        show_noactivate_popup_hwnd,
    };
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DestroyWindow, GW_HWNDNEXT, GetWindow, HWND_TOP, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SetWindowPos,
    };

    let is_above = |upper: HWND, lower: HWND| -> bool {
        let mut cur = unsafe { GetWindow(upper, GW_HWNDNEXT) };
        while !cur.is_null() {
            if cur == lower {
                return true;
            }
            cur = unsafe { GetWindow(cur, GW_HWNDNEXT) };
        }
        false
    };

    unsafe {
        let bg_owner = create_offscreen_test_popup(-30_600, -30_600, 240, 200, true);
        let fg_window = create_offscreen_test_popup(-30_550, -30_550, 240, 200, true);
        let overlay = create_offscreen_test_popup(-30_600, -30_600, 120, 200, false);
        assert!(!bg_owner.is_null() && !fg_window.is_null() && !overlay.is_null());

        // Place fg_window above bg_owner.
        let _ = SetWindowPos(
            fg_window,
            HWND_TOP,
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
        );
        assert!(
            is_above(fg_window, bg_owner),
            "precondition: fg_window must start above bg_owner"
        );

        let assert_order = |stage: &str| {
            assert!(
                is_above(fg_window, bg_owner),
                "{stage}: must not raise bg_owner above fg_window"
            );
            assert!(
                is_above(fg_window, overlay),
                "{stage}: overlay for bg_owner must stay below fg_window"
            );
            assert!(
                is_above(overlay, bg_owner),
                "{stage}: overlay must sit above its own bg_owner"
            );
        };

        // Configure hidden + show via show_noactivate_popup_hwnd (first open path).
        configure_owned_floating_panel_hwnd_hidden(
            overlay as usize,
            bg_owner as usize,
            -30_600,
            -30_600,
            120.0,
            200.0,
            1.0,
            false,
        );
        show_noactivate_popup_hwnd(overlay as usize, false, false);
        assert_order("first show");

        // Re-show / reposition path via configure_owned_floating_panel_hwnd.
        configure_owned_floating_panel_hwnd(
            overlay as usize,
            bg_owner as usize,
            -30_600,
            -30_590,
            140.0,
            200.0,
            1.0,
            false,
        );
        assert_order("reposition");

        let _ = DestroyWindow(overlay);
        let _ = DestroyWindow(fg_window);
        let _ = DestroyWindow(bg_owner);
    }
}

#[cfg(target_os = "windows")]
#[test]
fn topmost_gpui_popup_configured_for_background_window_does_not_raise_owner() {
    use crate::platform::{
        configure_owned_floating_panel_hwnd_hidden, hide_drag_ghost_hwnd,
        show_noactivate_popup_hwnd,
    };
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GW_HWNDNEXT, GetWindow, HWND_TOP, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    };

    let is_above = |upper: HWND, lower: HWND| -> bool {
        let mut cur = unsafe { GetWindow(upper, GW_HWNDNEXT) };
        while !cur.is_null() {
            if cur == lower {
                return true;
            }
            cur = unsafe { GetWindow(cur, GW_HWNDNEXT) };
        }
        false
    };

    unsafe {
        let bg_owner = create_offscreen_test_popup(-30_600, -30_600, 240, 200, true);
        let fg_window = create_offscreen_test_popup(-30_550, -30_550, 240, 200, true);
        // Mirror `gpui_platform_windows::WindowKind::PopUp`, which starts with `WS_EX_TOPMOST`.
        let class_static: Vec<u16> = "STATIC\0".encode_utf16().collect();
        let overlay = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            class_static.as_ptr(),
            std::ptr::null(),
            WS_POPUP,
            -30_600,
            -30_600,
            120,
            200,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        assert!(!bg_owner.is_null() && !fg_window.is_null() && !overlay.is_null());

        let _ = SetWindowPos(
            fg_window,
            HWND_TOP,
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
        );
        assert!(is_above(fg_window, bg_owner));

        configure_owned_floating_panel_hwnd_hidden(
            overlay as usize,
            bg_owner as usize,
            -30_600,
            -30_600,
            120.0,
            200.0,
            1.0,
            false,
        );
        assert!(
            is_above(fg_window, bg_owner),
            "demoting WS_EX_TOPMOST owned popup for background window must not raise bg_owner above fg_window"
        );
        show_noactivate_popup_hwnd(overlay as usize, false, false);
        assert!(
            is_above(fg_window, bg_owner),
            "showing owned popup for background window must not raise bg_owner above fg_window"
        );
        assert!(
            is_above(fg_window, overlay),
            "background window overlay must remain below fg_window"
        );
        hide_drag_ghost_hwnd(overlay as usize);
        assert!(
            is_above(fg_window, bg_owner),
            "hiding background window overlay must not raise bg_owner above fg_window"
        );

        let _ = DestroyWindow(overlay);
        let _ = DestroyWindow(fg_window);
        let _ = DestroyWindow(bg_owner);
    }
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

#[cfg(target_os = "windows")]
unsafe fn hwnd_sits_below_in_z_order(
    upper: windows_sys::Win32::Foundation::HWND,
    lower: windows_sys::Win32::Foundation::HWND,
) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GW_HWNDNEXT, GetWindow};

    let mut cur = unsafe { GetWindow(upper, GW_HWNDNEXT) };
    let mut steps = 0usize;
    while !cur.is_null() && steps < 512 {
        if cur == lower {
            return true;
        }
        cur = unsafe { GetWindow(cur, GW_HWNDNEXT) };
        steps += 1;
    }
    false
}

#[cfg(target_os = "windows")]
#[test]
fn modal_scrim_never_promotes_to_topmost_or_covers_modal_dialog() {
    use crate::platform::{
        DimmingScrimInput, MODAL_SCRIM_ALPHA, ModalScrimGeometry,
        configure_owned_modal_dialog_hwnd, destroy_dimming_scrim_hwnd, ensure_dimming_scrim_hwnd,
        present_dimming_scrim_hwnd_below, show_and_focus_owned_modal_dialog_hwnd,
    };
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CW_USEDEFAULT, CreateWindowExW, DestroyWindow, GWL_EXSTYLE, GetWindowLongPtrW,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_OVERLAPPEDWINDOW, WS_POPUP,
    };

    let class_wide: Vec<u16> = "STATIC\0".encode_utf16().collect();
    let title_wide: Vec<u16> = "vetra-modal-scrim-zorder-test\0".encode_utf16().collect();
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let create_win = |ex_style: u32, style: u32, x: i32, y: i32, w: i32, h: i32| {
            CreateWindowExW(
                ex_style,
                class_wide.as_ptr(),
                title_wide.as_ptr(),
                style,
                x,
                y,
                w,
                h,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinst,
                std::ptr::null(),
            )
        };
        let owner = create_win(0, WS_OVERLAPPEDWINDOW, -28_000, -28_000, 600, 400);
        // Simulate GPUI's freshly created `WindowKind::PopUp` which starts with `WS_EX_TOPMOST`
        // before `configure_owned_modal_dialog_hwnd` strips it.
        let modal = create_win(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            WS_POPUP,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            420,
            172,
        );
        assert!(!owner.is_null() && !modal.is_null());

        let scrim = ensure_dimming_scrim_hwnd(0, owner as usize, DimmingScrimInput::Block);
        assert_ne!(scrim, 0);
        let geom = ModalScrimGeometry {
            rect: crate::fullscreen_anim::PhysicalRect {
                left: -28_000,
                top: -28_000,
                width: 600,
                height: 400,
            },
            top_radius_px: 0.0,
            bottom_radius_px: 0.0,
        };

        // Even if `present_dimming_scrim_hwnd_below` is called while `modal` still has
        // `WS_EX_TOPMOST`, Win32 must never promote `scrim` into the topmost band.
        present_dimming_scrim_hwnd_below(
            scrim,
            modal as usize,
            geom,
            MODAL_SCRIM_ALPHA,
            255,
            false,
        );
        configure_owned_modal_dialog_hwnd(
            modal as usize,
            owner as usize,
            -27_900,
            -27_900,
            420.0,
            172.0,
            1.0,
            false,
        );
        show_and_focus_owned_modal_dialog_hwnd(modal as usize, false);

        let scrim_ex =
            vetra_core::num::isize_to_u32_low(GetWindowLongPtrW(scrim as HWND, GWL_EXSTYLE));
        let modal_ex = vetra_core::num::isize_to_u32_low(GetWindowLongPtrW(modal, GWL_EXSTYLE));
        assert_eq!(
            scrim_ex & WS_EX_TOPMOST,
            0,
            "dimming scrim must never be promoted to WS_EX_TOPMOST"
        );
        assert_eq!(
            modal_ex & WS_EX_TOPMOST,
            0,
            "owned modal dialog must not remain WS_EX_TOPMOST"
        );

        // Walking down the Z-order from `modal` must reach `scrim` (meaning `modal` sits above
        // `scrim` so clicks on the dialog buttons are never blocked by the scrim).
        assert!(
            hwnd_sits_below_in_z_order(modal, scrim as HWND),
            "dimming scrim must remain strictly below the owned modal dialog in Z-order"
        );

        destroy_dimming_scrim_hwnd(scrim);
        let _ = DestroyWindow(modal);
        let _ = DestroyWindow(owner);
    }
}
