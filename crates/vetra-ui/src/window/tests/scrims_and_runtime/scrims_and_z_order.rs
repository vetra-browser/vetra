use super::super::super::*;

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

#[cfg(target_os = "windows")]
#[test]
fn dimming_scrim_hwnd_supports_zero_copy_opacity_factor_updates_and_passthrough_transition() {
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
