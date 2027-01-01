use gpui::{Window, WindowBounds};
#[cfg(target_os = "windows")]
use raw_window_handle::HasWindowHandle;
#[cfg(target_os = "windows")]
use std::cell::{Cell, RefCell};
use std::sync::Mutex;
#[cfg(target_os = "windows")]
use std::sync::atomic::{AtomicBool, Ordering};
use tracing::warn;
#[cfg(test)]
use vetra_core::WindowControlsSide;

#[cfg(test)]
use crate::WINDOW_CONTROLS_TOTAL_WIDTH_PX;

#[derive(Debug, Clone, Copy)]
pub(crate) struct SavedWin32Placement {
    #[cfg(target_os = "windows")]
    style: isize,
    #[cfg(target_os = "windows")]
    x: i32,
    #[cfg(target_os = "windows")]
    y: i32,
    #[cfg(target_os = "windows")]
    width: i32,
    #[cfg(target_os = "windows")]
    height: i32,
}

pub(crate) fn notify_windows_taskbar_fullscreen(hwnd_raw: usize, fullscreen: bool) {
    #[cfg(target_os = "windows")]
    {
        if hwnd_raw == 0 {
            return;
        }
        let hwnd = hwnd_raw as windows_sys::Win32::Foundation::HWND;
        notify_windows_taskbar_fullscreen_hwnd(hwnd, fullscreen);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (hwnd_raw, fullscreen);
    }
}

#[cfg(target_os = "windows")]
fn notify_windows_taskbar_fullscreen_hwnd(
    hwnd: windows_sys::Win32::Foundation::HWND,
    fullscreen: bool,
) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows_sys::core::{BOOL, GUID, HRESULT};

    #[repr(C)]
    struct ITaskbarList2 {
        lp_vtbl: *const ITaskbarList2Vtbl,
    }

    #[repr(C)]
    struct ITaskbarList2Vtbl {
        query_interface: unsafe extern "system" fn(
            *mut ITaskbarList2,
            *const GUID,
            *mut *mut core::ffi::c_void,
        ) -> HRESULT,
        add_ref: unsafe extern "system" fn(*mut ITaskbarList2) -> u32,
        release: unsafe extern "system" fn(*mut ITaskbarList2) -> u32,
        hr_init: unsafe extern "system" fn(*mut ITaskbarList2) -> HRESULT,
        add_tab: unsafe extern "system" fn(*mut ITaskbarList2, HWND) -> HRESULT,
        delete_tab: unsafe extern "system" fn(*mut ITaskbarList2, HWND) -> HRESULT,
        activate_tab: unsafe extern "system" fn(*mut ITaskbarList2, HWND) -> HRESULT,
        set_active_alt: unsafe extern "system" fn(*mut ITaskbarList2, HWND) -> HRESULT,
        mark_fullscreen_window:
            unsafe extern "system" fn(*mut ITaskbarList2, HWND, BOOL) -> HRESULT,
    }

    const CLSID_TASKBAR_LIST: GUID = GUID {
        data1: 0x56FD_F344,
        data2: 0xFD6D,
        data3: 0x11D0,
        data4: [0x95, 0x8A, 0x00, 0x60, 0x97, 0xC9, 0xA0, 0x90],
    };
    const IID_ITASKBAR_LIST2: GUID = GUID {
        data1: 0x602D_4995,
        data2: 0xB13A,
        data3: 0x429B,
        data4: [0xA6, 0x6E, 0x19, 0x35, 0xE4, 0x4F, 0x43, 0x17],
    };

    struct CachedTaskbarList(*mut ITaskbarList2);

    impl Drop for CachedTaskbarList {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let vtbl = (*self.0).lp_vtbl;
                    if !vtbl.is_null() {
                        let _ = ((*vtbl).release)(self.0);
                    }
                }
            }
        }
    }

    thread_local! {
        static TASKBAR_LIST: Cell<Option<*mut ITaskbarList2>> = const { Cell::new(None) };
        static TASKBAR_LIST_GUARD: RefCell<Option<CachedTaskbarList>> = const { RefCell::new(None) };
    }

    TASKBAR_LIST.with(|slot| unsafe {
        let taskbar = match slot.get() {
            Some(existing) if !existing.is_null() => existing,
            _ => {
                let mut raw_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
                let hr = CoCreateInstance(
                    &CLSID_TASKBAR_LIST,
                    std::ptr::null_mut(),
                    CLSCTX_INPROC_SERVER,
                    &IID_ITASKBAR_LIST2,
                    &raw mut raw_ptr,
                );
                if hr < 0 || raw_ptr.is_null() {
                    return;
                }
                let created = raw_ptr.cast::<ITaskbarList2>();
                let vtbl = (*created).lp_vtbl;
                if vtbl.is_null() || ((*vtbl).hr_init)(created) < 0 {
                    if !vtbl.is_null() {
                        let _ = ((*vtbl).release)(created);
                    }
                    return;
                }
                slot.set(Some(created));
                TASKBAR_LIST_GUARD.with(|guard| {
                    *guard.borrow_mut() = Some(CachedTaskbarList(created));
                });
                created
            }
        };
        let vtbl = (*taskbar).lp_vtbl;
        if !vtbl.is_null() {
            let _ = ((*vtbl).mark_fullscreen_window)(taskbar, hwnd, i32::from(fullscreen));
        }
    });
}

pub(crate) fn finalize_win32_fullscreen_transition(
    hwnd_raw: usize,
    fullscreen: bool,
    notify_taskbar: bool,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HWND, RECT};
        use windows_sys::Win32::Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GWL_STYLE, GetClientRect, GetWindowLongPtrW, HWND_TOP, IsWindow, SWP_FRAMECHANGED,
            SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos,
            WS_MAXIMIZE,
        };

        if hwnd_raw == 0 {
            return;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 {
                return;
            }
            if fullscreen {
                // `gpui_platform_windows::toggle_fullscreen` keeps `WS_MAXIMIZE` set if the
                // window was maximized beforehand; clear it while fullscreen so Windows Shell
                // treats the window as a true full-monitor surface rather than a maximized frame.
                let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
                if (style & vetra_core::num::u32_to_isize(WS_MAXIMIZE)) != 0 {
                    let _ = SetWindowLongPtrW(
                        hwnd,
                        GWL_STYLE,
                        style & !vetra_core::num::u32_to_isize(WS_MAXIMIZE),
                    );
                    let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                    let mut info: MONITORINFO = std::mem::zeroed();
                    info.cbSize = vetra_core::num::usize_to_u32(std::mem::size_of::<MONITORINFO>());
                    if GetMonitorInfoW(monitor, &raw mut info) != 0 {
                        let rc = info.rcMonitor;
                        let monitor_w = rc.right - rc.left;
                        let monitor_h = rc.bottom - rc.top;
                        let mut client_rc = RECT {
                            left: 0,
                            top: 0,
                            right: 0,
                            bottom: 0,
                        };
                        let already_sized = GetClientRect(hwnd, &raw mut client_rc) != 0
                            && (client_rc.right - client_rc.left) == monitor_w
                            && (client_rc.bottom - client_rc.top) == monitor_h;
                        let flags = if already_sized {
                            SWP_FRAMECHANGED
                                | SWP_NOACTIVATE
                                | SWP_NOZORDER
                                | SWP_NOMOVE
                                | SWP_NOSIZE
                        } else {
                            SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOZORDER
                        };
                        let _ = SetWindowPos(
                            hwnd, HWND_TOP, rc.left, rc.top, monitor_w, monitor_h, flags,
                        );
                    }
                }
            }
            if notify_taskbar {
                notify_windows_taskbar_fullscreen_hwnd(hwnd, fullscreen);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (hwnd_raw, fullscreen, notify_taskbar);
    }
}

pub(crate) fn apply_background_test_window_fullscreen(
    hwnd_raw: usize,
    fullscreen: bool,
    saved_slot: &Mutex<Option<SavedWin32Placement>>,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HWND, RECT};
        use windows_sys::Win32::Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromWindow,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GWL_STYLE, GetWindowLongPtrW, GetWindowRect, HWND_BOTTOM, IsWindow, SWP_FRAMECHANGED,
            SWP_NOACTIVATE, SWP_SHOWWINDOW, SetWindowLongPtrW, SetWindowPos, WS_CAPTION,
            WS_MAXIMIZE, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_SYSMENU, WS_THICKFRAME,
        };

        if hwnd_raw == 0 {
            return;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 {
                return;
            }
            if fullscreen {
                let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
                let mut rc = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                if GetWindowRect(hwnd, &raw mut rc) != 0 {
                    saved_slot
                        .lock()
                        .expect("background test fullscreen placement lock")
                        .get_or_insert(SavedWin32Placement {
                            style,
                            x: rc.left,
                            y: rc.top,
                            width: rc.right - rc.left,
                            height: rc.bottom - rc.top,
                        });
                }
                let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
                let mut info: MONITORINFO = std::mem::zeroed();
                info.cbSize = vetra_core::num::usize_to_u32(std::mem::size_of::<MONITORINFO>());
                if GetMonitorInfoW(monitor, &raw mut info) != 0 {
                    let monitor_w = info.rcMonitor.right - info.rcMonitor.left;
                    let monitor_h = info.rcMonitor.bottom - info.rcMonitor.top;
                    let strip_mask = vetra_core::num::u32_to_isize(
                        WS_CAPTION
                            | WS_THICKFRAME
                            | WS_SYSMENU
                            | WS_MINIMIZEBOX
                            | WS_MAXIMIZEBOX
                            | WS_MAXIMIZE,
                    );
                    let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, style & !strip_mask);
                    let _ = SetWindowPos(
                        hwnd,
                        HWND_BOTTOM,
                        rc.left,
                        rc.top,
                        monitor_w,
                        monitor_h,
                        SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
                    );
                }
            } else if let Some(saved) = saved_slot
                .lock()
                .expect("background test fullscreen placement lock")
                .take()
            {
                let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, saved.style);
                let _ = SetWindowPos(
                    hwnd,
                    HWND_BOTTOM,
                    saved.x,
                    saved.y,
                    saved.width,
                    saved.height,
                    SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
                );
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (hwnd_raw, fullscreen, saved_slot);
    }
}

pub(crate) fn show_window_in_background_test_mode(hwnd_raw: usize) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GetWindowLongPtrW, HWND_BOTTOM, IsWindow, SWP_FRAMECHANGED,
            SWP_NOACTIVATE, SWP_SHOWWINDOW, SetWindowLongPtrW, SetWindowPos, WS_EX_APPWINDOW,
            WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        };

        if hwnd_raw == 0 {
            return;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 {
                return;
            }
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let new_ex_style = (ex_style & !vetra_core::num::u32_to_isize(WS_EX_APPWINDOW))
                | vetra_core::num::u32_to_isize(WS_EX_TOOLWINDOW)
                | vetra_core::num::u32_to_isize(WS_EX_NOACTIVATE);
            let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex_style);
            let slot = ((std::process::id() / 4) % 64).cast_signed();
            let tile_x = -31_000 + (slot % 8) * 2_800;
            let tile_y = -31_000 + (slot / 8) * 1_700;
            let _ = SetWindowPos(
                hwnd,
                HWND_BOTTOM,
                tile_x,
                tile_y,
                1280,
                820,
                SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
            );
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = hwnd_raw;
    }
}

pub(crate) fn set_window_enabled(hwnd_raw: usize, enabled: bool) {
    #[cfg(target_os = "windows")]
    if hwnd_raw != 0 {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
        use windows_sys::Win32::UI::WindowsAndMessaging::IsWindow;
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 {
                let _ = EnableWindow(hwnd, i32::from(enabled));
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (hwnd_raw, enabled);
}

/// Cloaks or uncloaks a top-level window via `DWMWA_CLOAK` so non-top restored windows can become
/// `WS_VISIBLE` in saved `[window]` order (preserving Windows taskbar button ordering) without DWM
/// drawing any frame of a lower window in front of the top window.
pub(crate) fn set_window_cloaked(hwnd_raw: usize, cloaked: bool) {
    #[cfg(target_os = "windows")]
    if hwnd_raw != 0 {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute};
        use windows_sys::Win32::UI::WindowsAndMessaging::IsWindow;
        let hwnd = hwnd_raw as HWND;
        let value: u32 = u32::from(cloaked);
        unsafe {
            if IsWindow(hwnd) != 0 {
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_CLOAK as u32,
                    (&raw const value).cast::<core::ffi::c_void>(),
                    vetra_core::num::usize_to_u32(std::mem::size_of::<u32>()),
                );
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (hwnd_raw, cloaked);
}

#[cfg(target_os = "windows")]
unsafe fn compute_win32_outer_rect(
    hwnd: windows_sys::Win32::Foundation::HWND,
    bounds: gpui::Bounds<gpui::Pixels>,
    scale_factor: f32,
) -> windows_sys::Win32::Foundation::RECT {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetClientRect, GetWindowRect};

    let mut win_rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let mut client_rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    unsafe {
        let _ = GetWindowRect(hwnd, &raw mut win_rc);
        let _ = GetClientRect(hwnd, &raw mut client_rc);
    }
    let border_w = ((win_rc.right - win_rc.left) - (client_rc.right - client_rc.left)).max(0);
    let border_h = ((win_rc.bottom - win_rc.top) - (client_rc.bottom - client_rc.top)).max(0);
    let left_off = border_w / 2;
    let top_off = border_h / 2;

    let s = if scale_factor.is_finite() && scale_factor > 0.01 {
        scale_factor
    } else {
        1.0
    };
    let client_x = vetra_core::num::f32_to_i32((bounds.origin.x.as_f32() * s).round());
    let client_y = vetra_core::num::f32_to_i32((bounds.origin.y.as_f32() * s).round());
    let client_w = vetra_core::num::f32_to_i32((bounds.size.width.as_f32() * s).round().max(1.0));
    let client_h = vetra_core::num::f32_to_i32((bounds.size.height.as_f32() * s).round().max(1.0));
    let outer_x = client_x - left_off;
    let outer_y = client_y - top_off;
    RECT {
        left: outer_x,
        top: outer_y,
        right: outer_x + client_w + border_w,
        bottom: outer_y + client_h + border_h,
    }
}

pub(crate) fn ensure_initial_window_maximized(
    hwnd_raw: usize,
    resolved_bounds: WindowBounds,
    scale_factor: f32,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HWND, RECT};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetWindowPlacement, GetWindowRect, IsWindow, IsZoomed, SW_SHOWMAXIMIZED,
            SetWindowPlacement, ShowWindow, WINDOWPLACEMENT,
        };

        if hwnd_raw == 0 {
            return;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 {
                let was_zoomed = IsZoomed(hwnd) != 0;
                let mut before = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                let _ = GetWindowRect(hwnd, &raw mut before);
                let normal_rc =
                    compute_win32_outer_rect(hwnd, resolved_bounds.get_bounds(), scale_factor);
                let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
                wp.length = vetra_core::num::usize_to_u32(std::mem::size_of::<WINDOWPLACEMENT>());
                let mut ok = 0;
                if GetWindowPlacement(hwnd, &raw mut wp) != 0 {
                    if !was_zoomed {
                        wp.rcNormalPosition = normal_rc;
                    }
                    wp.flags = 0;
                    wp.showCmd = SW_SHOWMAXIMIZED as u32;
                    ok = SetWindowPlacement(hwnd, &raw const wp);
                }
                if IsZoomed(hwnd) == 0 {
                    let _ = ShowWindow(hwnd, SW_SHOWMAXIMIZED);
                }
                let mut after = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                let _ = GetWindowRect(hwnd, &raw mut after);
                tracing::debug!(
                    hwnd = hwnd_raw,
                    ok,
                    was_zoomed,
                    is_zoomed = IsZoomed(hwnd) != 0,
                    before_w = before.right - before.left,
                    before_h = before.bottom - before.top,
                    after_w = after.right - after.left,
                    after_h = after.bottom - after.top,
                    "Applied initial maximized window state"
                );
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (hwnd_raw, resolved_bounds, scale_factor);
    }
}

#[cfg(target_os = "windows")]
unsafe fn activate_initial_hwnd(hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SetActiveWindow, SetFocus};
    use windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow;

    unsafe {
        let _ = SetForegroundWindow(hwnd);
        let _ = SetActiveWindow(hwnd);
        let _ = SetFocus(hwnd);
    }
}

#[cfg(target_os = "windows")]
unsafe fn stage_hidden_normal_placement(
    hwnd: windows_sys::Win32::Foundation::HWND,
    normal_rc: windows_sys::Win32::Foundation::RECT,
) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowPlacement, SW_HIDE, SetWindowPlacement, WINDOWPLACEMENT,
    };

    unsafe {
        let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
        wp.length = vetra_core::num::usize_to_u32(std::mem::size_of::<WINDOWPLACEMENT>());
        if GetWindowPlacement(hwnd, &raw mut wp) != 0 {
            wp.rcNormalPosition = normal_rc;
            wp.flags = 0;
            wp.showCmd = SW_HIDE as u32;
            let _ = SetWindowPlacement(hwnd, &raw const wp);
        }
    }
}

#[cfg(target_os = "windows")]
unsafe fn show_maximized_hwnd_at_z_order(
    hwnd: windows_sys::Win32::Foundation::HWND,
    insert_after: windows_sys::Win32::Foundation::HWND,
    normal_rc: windows_sys::Win32::Foundation::RECT,
    activate: bool,
) -> i32 {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetClientRect, GetWindowLongPtrW, GetWindowRect, SWP_FRAMECHANGED,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowLongPtrW, SetWindowPos,
        WS_MAXIMIZE,
    };

    unsafe {
        stage_hidden_normal_placement(hwnd, normal_rc);
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let _ = SetWindowLongPtrW(
            hwnd,
            GWL_STYLE,
            style | vetra_core::num::u32_to_isize(WS_MAXIMIZE),
        );

        let mut win_rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let mut client_rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let _ = GetWindowRect(hwnd, &raw mut win_rc);
        let _ = GetClientRect(hwnd, &raw mut client_rc);
        let border_w = ((win_rc.right - win_rc.left) - (client_rc.right - client_rc.left)).max(0);
        let border_h = ((win_rc.bottom - win_rc.top) - (client_rc.bottom - client_rc.top)).max(0);

        let monitor = MonitorFromRect(&raw const normal_rc, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = vetra_core::num::usize_to_u32(std::mem::size_of::<MONITORINFO>());
        let mut flags = SWP_FRAMECHANGED | SWP_SHOWWINDOW;
        if !activate {
            flags |= SWP_NOACTIVATE;
        }
        if GetMonitorInfoW(monitor, &raw mut info) != 0 {
            let work = info.rcWork;
            SetWindowPos(
                hwnd,
                insert_after,
                work.left - border_w / 2,
                work.top - border_h / 2,
                (work.right - work.left) + border_w,
                (work.bottom - work.top) + border_h,
                flags,
            )
        } else {
            SetWindowPos(
                hwnd,
                insert_after,
                0,
                0,
                0,
                0,
                flags | SWP_NOMOVE | SWP_NOSIZE,
            )
        }
    }
}

#[cfg(target_os = "windows")]
unsafe fn show_windowed_hwnd_at_z_order(
    hwnd: windows_sys::Win32::Foundation::HWND,
    insert_after: windows_sys::Win32::Foundation::HWND,
    normal_rc: windows_sys::Win32::Foundation::RECT,
    activate: bool,
) -> i32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SWP_NOACTIVATE, SWP_SHOWWINDOW, SetWindowPos,
    };

    unsafe {
        stage_hidden_normal_placement(hwnd, normal_rc);
        let mut flags = SWP_SHOWWINDOW;
        if !activate {
            flags |= SWP_NOACTIVATE;
        }
        SetWindowPos(
            hwnd,
            insert_after,
            normal_rc.left,
            normal_rc.top,
            (normal_rc.right - normal_rc.left).max(1),
            (normal_rc.bottom - normal_rc.top).max(1),
            flags,
        )
    }
}

pub(crate) fn show_initial_window_at_z_order(
    hwnd_raw: usize,
    resolved_bounds: WindowBounds,
    scale_factor: f32,
    maximized: bool,
    insert_after_hwnd: Option<usize>,
    activate: bool,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{HWND_TOP, IsWindow};

        if hwnd_raw == 0 {
            return;
        }
        if maximized && activate && insert_after_hwnd.is_none() {
            ensure_initial_window_maximized(hwnd_raw, resolved_bounds, scale_factor);
            let hwnd = hwnd_raw as HWND;
            unsafe {
                if IsWindow(hwnd) != 0 {
                    activate_initial_hwnd(hwnd);
                }
            }
            return;
        }

        let hwnd = hwnd_raw as HWND;
        let insert_after = insert_after_hwnd
            .filter(|&h| h != 0 && h != hwnd_raw)
            .map_or(HWND_TOP, |h| h as HWND);
        unsafe {
            if IsWindow(hwnd) == 0 {
                return;
            }
            let normal_rc =
                compute_win32_outer_rect(hwnd, resolved_bounds.get_bounds(), scale_factor);
            let ok = if maximized {
                show_maximized_hwnd_at_z_order(hwnd, insert_after, normal_rc, activate)
            } else {
                show_windowed_hwnd_at_z_order(hwnd, insert_after, normal_rc, activate)
            };
            if activate {
                activate_initial_hwnd(hwnd);
            }
            tracing::debug!(
                hwnd = hwnd_raw,
                insert_after = insert_after_hwnd,
                activate,
                maximized,
                ok,
                "Showed initial window directly at target Z-order"
            );
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (
            hwnd_raw,
            resolved_bounds,
            scale_factor,
            maximized,
            insert_after_hwnd,
            activate,
        );
    }
}

pub(crate) fn sort_hwnds_by_z_order(hwnds: &[usize]) -> Vec<usize> {
    #[cfg(target_os = "windows")]
    {
        use std::collections::HashSet;
        use windows_sys::Win32::UI::WindowsAndMessaging::{GW_HWNDNEXT, GetTopWindow, GetWindow};

        let mut remaining: HashSet<usize> = hwnds.iter().copied().filter(|&h| h != 0).collect();
        let mut ordered = Vec::with_capacity(hwnds.len());
        unsafe {
            let mut cur = GetTopWindow(std::ptr::null_mut());
            while !cur.is_null() && !remaining.is_empty() {
                let raw = cur as usize;
                if remaining.remove(&raw) {
                    ordered.push(raw);
                }
                cur = GetWindow(cur, GW_HWNDNEXT);
            }
        }
        for &h in hwnds {
            if h != 0 && remaining.remove(&h) {
                ordered.push(h);
            }
        }
        ordered
    }
    #[cfg(not(target_os = "windows"))]
    {
        hwnds.iter().copied().filter(|&h| h != 0).collect()
    }
}

pub(crate) fn apply_window_z_order(hwnds_top_to_bottom: &[usize], bring_to_front: bool) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SetActiveWindow, SetFocus};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetForegroundWindow, GetWindowThreadProcessId, HWND_TOP, IsIconic, IsWindow, IsZoomed,
            SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow, SetWindowPos,
        };

        tracing::debug!(
            ?hwnds_top_to_bottom,
            bring_to_front,
            "Applying window Z-order stack"
        );
        let Some(&top_raw) = hwnds_top_to_bottom.first() else {
            return;
        };
        if top_raw == 0 {
            return;
        }
        if bring_to_front {
            bring_restarted_window_to_front(top_raw);
        } else {
            let top = top_raw as HWND;
            unsafe {
                if IsWindow(top) != 0 {
                    let ok = SetWindowPos(top, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
                    let _ = windows_sys::Win32::UI::WindowsAndMessaging::BringWindowToTop(top);
                    let _ = SetForegroundWindow(top);
                    let _ = SetActiveWindow(top);
                    let _ = SetFocus(top);
                    let fg = GetForegroundWindow();
                    let mut fg_pid = 0u32;
                    if !fg.is_null() {
                        let _ = GetWindowThreadProcessId(fg, &raw mut fg_pid);
                    }
                    let app_owns_foreground = !fg.is_null() && fg_pid == std::process::id();
                    let fg_is_top = fg == top;
                    let focus_is_top =
                        windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus() == top;
                    tracing::debug!(
                        hwnd = top_raw,
                        ok,
                        app_owns_foreground,
                        fg_is_top,
                        focus_is_top,
                        zoomed = IsZoomed(top) != 0,
                        iconic = IsIconic(top) != 0,
                        "Placed and activated top window at HWND_TOP"
                    );
                }
            }
        }
        let mut prev_raw = top_raw;
        for &hwnd_raw in &hwnds_top_to_bottom[1..] {
            if hwnd_raw == 0 || hwnd_raw == prev_raw {
                continue;
            }
            let hwnd = hwnd_raw as HWND;
            let prev = prev_raw as HWND;
            unsafe {
                if IsWindow(hwnd) != 0 && IsWindow(prev) != 0 {
                    let ok = SetWindowPos(
                        hwnd,
                        prev,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                    tracing::debug!(
                        hwnd = hwnd_raw,
                        after_hwnd = prev_raw,
                        ok,
                        zoomed = IsZoomed(hwnd) != 0,
                        iconic = IsIconic(hwnd) != 0,
                        "Stacked window beneath previous window"
                    );
                    prev_raw = hwnd_raw;
                }
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (hwnds_top_to_bottom, bring_to_front);
    }
}

pub(crate) fn ensure_initial_window_minimized(
    hwnd_raw: usize,
    resolved_bounds: WindowBounds,
    scale_factor: f32,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetWindowPlacement, IsIconic, IsWindow, SW_SHOWMINNOACTIVE, SetWindowPlacement,
            WINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED,
        };

        if hwnd_raw == 0 {
            return;
        }
        let hwnd = hwnd_raw as HWND;
        let restore_to_maximized = matches!(resolved_bounds, WindowBounds::Maximized(_));
        unsafe {
            if IsWindow(hwnd) != 0 {
                let normal_rc =
                    compute_win32_outer_rect(hwnd, resolved_bounds.get_bounds(), scale_factor);
                let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
                wp.length = vetra_core::num::usize_to_u32(std::mem::size_of::<WINDOWPLACEMENT>());
                if GetWindowPlacement(hwnd, &raw mut wp) != 0 {
                    wp.rcNormalPosition = normal_rc;
                    wp.flags = if restore_to_maximized {
                        WPF_RESTORETOMAXIMIZED
                    } else {
                        0
                    };
                    wp.showCmd = SW_SHOWMINNOACTIVE as u32;
                    let ok = SetWindowPlacement(hwnd, &raw const wp);
                    tracing::debug!(
                        hwnd = hwnd_raw,
                        restore_to_maximized,
                        ok,
                        iconic = IsIconic(hwnd) != 0,
                        "Applied initial minimized window placement"
                    );
                }
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (hwnd_raw, resolved_bounds, scale_factor);
    }
}

pub(crate) fn query_hwnd_minimized_state(hwnd_raw: usize) -> Option<bool> {
    #[cfg(target_os = "windows")]
    if hwnd_raw != 0 {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetWindowPlacement, IsIconic, IsWindow, WINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED,
        };

        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 && IsIconic(hwnd) != 0 {
                let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
                wp.length = vetra_core::num::usize_to_u32(std::mem::size_of::<WINDOWPLACEMENT>());
                let restore_to_maximized = GetWindowPlacement(hwnd, &raw mut wp) != 0
                    && (wp.flags & WPF_RESTORETOMAXIMIZED) != 0;
                return Some(restore_to_maximized);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = hwnd_raw;
    None
}

pub(crate) fn is_hwnd_minimized(hwnd_raw: usize) -> bool {
    query_hwnd_minimized_state(hwnd_raw).is_some()
}

pub(crate) fn query_hwnd_client_logical_size(
    hwnd_raw: usize,
    scale_factor: f32,
) -> Option<gpui::Size<gpui::Pixels>> {
    #[cfg(target_os = "windows")]
    if hwnd_raw != 0 && !is_hwnd_minimized(hwnd_raw) {
        use windows_sys::Win32::Foundation::{HWND, RECT};
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetClientRect, IsWindow};

        let hwnd = hwnd_raw as HWND;
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let has_client = unsafe { IsWindow(hwnd) != 0 && GetClientRect(hwnd, &raw mut rc) != 0 };
        let w_px = rc.right - rc.left;
        let h_px = rc.bottom - rc.top;
        if has_client && w_px > 0 && h_px > 0 {
            let s = if scale_factor.is_finite() && scale_factor > 0.01 {
                scale_factor
            } else {
                1.0
            };
            return Some(gpui::size(
                gpui::px(vetra_core::num::i32_to_f32(w_px) / s),
                gpui::px(vetra_core::num::i32_to_f32(h_px) / s),
            ));
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (hwnd_raw, scale_factor);
    None
}

pub(crate) fn get_window_outer_rect_px(hwnd_raw: usize) -> Option<(i32, i32, i32, i32)> {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HWND, RECT};
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsWindow};

        if hwnd_raw == 0 {
            return None;
        }
        let hwnd = hwnd_raw as HWND;
        let mut wr = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe {
            if IsWindow(hwnd) == 0 || GetWindowRect(hwnd, &raw mut wr) == 0 {
                return None;
            }
        }
        Some((wr.left, wr.top, wr.right - wr.left, wr.bottom - wr.top))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = hwnd_raw;
        None
    }
}

/// Returns `(client_origin_x - outer_left, client_origin_y - outer_top)` in physical screen
/// pixels so detached-window positioning stays pixel-exact across frameless and native-frame modes.
pub(crate) fn get_window_client_origin_offset_px(hwnd_raw: usize) -> (i32, i32) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
        use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsWindow};

        if hwnd_raw == 0 {
            return (0, 0);
        }
        let hwnd = hwnd_raw as HWND;
        let mut wr = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let mut pt = POINT { x: 0, y: 0 };
        unsafe {
            if IsWindow(hwnd) == 0
                || GetWindowRect(hwnd, &raw mut wr) == 0
                || ClientToScreen(hwnd, &raw mut pt) == 0
            {
                return (0, 0);
            }
        }
        (pt.x - wr.left, pt.y - wr.top)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = hwnd_raw;
        (0, 0)
    }
}

/// Moves a top-level browser `HWND` without resizing or changing Z-order/activation so DWM
/// composites the drag smoothly at full refresh rate with zero layout or CEF reflow.
/// Must only be called outside GPUI's `App` / `Window` borrow.
pub(crate) fn move_window_pos_no_resize(hwnd_raw: usize, x: i32, y: i32) {
    #[cfg(target_os = "windows")]
    if hwnd_raw != 0 {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            IsWindow, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
        };

        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 {
                let _ = SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    x,
                    y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (hwnd_raw, x, y);
}

/// If `hwnd_raw` is currently maximized, restores it to `(x, y, width_px, height_px)` so dragging
/// a single-tab maximized window smoothly un-maximizes it under the cursor.
/// Must only be called outside GPUI's `App` / `Window` borrow.
pub(crate) fn restore_maximized_window_for_drag(
    hwnd_raw: usize,
    x: i32,
    y: i32,
    width_px: i32,
    height_px: i32,
) -> bool {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            IsWindow, IsZoomed, SW_RESTORE, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, ShowWindow,
        };

        if hwnd_raw == 0 {
            return false;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 || IsZoomed(hwnd) == 0 {
                return false;
            }
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                x,
                y,
                width_px.max(320),
                height_px.max(240),
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            true
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (hwnd_raw, x, y, width_px, height_px);
        false
    }
}

/// Walks top-level visible non-cloaked windows in Z-order (skipping `exclude_hwnd`, i.e. the
/// window currently being dragged) and returns the first window under `(sx, sy)` if and only if
/// it belongs to `candidates`. This prevents docking a tab into a Vetra window hidden behind
/// another application.
pub(crate) fn find_visible_dock_target_hwnd(
    sx: i32,
    sy: i32,
    exclude_hwnd: usize,
    candidates: &[usize],
) -> Option<usize> {
    if candidates.is_empty() {
        return None;
    }
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::RECT;
        use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GW_HWNDNEXT, GWL_EXSTYLE, GetTopWindow, GetWindow, GetWindowLongPtrW, GetWindowRect,
            IsIconic, IsWindowVisible, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
        };

        unsafe {
            let mut cur = GetTopWindow(std::ptr::null_mut());
            while !cur.is_null() {
                let raw = cur as usize;
                if raw != exclude_hwnd && IsWindowVisible(cur) != 0 && IsIconic(cur) == 0 {
                    let ex = vetra_core::num::isize_to_u32_low(GetWindowLongPtrW(cur, GWL_EXSTYLE));
                    let is_passthrough = (ex & WS_EX_TRANSPARENT) != 0;
                    let is_tool = (ex & WS_EX_TOOLWINDOW) != 0;
                    if !is_passthrough && (!is_tool || candidates.contains(&raw)) {
                        let mut cloaked: u32 = 0;
                        let _ = DwmGetWindowAttribute(
                            cur,
                            DWMWA_CLOAKED as u32,
                            (&raw mut cloaked).cast(),
                            vetra_core::num::usize_to_u32(std::mem::size_of::<u32>()),
                        );
                        if cloaked == 0 {
                            let mut wr = RECT {
                                left: 0,
                                top: 0,
                                right: 0,
                                bottom: 0,
                            };
                            if GetWindowRect(cur, &raw mut wr) != 0
                                && wr.right > wr.left
                                && wr.bottom > wr.top
                                && sx >= wr.left
                                && sx < wr.right
                                && sy >= wr.top
                                && sy < wr.bottom
                            {
                                return candidates.contains(&raw).then_some(raw);
                            }
                        }
                    }
                }
                cur = GetWindow(cur, GW_HWNDNEXT);
            }
        }
        None
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (sx, sy, exclude_hwnd);
        None
    }
}

/// Returns `true` when the OS cursor is currently over `target_hwnd_raw` (uncovered by any
/// higher non-transparent window). Uses a message-free Z-order walk (`GetTopWindow` +
/// `GetWindowRect`) instead of `WindowFromPoint` so calling it during GPUI `render()` never
/// sends synchronous `WM_NCHITTEST` back into a borrowed `App`.
pub(crate) fn is_cursor_over_window(target_hwnd_raw: usize) -> bool {
    if target_hwnd_raw == 0 {
        return false;
    }
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
        use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GW_HWNDNEXT, GWL_EXSTYLE, GetCursorPos, GetTopWindow, GetWindow, GetWindowLongPtrW,
            GetWindowRect, IsIconic, IsWindow, IsWindowVisible, WS_EX_TOOLWINDOW,
            WS_EX_TRANSPARENT,
        };

        let target = target_hwnd_raw as HWND;
        unsafe {
            if IsWindow(target) == 0 || IsWindowVisible(target) == 0 || IsIconic(target) != 0 {
                return false;
            }
            let mut pt = POINT { x: 0, y: 0 };
            if GetCursorPos(&raw mut pt) == 0 {
                return false;
            }
            let mut cur = GetTopWindow(std::ptr::null_mut());
            while !cur.is_null() {
                if IsWindowVisible(cur) != 0 && IsIconic(cur) == 0 {
                    let ex = vetra_core::num::isize_to_u32_low(GetWindowLongPtrW(cur, GWL_EXSTYLE));
                    let is_passthrough = (ex & WS_EX_TRANSPARENT) != 0;
                    let is_tool = (ex & WS_EX_TOOLWINDOW) != 0;
                    if !is_passthrough && (!is_tool || cur == target) {
                        let mut cloaked: u32 = 0;
                        let _ = DwmGetWindowAttribute(
                            cur,
                            DWMWA_CLOAKED as u32,
                            (&raw mut cloaked).cast(),
                            vetra_core::num::usize_to_u32(std::mem::size_of::<u32>()),
                        );
                        if cloaked == 0 {
                            let mut wr = RECT {
                                left: 0,
                                top: 0,
                                right: 0,
                                bottom: 0,
                            };
                            if GetWindowRect(cur, &raw mut wr) != 0
                                && wr.right > wr.left
                                && wr.bottom > wr.top
                                && pt.x >= wr.left
                                && pt.x < wr.right
                                && pt.y >= wr.top
                                && pt.y < wr.bottom
                            {
                                return cur == target;
                            }
                        }
                    }
                }
                cur = GetWindow(cur, GW_HWNDNEXT);
            }
            false
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = target_hwnd_raw;
        false
    }
}

/// Returns `true` when `target_hwnd_raw` is already the highest visible non-topmost normal
/// window in OS Z-order (ignoring cloaked, transparent, tool, and always-on-top windows).
pub(crate) fn is_window_top_normal_window(target_hwnd_raw: usize) -> bool {
    if target_hwnd_raw == 0 {
        return false;
    }
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GW_HWNDNEXT, GWL_EXSTYLE, GetTopWindow, GetWindow, GetWindowLongPtrW, IsIconic,
            IsWindow, IsWindowVisible, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
        };

        let target = target_hwnd_raw as HWND;
        unsafe {
            if IsWindow(target) == 0 || IsWindowVisible(target) == 0 || IsIconic(target) != 0 {
                return false;
            }
            let mut cur = GetTopWindow(std::ptr::null_mut());
            while !cur.is_null() {
                if cur == target {
                    return true;
                }
                if IsWindowVisible(cur) != 0 && IsIconic(cur) == 0 {
                    let ex = vetra_core::num::isize_to_u32_low(GetWindowLongPtrW(cur, GWL_EXSTYLE));
                    let ignored =
                        (ex & (WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW)) != 0;
                    if !ignored {
                        let mut cloaked: u32 = 0;
                        let _ = DwmGetWindowAttribute(
                            cur,
                            DWMWA_CLOAKED as u32,
                            (&raw mut cloaked).cast(),
                            vetra_core::num::usize_to_u32(std::mem::size_of::<u32>()),
                        );
                        if cloaked == 0 {
                            return false;
                        }
                    }
                }
                cur = GetWindow(cur, GW_HWNDNEXT);
            }
            false
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = target_hwnd_raw;
        false
    }
}

/// Raises `target_hwnd_raw` to the top of the non-topmost Z-order without activating it,
/// uncovering a background Vetra window above Explorer or other apps during an OS file drag
/// without interrupting OLE drag capture or flashing the taskbar.
pub(crate) fn raise_window_to_top_noactivate(target_hwnd_raw: usize) -> bool {
    if target_hwnd_raw == 0 {
        return false;
    }
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GetWindowLongW, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST, IsIconic,
            IsWindow, IsWindowVisible, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
            WS_EX_TOPMOST,
        };

        let target = target_hwnd_raw as HWND;
        unsafe {
            if IsWindow(target) == 0 || IsWindowVisible(target) == 0 || IsIconic(target) != 0 {
                return false;
            }
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
            let already_topmost =
                (GetWindowLongW(target, GWL_EXSTYLE).cast_unsigned() & WS_EX_TOPMOST) != 0;
            if already_topmost {
                return SetWindowPos(target, HWND_TOP, 0, 0, 0, 0, flags) != 0;
            }
            // Windows ignores `HWND_TOP | SWP_NOACTIVATE` from a background process relative
            // to the foreground app (such as Explorer during an OLE file drag). Briefly
            // promoting to `HWND_TOPMOST` and immediately demoting to `HWND_NOTOPMOST` lifts
            // Vetra above Explorer without breaking OLE capture, sending fake input, or
            // flashing the taskbar.
            let promoted = SetWindowPos(target, HWND_TOPMOST, 0, 0, 0, 0, flags) != 0;
            let demoted = SetWindowPos(target, HWND_NOTOPMOST, 0, 0, 0, 0, flags) != 0;
            promoted && demoted
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = target_hwnd_raw;
        false
    }
}

/// Raises `target_hwnd_raw` in OS Z-order immediately beneath `below_hwnd_raw` without activating
/// it, uncovering a background Vetra window above other applications while keeping the currently
/// dragged window on top.
pub(crate) fn raise_window_below(target_hwnd_raw: usize, below_hwnd_raw: usize) -> bool {
    if target_hwnd_raw == 0 || below_hwnd_raw == 0 || target_hwnd_raw == below_hwnd_raw {
        return false;
    }
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            IsIconic, IsWindow, IsWindowVisible, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
            SetWindowPos,
        };

        let target = target_hwnd_raw as HWND;
        let below = below_hwnd_raw as HWND;
        unsafe {
            if IsWindow(target) == 0
                || IsWindow(below) == 0
                || IsWindowVisible(target) == 0
                || IsIconic(target) != 0
            {
                return false;
            }
            SetWindowPos(
                target,
                below,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            ) != 0
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (target_hwnd_raw, below_hwnd_raw);
        false
    }
}

pub(crate) fn activate_browser_window(hwnd_raw: usize) {
    #[cfg(target_os = "windows")]
    if hwnd_raw != 0 {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SetActiveWindow, SetFocus};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, IsIconic, IsWindow,
            SW_RESTORE, SetForegroundWindow, ShowWindow,
        };

        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 {
                if IsIconic(hwnd) != 0 {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                }
                if SetForegroundWindow(hwnd) == 0 {
                    let fg = GetForegroundWindow();
                    if !fg.is_null() && fg != hwnd {
                        let fg_tid = GetWindowThreadProcessId(fg, std::ptr::null_mut());
                        let cur_tid = GetCurrentThreadId();
                        if fg_tid != 0
                            && fg_tid != cur_tid
                            && AttachThreadInput(cur_tid, fg_tid, 1) != 0
                        {
                            let _ = SetForegroundWindow(hwnd);
                            let _ = BringWindowToTop(hwnd);
                            let _ = AttachThreadInput(cur_tid, fg_tid, 0);
                        }
                    }
                }
                let _ = SetActiveWindow(hwnd);
                let _ = SetFocus(hwnd);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = hwnd_raw;
}

/// Synchronously forces an immediate `WM_PAINT` on `hwnd_raw` so a newly created or maximized
/// window presents its first `DirectComposition` frame before heavy CEF tab loads begin.
/// Must only be called outside GPUI's `App` / `Window` borrow.
pub(crate) fn flush_window_paint_now(hwnd_raw: usize) {
    #[cfg(target_os = "windows")]
    if hwnd_raw != 0 {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::Graphics::Gdi::{
            RDW_INTERNALPAINT, RDW_INVALIDATE, RDW_NOCHILDREN, RDW_UPDATENOW, RedrawWindow,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindow};

        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 && IsIconic(hwnd) == 0 {
                let ok = RedrawWindow(
                    hwnd,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    RDW_INVALIDATE | RDW_INTERNALPAINT | RDW_UPDATENOW | RDW_NOCHILDREN,
                );
                tracing::debug!(
                    hwnd = hwnd_raw,
                    ok,
                    "Flushed synchronous initial window paint"
                );
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = hwnd_raw;
}

/// RAII 1ms system timer-resolution guard on Windows, held strictly while UI animations are
/// active so async frame/pump timers do not coalesce onto 15.625ms (~32 FPS) OS ticks.
pub(crate) struct HighResTimerGuard {
    #[cfg(target_os = "windows")]
    active: bool,
}

#[cfg(target_os = "windows")]
#[link(name = "winmm")]
unsafe extern "system" {
    fn timeBeginPeriod(uPeriod: u32) -> u32;
    fn timeEndPeriod(uPeriod: u32) -> u32;
}

impl HighResTimerGuard {
    pub(crate) fn acquire() -> Self {
        #[cfg(target_os = "windows")]
        {
            let active = if super::is_background_test_mode() {
                false
            } else {
                unsafe { timeBeginPeriod(1) == 0 }
            };
            Self { active }
        }
        #[cfg(not(target_os = "windows"))]
        {
            Self {}
        }
    }
}

impl Drop for HighResTimerGuard {
    fn drop(&mut self) {
        #[cfg(target_os = "windows")]
        if self.active {
            unsafe {
                let _ = timeEndPeriod(1);
            }
        }
    }
}

/// Services any pending `WM_PAINT` directly on each open non-minimized GPUI browser and popup
/// `HWND` without touching child `CefBrowserWindow`s or scanning thread-wide Z-order.
///
/// Both Win32's `GetMessageW(NULL)` and `gpui_platform_windows 0.3`'s `PeekMessageW(NULL, PM_QS_PAINT)`
/// synthesize `WM_PAINT` in top-to-bottom Z-order across all HWNDs on the UI thread. Because our
/// GPUI host `HWND` omits `WS_CLIPCHILDREN` and `gpui_platform_windows`'s `VSyncProvider` calls
/// `RedrawWindow(hwnd, None, None, RDW_INVALIDATE)` without `RDW_NOCHILDREN`, external-pump CEF
/// `WS_CHILD` windows inside the foreground browser window can hold an unvalidated dirty region
/// above background browser windows and starve them down to ~5 FPS. Calling `RedrawWindow` with
/// `RDW_UPDATENOW | RDW_NOCHILDREN` per GPUI `HWND` delivers `WM_PAINT` strictly when that GPUI
/// window itself was invalidated (or immediately when `force_flush` is set) while excluding all
/// child CEF HWNDs. Must only be called outside GPUI's `App` / `Window` borrow.
pub(crate) fn update_non_minimized_windows(windows: &[(usize, bool)]) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::Graphics::Gdi::{
            RDW_INTERNALPAINT, RDW_INVALIDATE, RDW_NOCHILDREN, RDW_UPDATENOW, RedrawWindow,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindow, IsWindowVisible};

        unsafe {
            for &(hwnd_raw, force_flush) in windows {
                if hwnd_raw == 0 {
                    continue;
                }
                let hwnd = hwnd_raw as HWND;
                if IsWindow(hwnd) == 0 || IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
                    continue;
                }
                let flags = if force_flush {
                    RDW_INVALIDATE | RDW_INTERNALPAINT | RDW_UPDATENOW | RDW_NOCHILDREN
                } else {
                    RDW_UPDATENOW | RDW_NOCHILDREN
                };
                let _ = RedrawWindow(hwnd, std::ptr::null(), std::ptr::null_mut(), flags);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = windows;
    }
}

pub(crate) fn apply_hidden_test_window_bounds(
    hwnd_raw: usize,
    resolved_bounds: WindowBounds,
    minimized: bool,
    scale_factor: f32,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GWL_STYLE, GetWindowLongPtrW, GetWindowPlacement, HWND_BOTTOM, IsWindow,
            SW_HIDE, SWP_FRAMECHANGED, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
            SetWindowLongPtrW, SetWindowPlacement, SetWindowPos, WINDOWPLACEMENT,
            WPF_RESTORETOMAXIMIZED, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
            WS_MAXIMIZE, WS_MINIMIZE,
        };

        if hwnd_raw == 0 {
            return;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 {
                return;
            }
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let new_ex_style = (ex_style & !vetra_core::num::u32_to_isize(WS_EX_APPWINDOW))
                | vetra_core::num::u32_to_isize(WS_EX_TOOLWINDOW)
                | vetra_core::num::u32_to_isize(WS_EX_NOACTIVATE);
            let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex_style);

            // Ensure `WS_MAXIMIZE` and `WS_MINIMIZE` are cleared first so frame metrics and `rcNormalPosition` reflect normal style.
            let base_style = GetWindowLongPtrW(hwnd, GWL_STYLE)
                & !vetra_core::num::u32_to_isize(WS_MAXIMIZE | WS_MINIMIZE);
            let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, base_style);
            let _ = SetWindowPos(
                hwnd,
                HWND_BOTTOM,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE,
            );
            let outer_rc =
                compute_win32_outer_rect(hwnd, resolved_bounds.get_bounds(), scale_factor);
            let _ = SetWindowPos(
                hwnd,
                HWND_BOTTOM,
                outer_rc.left,
                outer_rc.top,
                outer_rc.right - outer_rc.left,
                outer_rc.bottom - outer_rc.top,
                SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_HIDEWINDOW,
            );

            let want_max = matches!(resolved_bounds, WindowBounds::Maximized(_));
            if minimized {
                let _ = SetWindowLongPtrW(
                    hwnd,
                    GWL_STYLE,
                    base_style | vetra_core::num::u32_to_isize(WS_MINIMIZE),
                );
                let _ = SetWindowPos(
                    hwnd,
                    HWND_BOTTOM,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE,
                );
                let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
                wp.length = vetra_core::num::usize_to_u32(std::mem::size_of::<WINDOWPLACEMENT>());
                if GetWindowPlacement(hwnd, &raw mut wp) != 0 {
                    wp.flags = if want_max { WPF_RESTORETOMAXIMIZED } else { 0 };
                    wp.showCmd = SW_HIDE as u32;
                    let _ = SetWindowPlacement(hwnd, &raw const wp);
                }
            } else if want_max {
                let _ = SetWindowLongPtrW(
                    hwnd,
                    GWL_STYLE,
                    base_style | vetra_core::num::u32_to_isize(WS_MAXIMIZE),
                );
                let _ = SetWindowPos(
                    hwnd,
                    HWND_BOTTOM,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE,
                );
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (hwnd_raw, resolved_bounds, minimized, scale_factor);
    }
}

pub(crate) fn raw_window_hwnd_usize(window: &Window) -> usize {
    #[cfg(target_os = "windows")]
    {
        if let Ok(wh) = HasWindowHandle::window_handle(window)
            && let raw_window_handle::RawWindowHandle::Win32(win32) = wh.as_raw()
        {
            return win32.hwnd.get().cast_unsigned();
        }
    }
    let _ = window;
    0
}

#[cfg(target_os = "windows")]
static WINDOW_CONTROLS_ORIG_WNDPROC_PROP: [u16; 27] = [
    b'V' as u16,
    b'e' as u16,
    b't' as u16,
    b'r' as u16,
    b'a' as u16,
    b'W' as u16,
    b'i' as u16,
    b'n' as u16,
    b'C' as u16,
    b't' as u16,
    b'r' as u16,
    b'l' as u16,
    b'D' as u16,
    b'i' as u16,
    b'a' as u16,
    b'g' as u16,
    b'O' as u16,
    b'r' as u16,
    b'i' as u16,
    b'g' as u16,
    b'W' as u16,
    b'n' as u16,
    b'd' as u16,
    b'P' as u16,
    b'r' as u16,
    b'c' as u16,
    0,
];

#[cfg(target_os = "windows")]
static LAST_NCHITTEST_RET: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
#[cfg(target_os = "windows")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WindowControlsHitGeometry {
    Exact {
        left_px: i32,
        right_px: i32,
        max_left_px: i32,
        max_right_px: i32,
    },
    Fallback {
        btn_w: i32,
        on_left: bool,
    },
}
#[cfg(target_os = "windows")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WindowControlsHitEntry {
    height_px: i32,
    geom: WindowControlsHitGeometry,
}
#[cfg(target_os = "windows")]
static WIN_CTRL_HIT_RECTS: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashMap<usize, WindowControlsHitEntry>>,
> = std::sync::OnceLock::new();
#[cfg(target_os = "windows")]
fn win_ctrl_hit_rects()
-> &'static std::sync::Mutex<std::collections::HashMap<usize, WindowControlsHitEntry>> {
    WIN_CTRL_HIT_RECTS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}
#[cfg(target_os = "windows")]
const fn pack_lparam_i16(x: i16, y: i16) -> isize {
    let packed = (x.cast_unsigned() as u32) | ((y.cast_unsigned() as u32) << 16);
    vetra_core::num::u32_to_isize(packed)
}

#[cfg(target_os = "windows")]
const WM_APP_START_WINDOW_MOVE: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 0x41;
#[cfg(target_os = "windows")]
const WM_GPUI_CURSOR_STYLE_CHANGED: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_USER + 1;
#[cfg(target_os = "windows")]
const OFF_SCREEN_MOUSEMOVE_LPARAM: isize = pack_lparam_i16(-32_000, -32_000);
#[cfg(target_os = "windows")]
static WINDOW_CAPTION_DRAGGING: AtomicBool = AtomicBool::new(false);
#[cfg(target_os = "windows")]
static SIDE_PANEL_RESIZING: AtomicBool = AtomicBool::new(false);
/// Per-window property set while the pointer is outside `hwnd` after `WM_MOUSELEAVE`,
/// so the first `WM_MOUSEMOVE` back into that exact window reseeds GPUI's cached position.
#[cfg(target_os = "windows")]
const WINDOW_MOUSE_LEFT_PROP: &[u16] = &[
    b'V' as u16,
    b'e' as u16,
    b't' as u16,
    b'r' as u16,
    b'a' as u16,
    b'M' as u16,
    b'o' as u16,
    b'u' as u16,
    b's' as u16,
    b'e' as u16,
    b'L' as u16,
    b'e' as u16,
    b'f' as u16,
    b't' as u16,
    0,
];

pub(crate) fn set_side_panel_resizing(active: bool) {
    #[cfg(target_os = "windows")]
    {
        let was_active = SIDE_PANEL_RESIZING.swap(active, Ordering::Relaxed);
        if was_active && !active {
            use windows_sys::Win32::UI::WindowsAndMessaging::{IDC_ARROW, LoadCursorW, SetCursor};
            unsafe {
                let arrow = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
                if !arrow.is_null() {
                    SetCursor(arrow);
                }
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = active;
}

#[cfg(target_os = "windows")]
const fn should_reset_cursor_on_mouse_leave(
    side_panel_resizing: bool,
    caption_dragging: bool,
) -> bool {
    !side_panel_resizing && !caption_dragging
}

#[cfg(target_os = "windows")]
const fn should_apply_gpui_cursor_change_now(
    lparam: isize,
    side_panel_resizing: bool,
    caption_dragging: bool,
    cursor_over_hwnd_client: bool,
) -> bool {
    lparam != 0 && !side_panel_resizing && !caption_dragging && cursor_over_hwnd_client
}

#[cfg(target_os = "windows")]
unsafe fn is_cursor_over_hwnd_client(hwnd: windows_sys::Win32::Foundation::HWND) -> bool {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClientRect, GetCursorPos, WindowFromPoint,
    };

    let mut pt = POINT { x: 0, y: 0 };
    if unsafe { GetCursorPos(&raw mut pt) } == 0 {
        return false;
    }
    if unsafe { WindowFromPoint(pt) } != hwnd {
        return false;
    }
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    if unsafe { ScreenToClient(hwnd, &raw mut pt) == 0 || GetClientRect(hwnd, &raw mut rc) == 0 } {
        return false;
    }
    pt.x >= rc.left && pt.x < rc.right && pt.y >= rc.top && pt.y < rc.bottom
}

#[cfg(target_os = "windows")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChildSetCursorOverride {
    SizeWE,
    Arrow,
}

#[cfg(target_os = "windows")]
const fn resolve_child_set_cursor_override(
    hwnd_raw: usize,
    wparam: usize,
    hit_test: isize,
    side_panel_resizing: bool,
) -> Option<ChildSetCursorOverride> {
    if hit_test != 1 {
        return None;
    }
    if side_panel_resizing {
        return Some(ChildSetCursorOverride::SizeWE);
    }
    if wparam != hwnd_raw {
        return Some(ChildSetCursorOverride::Arrow);
    }
    None
}

#[cfg(test)]
pub(crate) fn window_controls_rect_contains_point(
    x: f32,
    y: f32,
    viewport_w: f32,
    controls_h: f32,
    side: WindowControlsSide,
) -> bool {
    if controls_h <= 0.0 || viewport_w <= 0.0 || y < 0.0 || y >= controls_h {
        return false;
    }
    let left = match side {
        WindowControlsSide::Left => 0.0,
        WindowControlsSide::Right => (viewport_w - WINDOW_CONTROLS_TOTAL_WIDTH_PX).max(0.0),
    };
    let right = left + WINDOW_CONTROLS_TOTAL_WIDTH_PX;
    x >= left && x < right
}

#[cfg(target_os = "windows")]
pub(crate) fn toggle_window_maximized_hwnd(hwnd_raw: usize) -> bool {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsWindow, IsZoomed, SW_MAXIMIZE, SW_NORMAL, ShowWindowAsync,
    };
    if hwnd_raw == 0 {
        return false;
    }
    let hwnd = hwnd_raw as HWND;
    unsafe {
        if IsWindow(hwnd) == 0 {
            return false;
        }
        let cmd = if IsZoomed(hwnd) != 0 {
            SW_NORMAL
        } else {
            SW_MAXIMIZE
        };
        let _ = ShowWindowAsync(hwnd, cmd);
        true
    }
}

/// Toggles a window between maximized and normal states.
///
/// `gpui_platform_windows 0.3.0`'s `WindowsWindow::zoom()` unconditionally calls
/// `ShowWindowAsync(hwnd, SW_MAXIMIZE)` and never restores an already-maximized window.
/// On Windows with a live `HWND`, check `IsZoomed` and post `ShowWindowAsync` with
/// `SW_NORMAL` / `SW_MAXIMIZE` directly (async so it never re-enters `wndproc` while
/// GPUI's `AppCell` is borrowed). Falls back to `window.zoom_window()` on other platforms
/// and in headless GPUI tests (`hwnd_raw == 0`).
pub(crate) fn toggle_window_maximized(hwnd_raw: usize, window: &Window) {
    #[cfg(target_os = "windows")]
    if toggle_window_maximized_hwnd(hwnd_raw) {
        return;
    }
    #[cfg(not(target_os = "windows"))]
    let _ = hwnd_raw;
    window.zoom_window();
}

pub(crate) fn request_system_window_move(hwnd_raw: usize, window: &Window) {
    #[cfg(target_os = "windows")]
    {
        let _ = window;
        if hwnd_raw != 0 {
            let hwnd = hwnd_raw as windows_sys::Win32::Foundation::HWND;
            unsafe {
                let _ = windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                    hwnd,
                    WM_APP_START_WINDOW_MOVE,
                    0,
                    0,
                );
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = hwnd_raw;
        window.start_window_move();
    }
}

pub(crate) fn update_window_controls_hit_rect(
    hwnd_raw: usize,
    active: bool,
    height_px: f32,
    btn_width_px: f32,
    on_left: bool,
    measured_bounds_px: Option<(i32, i32, i32, i32)>,
) {
    #[cfg(target_os = "windows")]
    {
        if hwnd_raw == 0 {
            return;
        }
        let Ok(mut map) = win_ctrl_hit_rects().lock() else {
            return;
        };
        if !active {
            map.remove(&hwnd_raw);
            return;
        }
        let h_px = vetra_core::num::f32_to_i32(height_px.round().max(0.0));
        let geom = if let Some((left_px, right_px, max_left_px, max_right_px)) = measured_bounds_px
            && right_px > left_px
            && max_right_px > max_left_px
        {
            WindowControlsHitGeometry::Exact {
                left_px,
                right_px,
                max_left_px,
                max_right_px,
            }
        } else {
            WindowControlsHitGeometry::Fallback {
                btn_w: vetra_core::num::f32_to_i32(btn_width_px.round().max(0.0)),
                on_left,
            }
        };
        map.insert(
            hwnd_raw,
            WindowControlsHitEntry {
                height_px: h_px,
                geom,
            },
        );
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (
            hwnd_raw,
            active,
            height_px,
            btn_width_px,
            on_left,
            measured_bounds_px,
        );
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn hit_test_window_controls_from_client_rect(
    hwnd_raw: usize,
    client_x: i32,
    client_y: i32,
    client_w: i32,
) -> Option<isize> {
    if hwnd_raw == 0 || client_w <= 0 {
        return None;
    }
    let entry = win_ctrl_hit_rects()
        .lock()
        .ok()
        .and_then(|map| map.get(&hwnd_raw).copied())?;
    if entry.height_px <= 0 || client_y < 0 || client_y >= entry.height_px {
        return None;
    }
    // Minimize and Close return `HTCLIENT` (1) instead of `HTMINBUTTON` (8) / `HTCLOSE` (20) so
    // Windows never renders its legacy yellow Win95 non-client tooltip or hijacks mouse-up in a
    // modal tracking loop (clicks and Fluent tooltips are handled directly by GPUI), while still
    // overriding `gpui_platform_windows`'s top resize border (`HTTOP`/`HTTOPRIGHT`) over them.
    // Maximize/Restore keeps `HTMAXBUTTON` (9) so Windows 11 Snap Layouts continues to work.
    match entry.geom {
        WindowControlsHitGeometry::Exact {
            left_px,
            right_px,
            max_left_px,
            max_right_px,
        } => {
            let eff_right = right_px.min(client_w);
            if client_x < left_px || client_x >= eff_right {
                return None;
            }
            if client_x >= max_left_px && client_x < max_right_px {
                Some(9) // HTMAXBUTTON
            } else {
                Some(1) // HTCLIENT
            }
        }
        WindowControlsHitGeometry::Fallback { btn_w, on_left } => {
            if btn_w <= 0 {
                return None;
            }
            let total_w = btn_w * 3;
            let left = if on_left { 0 } else { client_w - total_w };
            let right = left + total_w;
            if client_x < left || client_x >= right {
                return None;
            }
            let rel_x = client_x - left;
            if on_left {
                if rel_x < btn_w * 2 {
                    Some(1) // HTCLIENT (Close / Minimize)
                } else {
                    Some(9) // HTMAXBUTTON
                }
            } else if rel_x < btn_w {
                Some(1) // HTCLIENT (Minimize)
            } else if rel_x < btn_w * 2 {
                Some(9) // HTMAXBUTTON
            } else {
                Some(1) // HTCLIENT (Close)
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn ht_name(code: isize) -> &'static str {
    match code {
        0 => "HTNOWHERE",
        1 => "HTCLIENT",
        2 => "HTCAPTION",
        3 => "HTSYSMENU",
        8 => "HTMINBUTTON",
        9 => "HTMAXBUTTON",
        10 => "HTLEFT",
        11 => "HTRIGHT",
        12 => "HTTOP",
        13 => "HTTOPLEFT",
        14 => "HTTOPRIGHT",
        15 => "HTBOTTOM",
        16 => "HTBOTTOMLEFT",
        17 => "HTBOTTOMRIGHT",
        20 => "HTCLOSE",
        _ => "HT_OTHER",
    }
}

#[cfg(target_os = "windows")]
unsafe fn handle_start_window_move_msg(hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, ReleaseCapture, VK_LBUTTON,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DefWindowProcW, GetCursorPos, IDC_SIZEALL, LoadCursorW, SetCursor, WM_NCLBUTTONDOWN,
    };

    unsafe {
        let lbutton_down = (GetAsyncKeyState(i32::from(VK_LBUTTON)).cast_unsigned() & 0x8000) != 0;
        if !lbutton_down {
            return;
        }
        let mut pt = POINT { x: 0, y: 0 };
        let _ = ReleaseCapture();
        if GetCursorPos(&raw mut pt) != 0 {
            let lo_u16 = |v: i32| u16::try_from(v.cast_unsigned() & 0xFFFF).unwrap_or(0);
            let move_lparam = (u32::from(lo_u16(pt.y)) << 16) | u32::from(lo_u16(pt.x));
            WINDOW_CAPTION_DRAGGING.store(true, Ordering::Relaxed);
            let move_cursor = LoadCursorW(std::ptr::null_mut(), IDC_SIZEALL);
            if !move_cursor.is_null() {
                SetCursor(move_cursor);
            }
            // Call DefWindowProcW directly (bypassing gpui's handle_nc_mouse_down_msg)
            // so gpui does not re-dispatch this synthetic press as click_count == 2.
            DefWindowProcW(
                hwnd,
                WM_NCLBUTTONDOWN,
                2,
                vetra_core::num::u32_to_isize(move_lparam),
            );
            WINDOW_CAPTION_DRAGGING.store(false, Ordering::Relaxed);
        }
    }
}

#[cfg(target_os = "windows")]
unsafe fn handle_caption_drag_cursor_msg(
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> Option<windows_sys::Win32::Foundation::LRESULT> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IDC_SIZEALL, LoadCursorW, SetCursor, WM_EXITSIZEMOVE, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP,
        WM_SETCURSOR,
    };

    if msg == WM_EXITSIZEMOVE || msg == WM_NCLBUTTONUP {
        WINDOW_CAPTION_DRAGGING.store(false, Ordering::Relaxed);
    }
    if msg == WM_NCLBUTTONDOWN && wparam == 2 {
        WINDOW_CAPTION_DRAGGING.store(true, Ordering::Relaxed);
        unsafe {
            let move_cursor = LoadCursorW(std::ptr::null_mut(), IDC_SIZEALL);
            if !move_cursor.is_null() {
                SetCursor(move_cursor);
            }
        }
    }
    if msg == WM_SETCURSOR
        && (lparam & 0xffff) == 2
        && WINDOW_CAPTION_DRAGGING.load(Ordering::Relaxed)
    {
        let lbutton_down =
            unsafe { (GetAsyncKeyState(i32::from(VK_LBUTTON)).cast_unsigned() & 0x8000) != 0 };
        if lbutton_down {
            unsafe {
                let move_cursor = LoadCursorW(std::ptr::null_mut(), IDC_SIZEALL);
                if !move_cursor.is_null() {
                    SetCursor(move_cursor);
                    return Some(1);
                }
            }
        } else {
            WINDOW_CAPTION_DRAGGING.store(false, Ordering::Relaxed);
        }
    }
    None
}

#[cfg(target_os = "windows")]
unsafe fn handle_child_set_cursor_msg(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> Option<windows_sys::Win32::Foundation::LRESULT> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IDC_ARROW, IDC_SIZEWE, LoadCursorW, SetCursor, WM_SETCURSOR,
    };

    if msg != WM_SETCURSOR {
        return None;
    }
    let hit_test = lparam & 0xffff;
    let override_kind = resolve_child_set_cursor_override(
        hwnd as usize,
        wparam,
        hit_test,
        SIDE_PANEL_RESIZING.load(Ordering::Relaxed),
    )?;
    // Win32 bubbles WM_SETCURSOR from child HWNDs (CEF web viewport) to the parent HWND
    // with wparam == child_hwnd whenever the child delegates default cursor selection to
    // DefWindowProc. gpui_platform_windows ignores wparam and re-applies its stale
    // `current_cursor` (e.g. IDC_SIZEWE left over from crossing the side-panel resize edge).
    let cursor_id = match override_kind {
        ChildSetCursorOverride::SizeWE => IDC_SIZEWE,
        ChildSetCursorOverride::Arrow => IDC_ARROW,
    };
    unsafe {
        let cursor = LoadCursorW(std::ptr::null_mut(), cursor_id);
        if !cursor.is_null() {
            SetCursor(cursor);
            return Some(1);
        }
    }
    None
}

#[cfg(target_os = "windows")]
unsafe fn override_window_controls_nchittest(
    hwnd: windows_sys::Win32::Foundation::HWND,
    lparam: windows_sys::Win32::Foundation::LPARAM,
    mut ret: windows_sys::Win32::Foundation::LRESULT,
) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;

    // `gpui` checks window-control hitboxes by monotonically increasing `HitboxId`
    // against a potentially stale `mouse_hit_test`, so animations on hover/press can
    // momentarily flip `WM_NCHITTEST` back to `HTCLIENT` mid-click. Also in windowed mode
    // `gpui_platform_windows` returns `HTTOP`/`HTTOPRIGHT` across the top `frame_y` pixels
    // right over the buttons. Resolve caption buttons directly from their anchored box.
    let sx = vetra_core::num::lparam_lo_i16(lparam);
    let sy = vetra_core::num::lparam_hi_i16(lparam);
    let mut pt = POINT { x: sx, y: sy };
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    if unsafe { ScreenToClient(hwnd, &raw mut pt) != 0 && GetClientRect(hwnd, &raw mut rc) != 0 }
        && let Some(ht) =
            hit_test_window_controls_from_client_rect(hwnd as usize, pt.x, pt.y, rc.right - rc.left)
    {
        ret = ht;
    }
    LAST_NCHITTEST_RET.store(ret, Ordering::Relaxed);
    ret
}

#[cfg(target_os = "windows")]
unsafe fn log_window_controls_nc_msg(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
    ret: windows_sys::Win32::Foundation::LRESULT,
) {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsIconic, IsZoomed, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP,
    };

    let name = match msg {
        WM_NCLBUTTONDOWN => "WM_NCLBUTTONDOWN",
        WM_NCLBUTTONDBLCLK => "WM_NCLBUTTONDBLCLK",
        WM_NCLBUTTONUP => "WM_NCLBUTTONUP",
        _ => "WM_NCMOUSELEAVE",
    };
    let sx = vetra_core::num::lparam_lo_i16(lparam);
    let sy = vetra_core::num::lparam_hi_i16(lparam);
    let mut pt = POINT { x: sx, y: sy };
    unsafe {
        let _ = ScreenToClient(hwnd, &raw mut pt);
    }
    let last_ht = LAST_NCHITTEST_RET.load(Ordering::Relaxed);
    let zoomed = unsafe { IsZoomed(hwnd) != 0 };
    let iconic = unsafe { IsIconic(hwnd) != 0 };
    tracing::debug!(
        target: "vetra::window_controls",
        msg = name,
        ht = wparam,
        ht_name = ht_name(wparam.cast_signed()),
        last_ht = last_ht,
        last_ht_name = ht_name(last_ht),
        screen_x = sx,
        screen_y = sy,
        client_x = pt.x,
        client_y = pt.y,
        zoomed,
        iconic,
        ret,
        "window control NC message"
    );
}

#[cfg(target_os = "windows")]
unsafe fn log_window_controls_client_click_msg(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    lparam: windows_sys::Win32::Foundation::LPARAM,
    ret: windows_sys::Win32::Foundation::LRESULT,
) {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClientRect, IsIconic, IsZoomed, WM_LBUTTONDOWN,
    };

    let cx = vetra_core::num::lparam_lo_i16(lparam);
    let cy = vetra_core::num::lparam_hi_i16(lparam);
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let has_rc = unsafe { GetClientRect(hwnd, &raw mut rc) != 0 };
    if !has_rc || cy > 64 || cx < (rc.right - rc.left) - 180 {
        return;
    }
    let name = if msg == WM_LBUTTONDOWN {
        "WM_LBUTTONDOWN"
    } else {
        "WM_LBUTTONUP"
    };
    let last_ht = LAST_NCHITTEST_RET.load(Ordering::Relaxed);
    let zoomed = unsafe { IsZoomed(hwnd) != 0 };
    let iconic = unsafe { IsIconic(hwnd) != 0 };
    tracing::debug!(
        target: "vetra::window_controls",
        msg = name,
        client_x = cx,
        client_y = cy,
        client_w = rc.right - rc.left,
        last_ht = last_ht,
        last_ht_name = ht_name(last_ht),
        zoomed,
        iconic,
        ret,
        "client click near window controls"
    );
}

#[cfg(target_os = "windows")]
unsafe fn log_window_controls_diag_msg(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
    ret: windows_sys::Win32::Foundation::LRESULT,
) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        WM_CLOSE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN,
        WM_NCLBUTTONUP, WM_NCMOUSELEAVE, WM_SYSCOMMAND,
    };

    match msg {
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK | WM_NCLBUTTONUP | WM_NCMOUSELEAVE => {
            unsafe { log_window_controls_nc_msg(hwnd, msg, wparam, lparam, ret) };
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP => {
            unsafe { log_window_controls_client_click_msg(hwnd, msg, lparam, ret) };
        }
        WM_SYSCOMMAND => {
            let cmd = wparam & 0xfff0;
            if matches!(cmd, 0xf020 | 0xf030 | 0xf060 | 0xf120) {
                let cmd_name = match cmd {
                    0xf020 => "SC_MINIMIZE",
                    0xf030 => "SC_MAXIMIZE",
                    0xf060 => "SC_CLOSE",
                    0xf120 => "SC_RESTORE",
                    _ => "SC_OTHER",
                };
                tracing::debug!(
                    target: "vetra::window_controls",
                    msg = "WM_SYSCOMMAND",
                    cmd = cmd_name,
                    ret,
                    "window syscommand"
                );
            }
        }
        WM_CLOSE => {
            tracing::debug!(
                target: "vetra::window_controls",
                msg = "WM_CLOSE",
                ret,
                "window close requested"
            );
        }
        _ => {}
    }
}

#[cfg(target_os = "windows")]
std::thread_local! {
    static WINDOWPOS_CHANGE_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

#[cfg(target_os = "windows")]
struct WindowPosChangeGuard {
    entered_windowpos: bool,
    can_flush_on_exit: bool,
}

#[cfg(target_os = "windows")]
impl WindowPosChangeGuard {
    fn enter(msg: u32) -> Self {
        use windows_sys::Win32::UI::WindowsAndMessaging::WM_WINDOWPOSCHANGED;

        let entered_windowpos = msg == WM_WINDOWPOSCHANGED;
        let prev = WINDOWPOS_CHANGE_DEPTH.with(|c| {
            let v = c.get();
            if entered_windowpos {
                c.set(v.saturating_add(1));
            }
            v
        });
        Self {
            entered_windowpos,
            can_flush_on_exit: prev == 0,
        }
    }
}

#[cfg(target_os = "windows")]
impl Drop for WindowPosChangeGuard {
    fn drop(&mut self) {
        if self.entered_windowpos {
            WINDOWPOS_CHANGE_DEPTH.with(|c| c.set(c.get().saturating_sub(1)));
        }
    }
}

#[cfg(target_os = "windows")]
unsafe fn handle_post_wndproc_cursor_and_leave(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    lparam: windows_sys::Win32::Foundation::LPARAM,
    ret: windows_sys::Win32::Foundation::LRESULT,
) {
    const WM_MOUSELEAVE: u32 = 0x02A3;
    use windows_sys::Win32::UI::WindowsAndMessaging::{HCURSOR, IDC_ARROW, LoadCursorW, SetCursor};

    if msg == WM_GPUI_CURSOR_STYLE_CHANGED
        && ret == 0
        && should_apply_gpui_cursor_change_now(
            lparam,
            SIDE_PANEL_RESIZING.load(Ordering::Relaxed),
            WINDOW_CAPTION_DRAGGING.load(Ordering::Relaxed),
            unsafe { is_cursor_over_hwnd_client(hwnd) },
        )
    {
        // `gpui_platform_windows::handle_cursor_changed` updates `self.state.current_cursor`
        // but skips calling `SetCursor` whenever transitioning between two non-None cursors
        // (e.g. `IDC_ARROW <-> IDC_SIZEWE`), making cursor changes lag by one mouse movement
        // behind hover highlights. Apply the new cursor immediately while over our client area.
        unsafe {
            SetCursor(lparam as HCURSOR);
        }
    }

    if msg == WM_MOUSELEAVE {
        unsafe {
            let _ = windows_sys::Win32::UI::WindowsAndMessaging::SetPropW(
                hwnd,
                WINDOW_MOUSE_LEFT_PROP.as_ptr(),
                std::ptr::dangling_mut::<std::ffi::c_void>(),
            );
        }
        if should_reset_cursor_on_mouse_leave(
            SIDE_PANEL_RESIZING.load(Ordering::Relaxed),
            WINDOW_CAPTION_DRAGGING.load(Ordering::Relaxed),
        ) {
            // When the pointer leaves GPUI chrome into a child CEF HWND (e.g. crossing the
            // side-panel resize handle onto blank web-page background), Chromium's child HWND
            // handles WM_SETCURSOR itself and may not re-issue SetCursor(IDC_ARROW) if Blink's
            // cached cursor was already kPointer. Reset immediately on WM_MOUSELEAVE so
            // IDC_SIZEWE never sticks over the page.
            unsafe {
                let arrow = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
                if !arrow.is_null() {
                    SetCursor(arrow);
                }
            }
        }
    }
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn window_controls_diag_wndproc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, DefWindowProcW, GetPropW, RemovePropW, WM_EXITSIZEMOVE, WM_MOUSEMOVE,
        WM_MOVE, WM_NCDESTROY, WM_NCHITTEST, WM_NCLBUTTONDOWN, WM_PAINT, WM_SIZE, WM_TIMER,
        WM_WINDOWPOSCHANGED,
    };

    let windowpos_guard = WindowPosChangeGuard::enter(msg);

    if msg == WM_APP_START_WINDOW_MOVE {
        unsafe { handle_start_window_move_msg(hwnd) };
        return 0;
    }
    if let Some(cursor_ret) = unsafe { handle_caption_drag_cursor_msg(msg, wparam, lparam) } {
        return cursor_ret;
    }
    if let Some(cursor_ret) = unsafe { handle_child_set_cursor_msg(hwnd, msg, wparam, lparam) } {
        return cursor_ret;
    }

    let orig = unsafe { GetPropW(hwnd, WINDOW_CONTROLS_ORIG_WNDPROC_PROP.as_ptr()) };
    if msg == WM_NCDESTROY {
        if let Ok(mut map) = win_ctrl_hit_rects().lock() {
            map.remove(&(hwnd as usize));
        }
        unsafe {
            let _ = RemovePropW(hwnd, WINDOW_MOUSE_LEFT_PROP.as_ptr());
        }
        if !orig.is_null() {
            unsafe {
                let _ = RemovePropW(hwnd, WINDOW_CONTROLS_ORIG_WNDPROC_PROP.as_ptr());
            }
        }
    }
    let mut ret = if orig.is_null() {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    } else {
        let orig_fn: unsafe extern "system" fn(
            windows_sys::Win32::Foundation::HWND,
            u32,
            windows_sys::Win32::Foundation::WPARAM,
            windows_sys::Win32::Foundation::LPARAM,
        ) -> windows_sys::Win32::Foundation::LRESULT = unsafe { std::mem::transmute(orig) };
        if msg == WM_MOUSEMOVE {
            let reseed = unsafe { !RemovePropW(hwnd, WINDOW_MOUSE_LEFT_PROP.as_ptr()).is_null() };
            if reseed && wparam == 0 {
                // `gpui_platform_windows` keeps its cached `mouse_position` across `WM_MOUSELEAVE`
                // and silently drops the first `WM_MOUSEMOVE` when the pointer re-enters at the
                // exact same coordinates (e.g. moving horizontally between a side-panel resize
                // edge and the adjacent CEF child HWND). Prime the cached position off-screen
                // first so GPUI always processes the re-entry move.
                unsafe {
                    let _ = CallWindowProcW(
                        Some(orig_fn),
                        hwnd,
                        WM_MOUSEMOVE,
                        0,
                        OFF_SCREEN_MOUSEMOVE_LPARAM,
                    );
                }
            }
        }
        unsafe { CallWindowProcW(Some(orig_fn), hwnd, msg, wparam, lparam) }
    };

    let should_flush_overlays = windowpos_guard.can_flush_on_exit
        && matches!(
            msg,
            WM_WINDOWPOSCHANGED | WM_MOVE | WM_SIZE | WM_PAINT | WM_TIMER | WM_EXITSIZEMOVE
        );
    drop(windowpos_guard);
    if should_flush_overlays {
        // Track only `WM_WINDOWPOSCHANGED` nesting (which wraps `DefWindowProcW`'s synchronous
        // `WM_MOVE` + `WM_SIZE` pair) rather than generic `wndproc` depth: during Win32's modal
        // `DefWindowProcW(WM_NCLBUTTONDOWN)` / `WM_SYSCOMMAND` border-resize and move loops,
        // `WM_NCLBUTTONDOWN` stays on the call stack until mouse release while `AppCell` is not
        // borrowed, so flushing here moves/resizes floating overlays 1:1 on every drag step.
        super::scrim::flush_staged_customize_overlay_syncs();
    }

    if msg == WM_NCLBUTTONDOWN && wparam == 2 {
        // CallWindowProcW runs the modal SC_MOVE loop until mouse-up, so clear the flag once it returns.
        WINDOW_CAPTION_DRAGGING.store(false, Ordering::Relaxed);
    }
    unsafe {
        handle_post_wndproc_cursor_and_leave(hwnd, msg, lparam, ret);
    }
    if msg == WM_NCLBUTTONDOWN && matches!(wparam, 8 | 9 | 20) {
        // DefWindowProcW runs a modal non-client button tracking loop that consumes WM_LBUTTONUP
        // without forwarding a client MouseUpEvent to GPUI. Invalidate once it returns so
        // InteractiveMotion reconciles `pressed` even if the cursor did not move after release.
        unsafe {
            if windows_sys::Win32::UI::WindowsAndMessaging::IsWindow(hwnd) != 0 {
                let _ =
                    windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, std::ptr::null(), 0);
            }
        }
    }

    if msg == WM_NCHITTEST {
        ret = unsafe { override_window_controls_nchittest(hwnd, lparam, ret) };
    } else {
        unsafe { log_window_controls_diag_msg(hwnd, msg, wparam, lparam, ret) };
    }
    ret
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn ensure_window_controls_diag_hook(_hwnd_raw: usize) {}

#[cfg(target_os = "windows")]
pub(crate) fn ensure_window_controls_diag_hook(hwnd_raw: usize) {
    use windows_sys::Win32::Foundation::{HANDLE, HWND};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWLP_WNDPROC, GetPropW, GetWindowLongPtrW, IsWindow, SetPropW, SetWindowLongPtrW,
    };

    if hwnd_raw == 0 {
        return;
    }
    let hwnd = hwnd_raw as HWND;
    unsafe {
        if IsWindow(hwnd) == 0
            || super::popups::is_hwnd_quiesced_for_removal(hwnd)
            || !GetPropW(hwnd, WINDOW_CONTROLS_ORIG_WNDPROC_PROP.as_ptr()).is_null()
        {
            return;
        }
        let hook_fn: unsafe extern "system" fn(
            HWND,
            u32,
            windows_sys::Win32::Foundation::WPARAM,
            windows_sys::Win32::Foundation::LPARAM,
        ) -> windows_sys::Win32::Foundation::LRESULT = window_controls_diag_wndproc;
        let hook_addr = (hook_fn as usize).cast_signed();
        let cur_proc = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
        if cur_proc != 0
            && cur_proc != hook_addr
            && SetPropW(
                hwnd,
                WINDOW_CONTROLS_ORIG_WNDPROC_PROP.as_ptr(),
                cur_proc as HANDLE,
            ) != 0
        {
            let _ = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, hook_addr);
        }
    }
}

#[cfg(target_os = "windows")]
const ANON_PRIVACY_ORIG_WNDPROC_PROP: &[u16] = &[
    b'V' as u16,
    b'e' as u16,
    b't' as u16,
    b'r' as u16,
    b'a' as u16,
    b'A' as u16,
    b'n' as u16,
    b'o' as u16,
    b'n' as u16,
    b'O' as u16,
    b'r' as u16,
    b'i' as u16,
    b'g' as u16,
    b'W' as u16,
    b'n' as u16,
    b'd' as u16,
    b'P' as u16,
    b'r' as u16,
    b'o' as u16,
    b'c' as u16,
    0,
];

#[cfg(target_os = "windows")]
fn paint_anonymous_preview_pixels(pixels: &mut [u8], dib_width: i32, dib_height: i32) {
    let cx = vetra_core::num::i32_to_f32(dib_width) * 0.5;
    let cy = vetra_core::num::i32_to_f32(dib_height) * 0.5;
    let min_dim = vetra_core::num::i32_to_f32(dib_width.min(dib_height)).max(16.0);
    let badge_r = (min_dim * 0.22).clamp(10.0, 56.0);
    let glass_r = badge_r * 0.28;
    let glass_dx = badge_r * 0.36;
    let glass_y = cy + badge_r * 0.16;
    let brim_y = cy - badge_r * 0.18;
    let brim_half_w = badge_r * 0.68;
    let crown_half_w = badge_r * 0.42;
    let crown_top = cy - badge_r * 0.62;
    let stroke = (min_dim * 0.022).clamp(1.2, 3.2);

    for y in 0..dib_height {
        let ty = if dib_height > 1 {
            vetra_core::num::i32_to_f32(y) / vetra_core::num::i32_to_f32(dib_height - 1)
        } else {
            0.0
        };
        // Deep plum vertical gradient (#251a38 -> #171320)
        let bg_r = vetra_core::num::f32_to_u8(37.0 + (23.0 - 37.0) * ty);
        let bg_g = vetra_core::num::f32_to_u8(26.0 + (19.0 - 26.0) * ty);
        let bg_b = vetra_core::num::f32_to_u8(56.0 + (32.0 - 56.0) * ty);

        for x in 0..dib_width {
            let mut red = bg_r;
            let mut green = bg_g;
            let mut blue = bg_b;

            // Subtle 1px outer frame (#433261)
            if x == 0 || y == 0 || x == dib_width - 1 || y == dib_height - 1 {
                red = 0x43;
                green = 0x32;
                blue = 0x61;
            } else {
                let fx = vetra_core::num::i32_to_f32(x) + 0.5;
                let fy = vetra_core::num::i32_to_f32(y) + 0.5;
                let delta_x = fx - cx;
                let delta_y = fy - cy;
                let dist_c = (delta_x * delta_x + delta_y * delta_y).sqrt();

                // Soft circular badge behind the emblem
                if dist_c <= badge_r {
                    red = 0x2e;
                    green = 0x22;
                    blue = 0x46;
                    if (badge_r - dist_c) <= 1.2 {
                        red = 0x52;
                        green = 0x3c;
                        blue = 0x77;
                    }
                }

                // Minimalist hat-and-glasses emblem in lavender (#a78bfa)
                let left_d = ((fx - (cx - glass_dx)).powi(2) + (fy - glass_y).powi(2)).sqrt();
                let right_d = ((fx - (cx + glass_dx)).powi(2) + (fy - glass_y).powi(2)).sqrt();
                let on_glasses = (left_d - glass_r).abs() <= stroke
                    || (right_d - glass_r).abs() <= stroke
                    || ((fy - glass_y).abs() <= stroke * 0.85
                        && delta_x.abs() <= (glass_dx - glass_r * 0.7));
                let on_brim = (fy - brim_y).abs() <= stroke && delta_x.abs() <= brim_half_w;
                let on_crown = fy >= crown_top
                    && fy <= brim_y
                    && (delta_x.abs() <= crown_half_w
                        && ((fy - crown_top) <= stroke
                            || (crown_half_w - delta_x.abs()) <= stroke));

                if on_glasses || on_brim || on_crown {
                    red = 0xa7;
                    green = 0x8b;
                    blue = 0xfa;
                }
            }

            let idx = (vetra_core::num::i32_to_usize(y) * vetra_core::num::i32_to_usize(dib_width)
                + vetra_core::num::i32_to_usize(x))
                * 4;
            pixels[idx] = blue;
            pixels[idx + 1] = green;
            pixels[idx + 2] = red;
            pixels[idx + 3] = 0xff;
        }
    }
}

#[cfg(target_os = "windows")]
unsafe fn create_anonymous_preview_dib(
    width: i32,
    height: i32,
) -> windows_sys::Win32::Graphics::Gdi::HBITMAP {
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS,
    };

    let dib_width = width.clamp(1, 1920);
    let dib_height = height.clamp(1, 1080);
    let mut bmi: BITMAPINFO = unsafe { std::mem::zeroed() };
    bmi.bmiHeader.biSize = vetra_core::num::usize_to_u32(std::mem::size_of::<BITMAPINFOHEADER>());
    bmi.bmiHeader.biWidth = dib_width;
    bmi.bmiHeader.biHeight = -dib_height; // top-down DIB
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB;

    let mut bits_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
    let hbitmap = unsafe {
        CreateDIBSection(
            std::ptr::null_mut(),
            &raw const bmi,
            DIB_RGB_COLORS,
            &raw mut bits_ptr,
            std::ptr::null_mut(),
            0,
        )
    };
    if hbitmap.is_null() || bits_ptr.is_null() {
        return std::ptr::null_mut();
    }

    let len =
        vetra_core::num::i32_to_usize(dib_width) * vetra_core::num::i32_to_usize(dib_height) * 4;
    let pixels = unsafe { std::slice::from_raw_parts_mut(bits_ptr.cast::<u8>(), len) };
    paint_anonymous_preview_pixels(pixels, dib_width, dib_height);
    hbitmap
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn anonymous_privacy_wndproc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Dwm::{DwmSetIconicLivePreviewBitmap, DwmSetIconicThumbnail};
    use windows_sys::Win32::Graphics::Gdi::DeleteObject;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, DefWindowProcW, GetClientRect, GetPropW, RemovePropW, WM_NCDESTROY,
    };

    const WM_DWMSENDICONICTHUMBNAIL: u32 = 0x0323;
    const WM_DWMSENDICONICLIVEPREVIEWBITMAP: u32 = 0x0326;

    if msg == WM_DWMSENDICONICTHUMBNAIL {
        let max_w = i32::from(u16::try_from((lparam.cast_unsigned() >> 16) & 0xffff).unwrap_or(0));
        let max_h = i32::from(u16::try_from(lparam.cast_unsigned() & 0xffff).unwrap_or(0));
        if max_w > 0 && max_h > 0 {
            let mut client = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            let (cw, ch) = if unsafe { GetClientRect(hwnd, &raw mut client) } != 0
                && client.right > client.left
                && client.bottom > client.top
            {
                (client.right - client.left, client.bottom - client.top)
            } else {
                (max_w, max_h)
            };
            let scale = (vetra_core::num::i32_to_f32(max_w) / vetra_core::num::i32_to_f32(cw))
                .min(vetra_core::num::i32_to_f32(max_h) / vetra_core::num::i32_to_f32(ch))
                .min(1.0);
            let thumb_w =
                vetra_core::num::f32_to_i32((vetra_core::num::i32_to_f32(cw) * scale).round())
                    .clamp(1, max_w);
            let thumb_h =
                vetra_core::num::f32_to_i32((vetra_core::num::i32_to_f32(ch) * scale).round())
                    .clamp(1, max_h);
            let hbm = unsafe { create_anonymous_preview_dib(thumb_w, thumb_h) };
            if !hbm.is_null() {
                let _ = unsafe { DwmSetIconicThumbnail(hwnd, hbm, 0) };
                let _ = unsafe { DeleteObject(hbm) };
            }
        }
        return 0;
    }

    if msg == WM_DWMSENDICONICLIVEPREVIEWBITMAP {
        let mut client = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let (cw, ch) = if unsafe { GetClientRect(hwnd, &raw mut client) } != 0
            && client.right > client.left
            && client.bottom > client.top
        {
            (client.right - client.left, client.bottom - client.top)
        } else {
            (640, 400)
        };
        let hbm = unsafe { create_anonymous_preview_dib(cw, ch) };
        if !hbm.is_null() {
            let _ = unsafe { DwmSetIconicLivePreviewBitmap(hwnd, hbm, std::ptr::null(), 0) };
            let _ = unsafe { DeleteObject(hbm) };
        }
        return 0;
    }

    let orig = unsafe { GetPropW(hwnd, ANON_PRIVACY_ORIG_WNDPROC_PROP.as_ptr()) } as usize;
    if msg == WM_NCDESTROY {
        let _ = unsafe { RemovePropW(hwnd, ANON_PRIVACY_ORIG_WNDPROC_PROP.as_ptr()) };
    }
    if orig != 0 {
        let prev: unsafe extern "system" fn(
            windows_sys::Win32::Foundation::HWND,
            u32,
            windows_sys::Win32::Foundation::WPARAM,
            windows_sys::Win32::Foundation::LPARAM,
        ) -> windows_sys::Win32::Foundation::LRESULT = unsafe { std::mem::transmute(orig) };
        unsafe { CallWindowProcW(Some(prev), hwnd, msg, wparam, lparam) }
    } else {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }
}

/// Applies OS-level privacy protections to an anonymous browser window:
/// - Excludes the window from screen capture / recording (`WDA_EXCLUDEFROMCAPTURE`, falling back
///   to `WDA_MONITOR` on older Windows 10 builds).
/// - Replaces live Alt+Tab, Win+Tab, and taskbar hover thumbnails with a static dark-plum
///   anonymous placeholder (`DWMWA_FORCE_ICONIC_REPRESENTATION` + `DWMWA_HAS_ICONIC_BITMAP`).
pub(crate) fn apply_anonymous_window_privacy(hwnd_raw: usize) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HANDLE, HWND};
        use windows_sys::Win32::Graphics::Dwm::{
            DWMWA_FORCE_ICONIC_REPRESENTATION, DWMWA_HAS_ICONIC_BITMAP, DwmInvalidateIconicBitmaps,
            DwmSetWindowAttribute,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GWLP_WNDPROC, GetPropW, GetWindowLongPtrW, IsWindow, SetPropW,
            SetWindowDisplayAffinity, SetWindowLongPtrW, WDA_EXCLUDEFROMCAPTURE, WDA_MONITOR,
        };

        if hwnd_raw == 0 {
            return;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 || super::popups::is_hwnd_quiesced_for_removal(hwnd) {
                return;
            }
            if SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) == 0 {
                let _ = SetWindowDisplayAffinity(hwnd, WDA_MONITOR);
            }

            let hook_fn: unsafe extern "system" fn(
                HWND,
                u32,
                windows_sys::Win32::Foundation::WPARAM,
                windows_sys::Win32::Foundation::LPARAM,
            )
                -> windows_sys::Win32::Foundation::LRESULT = anonymous_privacy_wndproc;
            let hook_addr = (hook_fn as usize).cast_signed();
            let cur_proc = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
            if GetPropW(hwnd, ANON_PRIVACY_ORIG_WNDPROC_PROP.as_ptr()).is_null()
                && cur_proc != 0
                && cur_proc != hook_addr
                && SetPropW(
                    hwnd,
                    ANON_PRIVACY_ORIG_WNDPROC_PROP.as_ptr(),
                    cur_proc as HANDLE,
                ) != 0
            {
                let _ = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, hook_addr);
            }

            let enabled: i32 = 1;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_FORCE_ICONIC_REPRESENTATION as u32,
                (&raw const enabled).cast(),
                vetra_core::num::usize_to_u32(std::mem::size_of::<i32>()),
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_HAS_ICONIC_BITMAP as u32,
                (&raw const enabled).cast(),
                vetra_core::num::usize_to_u32(std::mem::size_of::<i32>()),
            );
            let _ = DwmInvalidateIconicBitmaps(hwnd);
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = hwnd_raw;
    }
}

pub(crate) fn hide_window_immediately_for_exit(hwnd_raw: usize) {
    #[cfg(target_os = "windows")]
    if hwnd_raw != 0 {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindow, SW_HIDE, ShowWindow};
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = hwnd_raw;
}

pub(crate) fn bring_restarted_window_to_front(hwnd_raw: usize) {
    #[cfg(target_os = "windows")]
    if hwnd_raw != 0 {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SetActiveWindow, SetFocus};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            BringWindowToTop, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
            SetForegroundWindow, SetWindowPos,
        };
        let hwnd = hwnd_raw as HWND;
        unsafe {
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW;
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, flags);
            let _ = SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, flags);
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetActiveWindow(hwnd);
            let _ = SetFocus(hwnd);
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = hwnd_raw;
}

pub(crate) fn spawn_detached_restart() {
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(err) => {
            warn!(%err, "Failed to resolve current executable path for restart");
            return;
        }
    };
    let mut cmd = std::process::Command::new(&exe);
    cmd.env("VETRA_RESTART_FOCUS", "1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    match cmd.spawn() {
        Ok(child) => {
            #[cfg(target_os = "windows")]
            unsafe {
                use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
                let _ = AllowSetForegroundWindow(child.id());
            }
            let _ = child;
        }
        Err(err) => {
            warn!(%err, exe = %exe.display(), "Failed to spawn restarted Vetra instance");
        }
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::update_non_minimized_windows;
    use std::sync::Once;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{RDW_INVALIDATE, RedrawWindow, ValidateRect};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetWindowLongPtrW, HWND_TOP,
        RegisterClassW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowLongPtrW,
        SetWindowPos, WM_PAINT, WNDCLASSW, WS_CHILD, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
        WS_VISIBLE,
    };

    const HOST_CLASS_NAME: &[u16] = &[
        b'V' as u16,
        b'e' as u16,
        b't' as u16,
        b'r' as u16,
        b'a' as u16,
        b'P' as u16,
        b'a' as u16,
        b'i' as u16,
        b'n' as u16,
        b't' as u16,
        b'H' as u16,
        b'o' as u16,
        b's' as u16,
        b't' as u16,
        b'T' as u16,
        b'e' as u16,
        b's' as u16,
        b't' as u16,
        0,
    ];
    const CHILD_CLASS_NAME: &[u16] = &[
        b'V' as u16,
        b'e' as u16,
        b't' as u16,
        b'r' as u16,
        b'a' as u16,
        b'P' as u16,
        b'a' as u16,
        b'i' as u16,
        b'n' as u16,
        b't' as u16,
        b'C' as u16,
        b'h' as u16,
        b'i' as u16,
        b'l' as u16,
        b'd' as u16,
        b'T' as u16,
        b'e' as u16,
        b's' as u16,
        b't' as u16,
        0,
    ];

    unsafe extern "system" fn validating_host_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_PAINT {
            let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const AtomicUsize;
            if !ptr.is_null() {
                unsafe { (*ptr).fetch_add(1, Ordering::Relaxed) };
            }
            unsafe {
                let _ = ValidateRect(hwnd, std::ptr::null());
            }
            return 0;
        }
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    unsafe extern "system" fn unvalidated_cef_child_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_PAINT {
            let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const AtomicUsize;
            if !ptr.is_null() {
                unsafe { (*ptr).fetch_add(1, Ordering::Relaxed) };
            }
            // Intentionally return 0 WITHOUT calling BeginPaint / ValidateRect, mirroring
            // an external-message-pump Chromium/CEF child HWND whose dirty region stays active
            // until a later `do_message_loop_work()` turn.
            return 0;
        }
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    fn ensure_test_window_classes() {
        static REGISTER: Once = Once::new();
        REGISTER.call_once(|| unsafe {
            let hinst = GetModuleHandleW(std::ptr::null());
            let host_wc = WNDCLASSW {
                lpfnWndProc: Some(validating_host_wndproc),
                hInstance: hinst,
                lpszClassName: HOST_CLASS_NAME.as_ptr(),
                ..std::mem::zeroed()
            };
            let _ = RegisterClassW(&raw const host_wc);
            let child_wc = WNDCLASSW {
                lpfnWndProc: Some(unvalidated_cef_child_wndproc),
                hInstance: hinst,
                lpszClassName: CHILD_CLASS_NAME.as_ptr(),
                ..std::mem::zeroed()
            };
            let _ = RegisterClassW(&raw const child_wc);
        });
    }

    struct DestroyHwndGuard(HWND);
    impl Drop for DestroyHwndGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = DestroyWindow(self.0);
                }
            }
        }
    }

    unsafe fn create_test_host_hwnd(x: i32, y: i32, style: u32, label: &str) -> HWND {
        unsafe {
            let hinst = GetModuleHandleW(std::ptr::null());
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                HOST_CLASS_NAME.as_ptr(),
                HOST_CLASS_NAME.as_ptr(),
                style,
                x,
                y,
                320,
                200,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinst,
                std::ptr::null(),
            );
            assert!(!hwnd.is_null(), "failed to create {label} test HWND");
            hwnd
        }
    }

    unsafe fn create_test_child_hwnd(parent: HWND) -> HWND {
        unsafe {
            let hinst = GetModuleHandleW(std::ptr::null());
            let hwnd = CreateWindowExW(
                0,
                CHILD_CLASS_NAME.as_ptr(),
                CHILD_CLASS_NAME.as_ptr(),
                WS_CHILD | WS_VISIBLE,
                0,
                40,
                320,
                160,
                parent,
                std::ptr::null_mut(),
                hinst,
                std::ptr::null(),
            );
            assert!(!hwnd.is_null(), "failed to create child test HWND");
            hwnd
        }
    }

    #[test]
    fn update_non_minimized_windows_paints_lower_z_order_window_despite_unvalidated_cef_child() {
        ensure_test_window_classes();
        let fg_paints = AtomicUsize::new(0);
        let bg_paints = AtomicUsize::new(0);
        let child_paints = AtomicUsize::new(0);

        unsafe {
            // Intentionally omit `WS_CLIPCHILDREN` to match Vetra's unclipped GPUI host backdrop.
            let host_style = WS_POPUP | WS_VISIBLE;
            let lower_hwnd = create_test_host_hwnd(-28_000, -28_000, host_style, "background");
            let _bg_guard = DestroyHwndGuard(lower_hwnd);
            let upper_hwnd = create_test_host_hwnd(-27_500, -28_000, host_style, "foreground");
            let _fg_guard = DestroyHwndGuard(upper_hwnd);
            let hwnd_child = create_test_child_hwnd(upper_hwnd);

            // Place `upper_hwnd` strictly above `lower_hwnd` in Z-order.
            let swp = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW;
            let _ = SetWindowPos(upper_hwnd, HWND_TOP, 0, 0, 0, 0, swp);
            let _ = SetWindowPos(lower_hwnd, upper_hwnd, 0, 0, 0, 0, swp);

            // Clear any initial creation invalidations before attaching counters.
            for hwnd in [upper_hwnd, hwnd_child, lower_hwnd] {
                let _ = ValidateRect(hwnd, std::ptr::null());
            }
            let _ = SetWindowLongPtrW(upper_hwnd, GWLP_USERDATA, &raw const fg_paints as isize);
            let _ = SetWindowLongPtrW(lower_hwnd, GWLP_USERDATA, &raw const bg_paints as isize);
            let _ = SetWindowLongPtrW(hwnd_child, GWLP_USERDATA, &raw const child_paints as isize);

            // 1. A forced host flush (`pending_paint_flush = true`) must repaint the GPUI host
            //    without recursively invalidating or forcing `WM_PAINT` onto child CEF HWNDs.
            update_non_minimized_windows(&[(upper_hwnd as usize, true)]);
            assert_eq!(fg_paints.load(Ordering::Relaxed), 1);
            assert_eq!(
                child_paints.load(Ordering::Relaxed),
                0,
                "forced host flush must pass RDW_NOCHILDREN so CEF child HWNDs are not dirtied"
            );

            // 2. Across 10 simulated `VSyncProvider` VBlanks (where `gpui_platform_windows` calls
            //    `RedrawWindow(hwnd, None, None, RDW_INVALIDATE)` without `RDW_NOCHILDREN`,
            //    leaving `hwnd_child` dirty above `lower_hwnd`), BOTH `upper_hwnd` AND `lower_hwnd`
            //    must receive `WM_PAINT` on every single frame with zero Z-order starvation.
            fg_paints.store(0, Ordering::Relaxed);
            bg_paints.store(0, Ordering::Relaxed);
            child_paints.store(0, Ordering::Relaxed);

            for frame in 1..=10 {
                let _ = RedrawWindow(
                    upper_hwnd,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    RDW_INVALIDATE,
                );
                let _ = RedrawWindow(
                    lower_hwnd,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    RDW_INVALIDATE,
                );
                update_non_minimized_windows(&[
                    (lower_hwnd as usize, false),
                    (upper_hwnd as usize, false),
                ]);
                assert_eq!(
                    fg_paints.load(Ordering::Relaxed),
                    frame,
                    "foreground window missed WM_PAINT on frame {frame}"
                );
                assert_eq!(
                    bg_paints.load(Ordering::Relaxed),
                    frame,
                    "background window starved of WM_PAINT on frame {frame}"
                );
            }

            // 3. Between VBlanks (when neither host HWND has been invalidated again), calling
            //    `update_non_minimized_windows` with `force_flush = false` must be a pure no-op.
            update_non_minimized_windows(&[
                (lower_hwnd as usize, false),
                (upper_hwnd as usize, false),
            ]);
            assert_eq!(fg_paints.load(Ordering::Relaxed), 10);
            assert_eq!(bg_paints.load(Ordering::Relaxed), 10);
        }
    }

    #[test]
    fn show_initial_window_at_z_order_applies_windowed_bounds_when_created_hidden() {
        use super::show_initial_window_at_z_order;
        use gpui::{WindowBounds, bounds, point, px, size};
        use windows_sys::Win32::Foundation::RECT;
        use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;

        ensure_test_window_classes();
        unsafe {
            let hinst = GetModuleHandleW(std::ptr::null());
            // Created hidden (`!WS_VISIBLE`) at placeholder coordinates, mirroring `show: false`
            // in `gpui_platform_windows` when `defer_show` is enabled during multi-window startup.
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                HOST_CLASS_NAME.as_ptr(),
                HOST_CLASS_NAME.as_ptr(),
                WS_POPUP,
                -28_000,
                -28_000,
                320,
                200,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinst,
                std::ptr::null(),
            );
            assert!(!hwnd.is_null(), "failed to create hidden test HWND");
            let _guard = DestroyHwndGuard(hwnd);

            let target = WindowBounds::Windowed(bounds(
                point(px(-27_400.0), px(-27_100.0)),
                size(px(640.0), px(420.0)),
            ));
            show_initial_window_at_z_order(hwnd as usize, target, 1.0, false, None, false);

            let mut rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            assert_ne!(GetWindowRect(hwnd, &raw mut rc), 0);
            assert_eq!(rc.left, -27_400);
            assert_eq!(rc.top, -27_100);
            assert_eq!(rc.right - rc.left, 640);
            assert_eq!(rc.bottom - rc.top, 420);
        }
    }

    #[test]
    fn set_window_cloaked_toggles_dwm_cloak_attribute() {
        use super::set_window_cloaked;
        use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};

        ensure_test_window_classes();
        unsafe {
            let hinst = GetModuleHandleW(std::ptr::null());
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                HOST_CLASS_NAME.as_ptr(),
                HOST_CLASS_NAME.as_ptr(),
                WS_POPUP | WS_VISIBLE,
                -28_000,
                -28_000,
                200,
                160,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinst,
                std::ptr::null(),
            );
            assert!(!hwnd.is_null(), "failed to create test HWND");
            let _guard = DestroyHwndGuard(hwnd);

            let read_cloaked = || -> u32 {
                let mut val: u32 = 0;
                let hr = DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_CLOAKED as u32,
                    (&raw mut val).cast::<core::ffi::c_void>(),
                    vetra_core::num::usize_to_u32(std::mem::size_of::<u32>()),
                );
                assert_eq!(
                    hr, 0,
                    "DwmGetWindowAttribute(DWMWA_CLOAKED) failed: {hr:#x}"
                );
                val
            };

            set_window_cloaked(hwnd as usize, true);
            assert_ne!(
                read_cloaked(),
                0,
                "expected DWMWA_CLOAKED != 0 after cloaking"
            );
            set_window_cloaked(hwnd as usize, false);
            assert_eq!(
                read_cloaked(),
                0,
                "expected DWMWA_CLOAKED == 0 after uncloaking"
            );
        }
    }

    #[test]
    fn hide_window_immediately_for_exit_clears_visible_state_synchronously() {
        use super::hide_window_immediately_for_exit;
        use windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible;

        ensure_test_window_classes();
        unsafe {
            let hinst = GetModuleHandleW(std::ptr::null());
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                HOST_CLASS_NAME.as_ptr(),
                HOST_CLASS_NAME.as_ptr(),
                WS_POPUP | WS_VISIBLE,
                -28_000,
                -28_000,
                200,
                160,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinst,
                std::ptr::null(),
            );
            assert!(!hwnd.is_null(), "failed to create test HWND");
            let _guard = DestroyHwndGuard(hwnd);
            assert_ne!(IsWindowVisible(hwnd), 0);

            hide_window_immediately_for_exit(hwnd as usize);
            assert_eq!(
                IsWindowVisible(hwnd),
                0,
                "expected window to become hidden immediately upon exit commitment"
            );
        }
    }

    #[test]
    fn child_set_cursor_override_resets_stale_cursor_for_cef_and_locks_resize() {
        use super::{ChildSetCursorOverride, resolve_child_set_cursor_override};

        let host_hwnd = 0x1000_usize;
        let cef_child_hwnd = 0x2000_usize;

        // Child HWND (CEF) bubbling HTCLIENT WM_SETCURSOR resets to arrow instead of stale GPUI cursor.
        assert_eq!(
            resolve_child_set_cursor_override(host_hwnd, cef_child_hwnd, 1, false),
            Some(ChildSetCursorOverride::Arrow)
        );
        // Host HWND itself lets GPUI handle its own cursor (including resize handle hover).
        assert_eq!(
            resolve_child_set_cursor_override(host_hwnd, host_hwnd, 1, false),
            None
        );
        // Active side-panel resize locks IDC_SIZEWE over both host and child HWNDs.
        assert_eq!(
            resolve_child_set_cursor_override(host_hwnd, cef_child_hwnd, 1, true),
            Some(ChildSetCursorOverride::SizeWE)
        );
        assert_eq!(
            resolve_child_set_cursor_override(host_hwnd, host_hwnd, 1, true),
            Some(ChildSetCursorOverride::SizeWE)
        );
        // Non-client borders (e.g. HTLEFT = 10) always pass through to Windows.
        assert_eq!(
            resolve_child_set_cursor_override(host_hwnd, cef_child_hwnd, 10, false),
            None
        );
        assert_eq!(
            resolve_child_set_cursor_override(host_hwnd, host_hwnd, 10, true),
            None
        );

        assert!(super::should_reset_cursor_on_mouse_leave(false, false));
        assert!(!super::should_reset_cursor_on_mouse_leave(true, false));
        assert!(!super::should_reset_cursor_on_mouse_leave(false, true));

        assert!(super::should_apply_gpui_cursor_change_now(
            0x1234, false, false, true
        ));
        assert!(!super::should_apply_gpui_cursor_change_now(
            0, false, false, true
        ));
        assert!(!super::should_apply_gpui_cursor_change_now(
            0x1234, true, false, true
        ));
        assert!(!super::should_apply_gpui_cursor_change_now(
            0x1234, false, true, true
        ));
        assert!(!super::should_apply_gpui_cursor_change_now(
            0x1234, false, false, false
        ));
    }

    #[test]
    fn win32_wndproc_resets_stale_sizewe_cursor_on_mouseleave_and_child_setcursor() {
        use super::{ensure_window_controls_diag_hook, set_side_panel_resizing};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetCursor, IDC_ARROW, IDC_SIZEWE, LoadCursorW, SendMessageW, SetCursor, WM_SETCURSOR,
        };
        const WM_MOUSELEAVE: u32 = 0x02A3;

        ensure_test_window_classes();
        unsafe {
            let hinst = GetModuleHandleW(std::ptr::null());
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                HOST_CLASS_NAME.as_ptr(),
                HOST_CLASS_NAME.as_ptr(),
                WS_POPUP | WS_VISIBLE,
                -28_000,
                -28_000,
                200,
                160,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinst,
                std::ptr::null(),
            );
            assert!(!hwnd.is_null(), "failed to create test HWND");
            let _guard = DestroyHwndGuard(hwnd);
            ensure_window_controls_diag_hook(hwnd as usize);

            let arrow = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
            let sizewe = LoadCursorW(std::ptr::null_mut(), IDC_SIZEWE);
            assert!(!arrow.is_null() && !sizewe.is_null());

            // 1. WM_MOUSELEAVE resets stale IDC_SIZEWE back to IDC_ARROW when not resizing.
            set_side_panel_resizing(false);
            SetCursor(sizewe);
            let _ = SendMessageW(hwnd, WM_MOUSELEAVE, 0, 0);
            assert_eq!(
                GetCursor(),
                arrow,
                "WM_MOUSELEAVE must reset IDC_SIZEWE to IDC_ARROW"
            );

            // 2. Child-originated HTCLIENT WM_SETCURSOR resets stale IDC_SIZEWE back to IDC_ARROW.
            SetCursor(sizewe);
            let child_wparam = (hwnd as usize).wrapping_add(0x100);
            let _ = SendMessageW(hwnd, WM_SETCURSOR, child_wparam, 1);
            assert_eq!(
                GetCursor(),
                arrow,
                "child WM_SETCURSOR must reset IDC_SIZEWE to IDC_ARROW"
            );

            // 3. Active side-panel resize holds IDC_SIZEWE on WM_MOUSELEAVE & WM_SETCURSOR,
            //    and finishing resize resets back to IDC_ARROW.
            set_side_panel_resizing(true);
            SetCursor(arrow);
            let _ = SendMessageW(hwnd, WM_SETCURSOR, child_wparam, 1);
            assert_eq!(
                GetCursor(),
                sizewe,
                "active side-panel resize must hold IDC_SIZEWE"
            );
            let _ = SendMessageW(hwnd, WM_MOUSELEAVE, 0, 0);
            assert_eq!(
                GetCursor(),
                sizewe,
                "WM_MOUSELEAVE must not clear IDC_SIZEWE during active resize"
            );
            set_side_panel_resizing(false);
            assert_eq!(
                GetCursor(),
                arrow,
                "ending side-panel resize must reset IDC_SIZEWE to IDC_ARROW"
            );
        }
    }

    #[test]
    fn win32_wndproc_reseeds_first_mousemove_after_mouseleave() {
        use super::ensure_window_controls_diag_hook;
        use std::sync::Mutex;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            DefWindowProcW, GWLP_WNDPROC, SendMessageW, SetWindowLongPtrW, WM_MOUSEMOVE,
        };
        const WM_MOUSELEAVE: u32 = 0x02A3;

        static RECORDED_MOVES: Mutex<Vec<isize>> = Mutex::new(Vec::new());

        unsafe extern "system" fn recording_wndproc(
            hwnd: windows_sys::Win32::Foundation::HWND,
            msg: u32,
            wparam: usize,
            lparam: isize,
        ) -> isize {
            if msg == WM_MOUSEMOVE
                && let Ok(mut list) = RECORDED_MOVES.lock()
            {
                list.push(lparam);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }

        ensure_test_window_classes();
        if let Ok(mut list) = RECORDED_MOVES.lock() {
            list.clear();
        }
        unsafe {
            let hinst = GetModuleHandleW(std::ptr::null());
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                HOST_CLASS_NAME.as_ptr(),
                HOST_CLASS_NAME.as_ptr(),
                WS_POPUP | WS_VISIBLE,
                -28_000,
                -28_000,
                200,
                160,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinst,
                std::ptr::null(),
            );
            assert!(!hwnd.is_null(), "failed to create test HWND");
            let _guard = DestroyHwndGuard(hwnd);
            let _ = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, recording_wndproc as *const () as isize);
            ensure_window_controls_diag_hook(hwnd as usize);

            let same_pos = super::pack_lparam_i16(240, 100);
            // Normal move before any leave: forwarded once with exact coordinate.
            let _ = SendMessageW(hwnd, WM_MOUSEMOVE, 0, same_pos);
            // Pointer leaves into CEF child HWND and re-enters at the exact same coordinate.
            let _ = SendMessageW(hwnd, WM_MOUSELEAVE, 0, 0);
            let _ = SendMessageW(hwnd, WM_MOUSEMOVE, 0, same_pos);
            // Subsequent move inside the window does not reseed again.
            let next_pos = super::pack_lparam_i16(239, 100);
            let _ = SendMessageW(hwnd, WM_MOUSEMOVE, 0, next_pos);

            let moves = RECORDED_MOVES.lock().expect("lock recorded moves").clone();
            assert_eq!(
                moves.len(),
                4,
                "first WM_MOUSEMOVE after WM_MOUSELEAVE must prepend an off-screen reseed move; got {moves:?}"
            );
            assert_eq!(moves[0], same_pos);
            assert_ne!(moves[1], same_pos);
            assert_eq!(moves[2], same_pos);
            assert_eq!(moves[3], next_pos);
        }
    }
}
