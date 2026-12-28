mod hook;

pub(crate) use hook::{
    CefMessageLoopKeyGuard, ensure_cef_thread_mouse_gesture_hook, ensure_main_thread_bg_test_hook,
    ensure_mouse_gesture_hook, take_recent_child_pointer_down_for_browser, take_recent_ctrl_wheel,
    take_recent_mouse_gesture_for_browser, uninstall_mouse_gesture_hook,
};
#[cfg(target_os = "windows")]
use hook::{
    had_recent_child_pointer_down_in_host, is_background_test_mode, is_top_level_gpui_window,
};

use crate::app::{PumpWakeSlot, notify_pump_wake_ui};
use crate::state::{SharedState, host_should_hold_win32_focus, trigger_ui_work};
use cef::{Browser, WindowInfo};
use std::sync::{Mutex, Weak};
use vetra_engine::ViewportRect;

#[cfg(target_os = "windows")]
use cef::{ImplBrowser, ImplBrowserHost, ImplRunContextMenuCallback};
#[cfg(target_os = "windows")]
use std::cell::{Cell, RefCell};
#[cfg(target_os = "windows")]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(target_os = "windows")]
use std::time::{Duration, Instant};
#[cfg(target_os = "windows")]
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
#[cfg(target_os = "windows")]
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
#[cfg(target_os = "windows")]
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetActiveWindow, GetFocus, GetKeyState, GetKeyboardState, SetActiveWindow,
    SetFocus, SetKeyboardState, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_MENU, VK_RCONTROL,
    VK_RMENU, VK_RSHIFT, VK_SHIFT,
};
#[cfg(target_os = "windows")]
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DestroyWindow, GUITHREADINFO, GWL_STYLE, GetClassNameW, GetForegroundWindow,
    GetGUIThreadInfo, GetWindowLongPtrW, GetWindowThreadProcessId, HC_ACTION, HHOOK, HWND_TOP,
    IsChild, IsWindow, MSG, PM_REMOVE, PostMessageW, SW_HIDE, SW_SHOWNA, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOCOPYBITS, SWP_NOZORDER, SetParent, SetWindowLongPtrW, SetWindowPos,
    SetWindowsHookExW, ShowWindow, UnhookWindowsHookEx, WH_GETMESSAGE, WM_CHAR, WM_KEYDOWN,
    WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_NULL, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSCHAR, WM_SYSKEYDOWN, WM_SYSKEYUP,
    WS_CHILD, WS_CLIPSIBLINGS, WS_DISABLED, WS_VISIBLE,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct HostFocusSnapshot {
    pub(crate) host_hwnd: usize,
    pub(crate) host_claims_focus: bool,
    pub(crate) active_browser_hwnd: Option<usize>,
}

pub(crate) fn browser_child_hwnd_usize(browser: &Browser) -> Option<usize> {
    #[cfg(target_os = "windows")]
    {
        browser_child_hwnd(browser).map(|h| h as usize)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = browser;
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RecordedMouseGesture {
    pub(crate) is_middle: bool,
    pub(crate) ctrl: bool,
    pub(crate) shift: bool,
}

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
        if (style & vetra_core::num::u32_to_isize(WS_CLIPSIBLINGS)) != 0 {
            let _ = SetWindowLongPtrW(
                hwnd,
                GWL_STYLE,
                style & !vetra_core::num::u32_to_isize(WS_CLIPSIBLINGS),
            );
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
            // Mark hidden background child browsers `WS_DISABLED` so Chromium's async widget
            // creation (`SetFocus` on `Chrome_WidgetWin_0` / `Chrome_RenderWidgetHostHWND`) is a
            // Win32 no-op and can neither steal keyboard focus from the active chrome input nor
            // activate an inactive parent window and yank it above the foreground window.
            window_info.style |= WS_DISABLED;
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
        (style & vetra_core::num::u32_to_isize(WS_VISIBLE)) != 0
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

pub(crate) fn is_raw_parent_window_active(
    parent: Option<raw_window_handle::RawWindowHandle>,
) -> bool {
    #[cfg(target_os = "windows")]
    {
        let Some(raw_window_handle::RawWindowHandle::Win32(h)) = parent else {
            return false;
        };
        let hwnd = h.hwnd.get() as HWND;
        if hwnd.is_null() || unsafe { IsWindow(hwnd) } == 0 {
            return false;
        }
        // `GetGUIThreadInfo` works reliably from CEF's dedicated `TID_UI` thread even when
        // no child HWND is currently focused/attached to GPUI's input queue.
        let tid = unsafe { GetWindowThreadProcessId(hwnd, std::ptr::null_mut()) };
        if tid != 0 {
            let mut gui: GUITHREADINFO = unsafe { std::mem::zeroed() };
            gui.cbSize = vetra_core::num::usize_to_u32(std::mem::size_of::<GUITHREADINFO>());
            if unsafe { GetGUIThreadInfo(tid, &raw mut gui) } != 0 {
                return gui.hwndActive == hwnd;
            }
        }
        unsafe { GetActiveWindow() == hwnd }
    }
    #[cfg(not(target_os = "windows"))]
    {
        parent.is_some()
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
            let _ = EnableWindow(hwnd, 1);
            SetWindowPos(
                hwnd,
                HWND_TOP,
                rect.x,
                rect.y,
                rect.width.max(1).cast_signed(),
                rect.height.max(1).cast_signed(),
                flags,
            );
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            if (style & vetra_core::num::u32_to_isize(WS_VISIBLE)) == 0 {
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
                    rect.width.max(1).cast_signed(),
                    rect.height.max(1).cast_signed(),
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
            // Hiding a child HWND that currently owns Win32 keyboard focus resets the thread's
            // `GetFocus()` to `NULL`, black-holing subsequent keystrokes until a mouse click.
            // Evacuate focus back to the active top-level GPUI window before `SW_HIDE`.
            let focused = GetFocus();
            if !focused.is_null() && (focused == hwnd || IsChild(hwnd, focused) != 0) {
                let active = GetActiveWindow();
                if is_top_level_gpui_window(active) {
                    SetFocus(active);
                }
            }
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            if (style & vetra_core::num::u32_to_isize(WS_VISIBLE)) != 0 {
                ShowWindow(hwnd, SW_HIDE);
            }
            let _ = EnableWindow(hwnd, 0);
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
                rect.width.max(1).cast_signed(),
                rect.height.max(1).cast_signed(),
                flags,
            );
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let is_vis = (style & vetra_core::num::u32_to_isize(WS_VISIBLE)) != 0;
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
pub(crate) fn pump_main_thread_messages_once() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, PeekMessageW, TranslateMessage,
    };
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while PeekMessageW(&raw mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&raw const msg);
            DispatchMessageW(&raw const msg);
        }
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn destroy_child_hwnds(hwnds: Vec<usize>) {
    for raw in hwnds {
        let hwnd = raw as HWND;
        if !hwnd.is_null() {
            unsafe {
                if IsWindow(hwnd) != 0 {
                    let focused = GetFocus();
                    if !focused.is_null() && (focused == hwnd || IsChild(hwnd, focused) != 0) {
                        let active = GetActiveWindow();
                        if is_top_level_gpui_window(active) {
                            SetFocus(active);
                        }
                    }
                    ShowWindow(hwnd, SW_HIDE);
                    DestroyWindow(hwnd);
                }
            }
        }
    }
}

pub(crate) fn current_active_registered_host_hwnd(hosts: &[HostFocusSnapshot]) -> Option<usize> {
    #[cfg(target_os = "windows")]
    {
        let active = unsafe { GetActiveWindow() } as usize;
        (active != 0 && hosts.iter().any(|h| h.host_hwnd == active)).then_some(active)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = hosts;
        None
    }
}

pub(crate) fn reconcile_win32_host_focus(
    pre_active_host: Option<usize>,
    hosts: &[HostFocusSnapshot],
) {
    #[cfg(target_os = "windows")]
    {
        if hosts.is_empty() || is_background_test_mode() {
            return;
        }
        unsafe {
            if let Some(prev_raw) = pre_active_host {
                let prev_hwnd = prev_raw as HWND;
                let cur_active = GetActiveWindow() as usize;
                if cur_active != prev_raw && IsWindow(prev_hwnd) != 0 {
                    let switched_to_other_host = cur_active != 0
                        && hosts.iter().any(|h| h.host_hwnd == cur_active)
                        && !had_recent_child_pointer_down_in_host(cur_active);
                    let lost_active_while_app_foreground = if cur_active == 0 {
                        let fg = GetForegroundWindow();
                        let mut fg_pid = 0u32;
                        if !fg.is_null() {
                            let _ = GetWindowThreadProcessId(fg, &raw mut fg_pid);
                        }
                        !fg.is_null() && fg_pid == std::process::id()
                    } else {
                        false
                    };
                    if switched_to_other_host || lost_active_while_app_foreground {
                        tracing::debug!(
                            prev_host_hwnd = prev_raw,
                            cur_active_hwnd = cur_active,
                            "Restoring active GPUI host window after unauthorized CEF activation"
                        );
                        SetActiveWindow(prev_hwnd);
                    }
                }
            }

            let cur_active = GetActiveWindow() as usize;
            let Some(host) = hosts
                .iter()
                .find(|h| h.host_hwnd != 0 && h.host_hwnd == cur_active)
            else {
                return;
            };
            let host_hwnd = host.host_hwnd as HWND;
            if IsWindow(host_hwnd) == 0 {
                return;
            }
            let focused = GetFocus();
            if host.host_claims_focus {
                if focused != host_hwnd {
                    tracing::debug!(
                        host_hwnd = host.host_hwnd,
                        prev_focus = focused as usize,
                        "Reclaimed Win32 keyboard focus for GPUI host window"
                    );
                    SetFocus(host_hwnd);
                }
            } else if let Some(act_cef_raw) = host.active_browser_hwnd {
                let act_cef = act_cef_raw as HWND;
                if !focused.is_null()
                    && focused != host_hwnd
                    && focused != act_cef
                    && IsChild(host_hwnd, focused) != 0
                    && (IsWindow(act_cef) == 0 || IsChild(act_cef, focused) == 0)
                {
                    if IsWindow(act_cef) != 0 && is_hwnd_self_visible(act_cef_raw) {
                        SetFocus(act_cef);
                    } else {
                        SetFocus(host_hwnd);
                    }
                }
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (pre_active_host, hosts);
    }
}

pub(crate) fn reconcile_main_thread_claimed_focus(hosts: &[HostFocusSnapshot]) {
    #[cfg(target_os = "windows")]
    {
        if hosts.is_empty() || is_background_test_mode() {
            return;
        }
        unsafe {
            let cur_active = GetActiveWindow() as usize;
            let Some(host) = hosts
                .iter()
                .find(|h| h.host_hwnd != 0 && h.host_hwnd == cur_active && h.host_claims_focus)
            else {
                return;
            };
            let host_hwnd = host.host_hwnd as HWND;
            if IsWindow(host_hwnd) != 0 && GetFocus() != host_hwnd {
                tracing::debug!(
                    host_hwnd = host.host_hwnd,
                    "Reclaimed Win32 keyboard focus on GPUI main thread"
                );
                SetFocus(host_hwnd);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = hosts;
    }
}
#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::configure_child_window_style;
    use cef::WindowInfo;
    use windows_sys::Win32::UI::WindowsAndMessaging::{WS_CLIPSIBLINGS, WS_DISABLED, WS_VISIBLE};

    #[test]
    fn configure_child_window_style_disables_inactive_tabs() {
        let mut bg = WindowInfo {
            style: WS_VISIBLE | WS_CLIPSIBLINGS,
            ..Default::default()
        };
        configure_child_window_style(&mut bg, false);
        assert_eq!(bg.style & WS_VISIBLE, 0);
        assert_eq!(bg.style & WS_CLIPSIBLINGS, 0);
        assert_ne!(
            bg.style & WS_DISABLED,
            0,
            "background CEF child HWND must start WS_DISABLED so Chromium SetFocus cannot activate its parent window"
        );

        let mut fg = WindowInfo {
            style: WS_VISIBLE | WS_CLIPSIBLINGS,
            ..Default::default()
        };
        configure_child_window_style(&mut fg, true);
        assert_ne!(fg.style & WS_VISIBLE, 0);
        assert_eq!(fg.style & WS_CLIPSIBLINGS, 0);
        assert_eq!(fg.style & WS_DISABLED, 0);
    }
}
