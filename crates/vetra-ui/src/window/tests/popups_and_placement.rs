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
            return vetra_core::num::u32_to_isize(MA_ACTIVATE);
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
        let _ = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, (fn_ptr as usize).cast_signed());

        // Calling twice must be idempotent (never self-recursing on `GWLP_WNDPROC`).
        crate::platform::ensure_noactivate_popup_hwnd(hwnd);
        crate::platform::ensure_noactivate_popup_hwnd(hwnd);

        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let ma_res = SendMessageW(hwnd, WM_MOUSEACTIVATE, 0, 0);
        let _ = SendMessageW(hwnd, WM_LBUTTONDOWN, 1, 0);
        let _ = DestroyWindow(hwnd);

        assert_ne!(
            ex_style & vetra_core::num::u32_to_isize(WS_EX_NOACTIVATE),
            0,
            "expected WS_EX_NOACTIVATE on fullscreen toast HWND"
        );
        assert_eq!(
            ma_res,
            vetra_core::num::u32_to_isize(MA_NOACTIVATE),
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
                vetra_core::num::u32_to_isize(HTCLIENT)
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
        let _ = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, (fn_ptr as usize).cast_signed());

        // Chain over `ensure_noactivate_popup_hwnd` and ensure double-call AND late post-removal
        // subclass attempts (`sync_fullscreen_toast_hwnd` / `make_popup_hwnd_clickthrough`) stay
        // acyclic and never overwrite `ORIG_WNDPROC_PROP` into a `CallWindowProcW` loop.
        crate::platform::ensure_noactivate_popup_hwnd(hwnd);
        super::super::quiesce_removed_gpui_hwnd(hwnd as usize);
        super::super::quiesce_removed_gpui_hwnd(hwnd as usize);
        crate::platform::ensure_noactivate_popup_hwnd(hwnd);
        super::super::make_popup_hwnd_clickthrough(hwnd as usize);

        let _ = InvalidateRect(hwnd, std::ptr::null(), 0);
        let _ = SendMessageW(hwnd, WM_PAINT, 0, 0);
        assert_eq!(
            GetUpdateRect(hwnd, std::ptr::null_mut(), 0),
            0,
            "WM_PAINT on quiesced HWND must validate update region so Windows does not spin"
        );
        let _ = SendMessageW(hwnd, WM_SIZE, 0, (0x28 << 16) | 0x78);
        let _ = SendMessageW(hwnd, WM_MOVE, 0, 0);
        let _ = SendMessageW(hwnd, WM_MOUSEMOVE, 0, 0);
        let ht = SendMessageW(hwnd, WM_NCHITTEST, 0, 0);
        assert_eq!(ht, vetra_core::num::u32_to_isize(HTNOWHERE));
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
    use super::super::{PopupCloseDisposition, advance_popup_close_slots};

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

        super::super::configure_frameless_popup_menu_hwnd_hidden(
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
        assert_ne!(GetClientRect(hwnd, &raw mut client), 0);
        assert_eq!(
            (client.right - client.left, client.bottom - client.top),
            (252, 310)
        );

        super::super::show_noactivate_popup_hwnd(hwnd as usize, true, false);
        assert_ne!(IsWindowVisible(hwnd), 0);

        let _ = DestroyWindow(hwnd);
    }
}

#[test]
fn resolve_initial_window_placement_handles_multimonitor_dpi_taskbar_and_unplugged_display() {
    use super::super::{SavedWindowPlacement, WindowBounds, bounds, point, px, size};
    use crate::window_placement::{DisplayLayoutSnapshot, resolve_initial_window_placement};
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
    assert_eq!(resolved_sec.display_id, Some(secondary_id));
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
    assert_eq!(resolved_top.display_id, Some(primary_id));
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
    assert_eq!(resolved_max.display_id, Some(secondary_id));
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
    assert_eq!(resolved_unplugged.display_id, Some(primary_id));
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
    use super::super::{SavedWindowPlacement, next_tracked_window_placement};
    use crate::window_placement::SampledWindowState;

    let windowed =
        SavedWindowPlacement::new(220.0, 140.0, 1360.0, 860.0, false, Some("m1".to_string()))
            .unwrap();
    let tracked = next_tracked_window_placement(
        None,
        SampledWindowState::Windowed {
            bounds: (220.0, 140.0, 1360.0, 860.0),
        },
        Some("m1"),
    );
    assert_eq!(tracked, Some(windowed.clone()));

    // Entering fullscreen must keep the pre-fullscreen windowed placement untouched.
    let during_fs =
        next_tracked_window_placement(tracked.as_ref(), SampledWindowState::Fullscreen, Some("m1"));
    assert_eq!(during_fs, Some(windowed.clone()));

    // Maximizing updates `maximized = true` while keeping restore bounds; entering fullscreen
    // from maximized preserves `maximized = true`.
    let maximized = next_tracked_window_placement(
        during_fs.as_ref(),
        SampledWindowState::Maximized {
            restore_bounds: (220.0, 140.0, 1360.0, 860.0),
        },
        Some("m1"),
    );
    assert_eq!(
        maximized,
        SavedWindowPlacement::new(220.0, 140.0, 1360.0, 860.0, true, Some("m1".to_string()))
    );
    let fs_from_max = next_tracked_window_placement(
        maximized.as_ref(),
        SampledWindowState::Fullscreen,
        Some("m1"),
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
    let cascaded = super::super::cascade_window_placement(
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
