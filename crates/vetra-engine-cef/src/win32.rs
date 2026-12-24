use cef::{Browser, WindowInfo};
use vetra_engine::ViewportRect;

#[cfg(target_os = "windows")]
use cef::{ImplBrowser, ImplBrowserHost};
#[cfg(target_os = "windows")]
use windows_sys::Win32::Foundation::HWND;
#[cfg(target_os = "windows")]
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, GetFocus, SetFocus};
#[cfg(target_os = "windows")]
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, GWL_STYLE, GetWindowLongPtrW, HWND_TOP, IsChild, IsWindow, SW_HIDE, SW_SHOWNA,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOCOPYBITS, SWP_NOZORDER, SetParent, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, WS_CLIPSIBLINGS, WS_VISIBLE,
};

#[cfg(target_os = "windows")]
fn browser_child_hwnd(browser: &Browser) -> Option<HWND> {
    let host = browser.host()?;
    let hwnd = host.window_handle().0 as HWND;
    if hwnd.is_null() {
        return None;
    }
    if unsafe { IsWindow(hwnd) } == 0 {
        return None;
    }
    Some(hwnd)
}

#[cfg(target_os = "windows")]
fn strip_clip_siblings_style(hwnd: HWND) -> bool {
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        if (style & (WS_CLIPSIBLINGS as isize)) != 0 {
            let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, style & !(WS_CLIPSIBLINGS as isize));
            true
        } else {
            false
        }
    }
}

pub(crate) fn configure_child_window_style(window_info: &mut WindowInfo, is_active: bool) {
    #[cfg(target_os = "windows")]
    {
        // Strip `WS_CLIPSIBLINGS` so `win32k` `CalcVisRgn` does not clip the outgoing live
        // tab's region during the brief Z-order overlap before Chromium's `viz` process
        // commits the incoming tab's DirectComposition frame.
        window_info.style &= !WS_CLIPSIBLINGS;
        if !is_active {
            window_info.style &= !WS_VISIBLE;
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window_info, is_active);
    }
}

pub(crate) fn is_hwnd_self_visible(raw: usize) -> bool {
    #[cfg(target_os = "windows")]
    {
        let hwnd = raw as HWND;
        if hwnd.is_null() || unsafe { IsWindow(hwnd) } == 0 {
            return false;
        }
        let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) };
        (style & (WS_VISIBLE as isize)) != 0
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = raw;
        false
    }
}

pub(crate) fn is_browser_window_self_visible(browser: &Browser) -> bool {
    #[cfg(target_os = "windows")]
    {
        let Some(hwnd) = browser_child_hwnd(browser) else {
            return false;
        };
        is_hwnd_self_visible(hwnd as usize)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = browser;
        false
    }
}

pub(crate) fn evacuate_focus_from_hwnd(parent: Option<cef::sys::cef_window_handle_t>, raw: usize) {
    #[cfg(target_os = "windows")]
    {
        let Some(parent) = parent else {
            return;
        };
        let parent_hwnd = parent.0 as HWND;
        let hwnd = raw as HWND;
        if parent_hwnd.is_null() || hwnd.is_null() || unsafe { IsWindow(hwnd) } == 0 {
            return;
        }
        unsafe {
            let focused = GetFocus();
            if !focused.is_null()
                && (focused == hwnd || IsChild(hwnd, focused) != 0)
                && IsWindow(parent_hwnd) != 0
                && GetActiveWindow() == parent_hwnd
            {
                SetFocus(parent_hwnd);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (parent, raw);
    }
}

pub(crate) fn evacuate_focus_from_inactive_browser(
    parent: Option<cef::sys::cef_window_handle_t>,
    browser: &Browser,
) {
    #[cfg(target_os = "windows")]
    {
        let Some(hwnd) = browser_child_hwnd(browser) else {
            return;
        };
        evacuate_focus_from_hwnd(parent, hwnd as usize);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (parent, browser);
    }
}

pub(crate) fn focus_parent_window(parent: cef::sys::cef_window_handle_t) {
    #[cfg(target_os = "windows")]
    {
        let hwnd = parent.0 as HWND;
        if !hwnd.is_null() {
            unsafe {
                if IsWindow(hwnd) != 0 && GetActiveWindow() == hwnd {
                    SetFocus(hwnd);
                }
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = parent;
    }
}

pub(crate) fn show_browser_window_top(browser: &Browser, rect: ViewportRect) {
    #[cfg(target_os = "windows")]
    {
        let Some(hwnd) = browser_child_hwnd(browser) else {
            return;
        };
        let style_changed = strip_clip_siblings_style(hwnd);
        let mut flags = SWP_NOACTIVATE | SWP_NOCOPYBITS;
        if style_changed {
            flags |= SWP_FRAMECHANGED;
        }
        unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOP,
                rect.x,
                rect.y,
                rect.width.max(1) as i32,
                rect.height.max(1) as i32,
                flags,
            );
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            if (style & (WS_VISIBLE as isize)) == 0 {
                ShowWindow(hwnd, SW_SHOWNA);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (browser, rect);
    }
}

pub(crate) fn keep_hwnd_underneath(raw: usize, rect: ViewportRect, viewport_changed: bool) {
    #[cfg(target_os = "windows")]
    {
        let hwnd = raw as HWND;
        if hwnd.is_null() || unsafe { IsWindow(hwnd) } == 0 {
            return;
        }
        let style_changed = strip_clip_siblings_style(hwnd);
        if style_changed || viewport_changed {
            let mut flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS;
            if style_changed {
                flags |= SWP_FRAMECHANGED;
            }
            unsafe {
                SetWindowPos(
                    hwnd,
                    HWND_TOP,
                    rect.x,
                    rect.y,
                    rect.width.max(1) as i32,
                    rect.height.max(1) as i32,
                    flags,
                );
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (raw, rect, viewport_changed);
    }
}

pub(crate) fn keep_browser_window_underneath(
    browser: &Browser,
    rect: ViewportRect,
    viewport_changed: bool,
) {
    #[cfg(target_os = "windows")]
    {
        let Some(hwnd) = browser_child_hwnd(browser) else {
            return;
        };
        keep_hwnd_underneath(hwnd as usize, rect, viewport_changed);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (browser, rect, viewport_changed);
    }
}

pub(crate) fn hide_hwnd(raw: usize) {
    #[cfg(target_os = "windows")]
    {
        let hwnd = raw as HWND;
        if hwnd.is_null() || unsafe { IsWindow(hwnd) } == 0 {
            return;
        }
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            if (style & (WS_VISIBLE as isize)) != 0 {
                ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = raw;
    }
}

pub(crate) fn hide_browser_window(browser: &Browser) {
    #[cfg(target_os = "windows")]
    {
        let Some(hwnd) = browser_child_hwnd(browser) else {
            return;
        };
        hide_hwnd(hwnd as usize);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = browser;
    }
}

pub(crate) fn reparent_browser_window(
    browser: &Browser,
    new_parent: cef::sys::cef_window_handle_t,
    rect: ViewportRect,
    show_active: bool,
) {
    #[cfg(target_os = "windows")]
    {
        let Some(hwnd) = browser_child_hwnd(browser) else {
            return;
        };
        let new_parent_hwnd = new_parent.0 as HWND;
        if new_parent_hwnd.is_null() || unsafe { IsWindow(new_parent_hwnd) } == 0 {
            return;
        }
        let style_changed = strip_clip_siblings_style(hwnd);
        unsafe {
            SetParent(hwnd, new_parent_hwnd);
            let mut flags = SWP_NOACTIVATE | SWP_NOCOPYBITS;
            if style_changed {
                flags |= SWP_FRAMECHANGED;
            }
            if !show_active {
                flags |= SWP_NOZORDER;
            }
            SetWindowPos(
                hwnd,
                HWND_TOP,
                rect.x,
                rect.y,
                rect.width.max(1) as i32,
                rect.height.max(1) as i32,
                flags,
            );
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let is_vis = (style & (WS_VISIBLE as isize)) != 0;
            if show_active {
                if !is_vis {
                    ShowWindow(hwnd, SW_SHOWNA);
                }
            } else if is_vis {
                ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (browser, new_parent, rect, show_active);
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn destroy_child_hwnds(hwnds: Vec<usize>) {
    for raw in hwnds {
        let hwnd = raw as HWND;
        if !hwnd.is_null() {
            unsafe {
                if IsWindow(hwnd) != 0 {
                    ShowWindow(hwnd, SW_HIDE);
                    DestroyWindow(hwnd);
                }
            }
        }
    }
}
