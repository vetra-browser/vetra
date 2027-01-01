#[cfg(target_os = "windows")]
use super::placement::compute_win32_outer_rect;
use gpui::WindowBounds;
#[cfg(target_os = "windows")]
use std::cell::{Cell, RefCell};
use std::sync::Mutex;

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
