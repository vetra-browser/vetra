#[derive(Clone, Copy, Debug)]
pub(crate) struct ClientCursorPoll {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) client_width: f32,
    pub(crate) client_height: f32,
    pub(crate) app_foreground: bool,
    pub(crate) cursor_over_window: bool,
}

pub(crate) fn capture_cursor_screen_pos() -> Option<(i32, i32)> {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::POINT;
        use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

        let mut pt = POINT { x: 0, y: 0 };
        if unsafe { GetCursorPos(&raw mut pt) } != 0 {
            return Some((pt.x, pt.y));
        }
        None
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

pub(crate) fn client_point_to_screen_px(
    hwnd_raw: usize,
    x_logical: f32,
    y_logical: f32,
    scale_factor: f32,
) -> Option<(i32, i32)> {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HWND, POINT};
        use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
        use windows_sys::Win32::UI::WindowsAndMessaging::IsWindow;

        if hwnd_raw == 0 {
            return None;
        }
        let hwnd = hwnd_raw as HWND;
        let s = if scale_factor.is_finite() && scale_factor > 0.01 {
            scale_factor
        } else {
            1.0
        };
        let mut pt = POINT {
            x: vetra_core::num::f32_to_i32((x_logical * s).round()),
            y: vetra_core::num::f32_to_i32((y_logical * s).round()),
        };
        unsafe {
            if IsWindow(hwnd) == 0 || ClientToScreen(hwnd, &raw mut pt) == 0 {
                return None;
            }
        }
        Some((pt.x, pt.y))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (hwnd_raw, x_logical, y_logical, scale_factor);
        None
    }
}

pub(crate) fn is_point_inside_hwnd_rect(hwnd_raw: usize, x: i32, y: i32) -> bool {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HWND, RECT};
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsWindow};

        if hwnd_raw == 0 {
            return false;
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
                return false;
            }
        }
        x >= wr.left && x < wr.right && y >= wr.top && y < wr.bottom
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (hwnd_raw, x, y);
        false
    }
}

pub(crate) fn screen_point_to_client_logical(
    hwnd_raw: usize,
    screen_x: i32,
    screen_y: i32,
    scale_factor: f32,
) -> Option<(f32, f32)> {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HWND, POINT};
        use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
        use windows_sys::Win32::UI::WindowsAndMessaging::IsWindow;

        if hwnd_raw == 0 {
            return None;
        }
        let hwnd = hwnd_raw as HWND;
        let s = if scale_factor.is_finite() && scale_factor > 0.01 {
            scale_factor
        } else {
            1.0
        };
        let mut pt = POINT {
            x: screen_x,
            y: screen_y,
        };
        unsafe {
            if IsWindow(hwnd) == 0 || ScreenToClient(hwnd, &raw mut pt) == 0 {
                return None;
            }
        }
        Some((
            vetra_core::num::i32_to_f32(pt.x) / s,
            vetra_core::num::i32_to_f32(pt.y) / s,
        ))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (hwnd_raw, screen_x, screen_y, scale_factor);
        None
    }
}

pub(crate) fn left_mouse_button_down() -> bool {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
        unsafe { (GetAsyncKeyState(i32::from(VK_LBUTTON)).cast_unsigned() & 0x8000) != 0 }
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

pub(crate) fn escape_key_down() -> bool {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE};
        unsafe { (GetAsyncKeyState(i32::from(VK_ESCAPE)).cast_unsigned() & 0x8000) != 0 }
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

pub(crate) fn middle_mouse_button_down() -> bool {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_MBUTTON};
        unsafe { (GetAsyncKeyState(i32::from(VK_MBUTTON)).cast_unsigned() & 0x8000) != 0 }
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

pub(crate) fn any_mouse_button_down() -> bool {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
            GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON,
        };

        unsafe {
            (GetAsyncKeyState(i32::from(VK_LBUTTON)).cast_unsigned() & 0x8000) != 0
                || (GetAsyncKeyState(i32::from(VK_RBUTTON)).cast_unsigned() & 0x8000) != 0
                || (GetAsyncKeyState(i32::from(VK_MBUTTON)).cast_unsigned() & 0x8000) != 0
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

pub(crate) fn poll_client_cursor_logical(hwnd_raw: usize, scale: f32) -> Option<ClientCursorPoll> {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
        use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetClientRect, GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId, IsWindow,
        };

        if hwnd_raw == 0 {
            return None;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 {
                return None;
            }
            let mut pt = POINT { x: 0, y: 0 };
            if GetCursorPos(&raw mut pt) == 0 {
                return None;
            }
            if ScreenToClient(hwnd, &raw mut pt) == 0 {
                return None;
            }
            let mut rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            if GetClientRect(hwnd, &raw mut rc) == 0 {
                return None;
            }
            let fg = GetForegroundWindow();
            let mut fg_pid: u32 = 0;
            let app_foreground = (fg as usize) != 0
                && GetWindowThreadProcessId(fg, &raw mut fg_pid) != 0
                && fg_pid == std::process::id();
            let s = if scale.is_finite() && scale > 0.01 {
                scale
            } else {
                1.0
            };
            let cursor_over_window = super::window::is_cursor_over_window(hwnd_raw);
            Some(ClientCursorPoll {
                x: vetra_core::num::i32_to_f32(pt.x) / s,
                y: vetra_core::num::i32_to_f32(pt.y) / s,
                client_width: vetra_core::num::i32_to_f32((rc.right - rc.left).max(1)) / s,
                client_height: vetra_core::num::i32_to_f32((rc.bottom - rc.top).max(1)) / s,
                app_foreground,
                cursor_over_window,
            })
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (hwnd_raw, scale);
        None
    }
}
