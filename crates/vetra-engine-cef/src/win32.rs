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
            gui.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
            if unsafe { GetGUIThreadInfo(tid, &mut gui) } != 0 {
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
            if (style & (WS_VISIBLE as isize)) != 0 {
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
pub(crate) fn pump_main_thread_messages_once() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, PeekMessageW, TranslateMessage,
    };
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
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
                            let _ = GetWindowThreadProcessId(fg, &mut fg_pid);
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

#[cfg(target_os = "windows")]
const MK_SHIFT_FLAG: usize = 0x0004;
#[cfg(target_os = "windows")]
const MK_CONTROL_FLAG: usize = 0x0008;
#[cfg(target_os = "windows")]
const RECENT_MOUSE_CLICK_MAX_AGE: Duration = Duration::from_secs(2);
#[cfg(target_os = "windows")]
const RECENT_CHILD_POINTER_DOWN_MAX_AGE: Duration = Duration::from_millis(350);

#[cfg(target_os = "windows")]
type DeferredKeyMsg = (usize, u32, WPARAM, LPARAM);

#[cfg(target_os = "windows")]
static LAST_MOUSE_CLICK: Mutex<Option<(usize, RecordedMouseGesture, Instant)>> = Mutex::new(None);
#[cfg(target_os = "windows")]
static LAST_CHILD_POINTER_DOWN: Mutex<Option<(usize, Instant)>> = Mutex::new(None);
#[cfg(target_os = "windows")]
static RECENT_CTRL_WHEEL: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "windows")]
thread_local! {
    static MOUSE_GESTURE_HOOK: Cell<isize> = const { Cell::new(0) };
    static CONTEXT_MENU_SHARED_STATE: RefCell<Option<Weak<Mutex<SharedState>>>> = const { RefCell::new(None) };
    static CONTEXT_MENU_PUMP_WAKE: RefCell<Option<PumpWakeSlot>> = const { RefCell::new(None) };
    static IN_CEF_MESSAGE_LOOP_WORK: Cell<bool> = const { Cell::new(false) };
    static DEFERRED_GPUI_KEY_MSGS: RefCell<Vec<DeferredKeyMsg>> = const { RefCell::new(Vec::new()) };
}

#[cfg(target_os = "windows")]
fn is_top_level_gpui_window(hwnd: HWND) -> bool {
    if hwnd.is_null() {
        return false;
    }
    let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) };
    if (style & (WS_CHILD as isize)) != 0 {
        return false;
    }
    const ZED_WINDOW_UTF16: &[u16] = &[
        b'Z' as u16,
        b'e' as u16,
        b'd' as u16,
        b':' as u16,
        b':' as u16,
        b'W' as u16,
        b'i' as u16,
        b'n' as u16,
        b'd' as u16,
        b'o' as u16,
        b'w' as u16,
    ];
    let mut buf = [0u16; 16];
    let len = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    len as usize == ZED_WINDOW_UTF16.len() && &buf[..ZED_WINDOW_UTF16.len()] == ZED_WINDOW_UTF16
}

/// Guards `cef::do_message_loop_work()` so keyboard messages (`WM_KEYDOWN`/`WM_SYSKEYDOWN` and
/// paired `WM_KEYUP`/`WM_CHAR`) targeting top-level GPUI `Zed::Window` HWNDs are not swallowed by
/// Chromium's nested `PeekMessageW -> DispatchMessageW` loop (which skips
/// `gpui_platform_windows::translate_accelerator`, where GPUI dispatches all `KeyDownEvent`s).
pub(crate) struct CefMessageLoopKeyGuard;

impl CefMessageLoopKeyGuard {
    pub(crate) fn enter() -> Self {
        #[cfg(target_os = "windows")]
        IN_CEF_MESSAGE_LOOP_WORK.with(|flag| flag.set(true));
        Self
    }
}

impl Drop for CefMessageLoopKeyGuard {
    fn drop(&mut self) {
        #[cfg(target_os = "windows")]
        {
            IN_CEF_MESSAGE_LOOP_WORK.with(|flag| flag.set(false));
            let queued =
                DEFERRED_GPUI_KEY_MSGS.with(|slot| std::mem::take(&mut *slot.borrow_mut()));
            for (raw_hwnd, message, wparam, lparam) in queued {
                let hwnd = raw_hwnd as HWND;
                unsafe {
                    if IsWindow(hwnd) != 0 {
                        let _ = PostMessageW(hwnd, message, wparam, lparam);
                    }
                }
            }
        }
    }
}

#[cfg(target_os = "windows")]
const fn is_modifier_vk(vk: u16) -> bool {
    matches!(
        vk,
        VK_SHIFT
            | VK_LSHIFT
            | VK_RSHIFT
            | VK_CONTROL
            | VK_LCONTROL
            | VK_RCONTROL
            | VK_MENU
            | VK_LMENU
            | VK_RMENU
    )
}

#[cfg(target_os = "windows")]
fn is_background_test_mode() -> bool {
    static BG_TEST: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *BG_TEST.get_or_init(|| {
        std::env::var_os("VETRA_TEST_BACKGROUND").is_some_and(|v| v == "1" || v == "true")
    })
}

#[cfg(target_os = "windows")]
fn raw_handle_hwnd(handle: Option<raw_window_handle::RawWindowHandle>) -> Option<HWND> {
    let raw_window_handle::RawWindowHandle::Win32(h) = handle? else {
        return None;
    };
    let hwnd = h.hwnd.get() as HWND;
    (!hwnd.is_null() && unsafe { IsWindow(hwnd) != 0 }).then_some(hwnd)
}

#[cfg(target_os = "windows")]
fn resolve_claiming_gpui_host_for_child(child_hwnd: HWND) -> Option<HWND> {
    if child_hwnd.is_null() {
        return None;
    }
    let shared =
        CONTEXT_MENU_SHARED_STATE.with(|slot| slot.borrow().as_ref().and_then(Weak::upgrade))?;
    let state = shared.try_lock().ok()?;
    for host in state.hosts.values() {
        if host_should_hold_win32_focus(host.active_tab, host.chrome_claims_focus)
            && let Some(host_hwnd) = raw_handle_hwnd(host.handle)
            && unsafe { IsChild(host_hwnd, child_hwnd) != 0 }
        {
            return Some(host_hwnd);
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn had_recent_child_pointer_down_in_host(host_raw: usize) -> bool {
    if host_raw == 0 {
        return false;
    }
    let host_hwnd = host_raw as HWND;
    let Ok(slot) = LAST_CHILD_POINTER_DOWN.lock() else {
        return false;
    };
    let Some((click_raw, at)) = *slot else {
        return false;
    };
    if at.elapsed() > RECENT_CHILD_POINTER_DOWN_MAX_AGE {
        return false;
    }
    let click_hwnd = click_raw as HWND;
    click_hwnd == host_hwnd || unsafe { IsChild(host_hwnd, click_hwnd) != 0 }
}

pub(crate) fn take_recent_child_pointer_down_for_browser(browser: Option<&Browser>) -> bool {
    #[cfg(target_os = "windows")]
    {
        let Some(browser) = browser else {
            return false;
        };
        let Some(cef_hwnd) = browser_child_hwnd(browser) else {
            return false;
        };
        let Ok(mut slot) = LAST_CHILD_POINTER_DOWN.lock() else {
            return false;
        };
        let Some((click_raw, at)) = *slot else {
            return false;
        };
        if at.elapsed() > RECENT_CHILD_POINTER_DOWN_MAX_AGE {
            *slot = None;
            return false;
        }
        let click_hwnd = click_raw as HWND;
        if click_hwnd == cef_hwnd || unsafe { IsChild(cef_hwnd, click_hwnd) != 0 } {
            *slot = None;
            true
        } else {
            false
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = browser;
        false
    }
}

#[cfg(target_os = "windows")]
fn sanitize_background_test_thread_modifiers(msg: &MSG) {
    thread_local! {
        static BG_SYNTHETIC_MODS: Cell<u8> = const { Cell::new(0) };
    }

    unsafe fn apply_thread_modifiers(shift: bool, ctrl: bool, alt: bool) {
        let mut kb = [0u8; 256];
        if unsafe { GetKeyboardState(kb.as_mut_ptr()) } == 0 {
            return;
        }
        let s = if shift { 0x80 } else { 0 };
        let c = if ctrl { 0x80 } else { 0 };
        let a = if alt { 0x80 } else { 0 };
        for vk in [VK_SHIFT as usize, VK_LSHIFT as usize, VK_RSHIFT as usize] {
            kb[vk] = s;
        }
        for vk in [
            VK_CONTROL as usize,
            VK_LCONTROL as usize,
            VK_RCONTROL as usize,
        ] {
            kb[vk] = c;
        }
        for vk in [VK_MENU as usize, VK_LMENU as usize, VK_RMENU as usize] {
            kb[vk] = a;
        }
        unsafe {
            let _ = SetKeyboardState(kb.as_ptr());
        }
    }

    match msg.message {
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MBUTTONDOWN | WM_MBUTTONUP | WM_RBUTTONDOWN
        | WM_RBUTTONUP | WM_MOUSEMOVE | WM_MOUSEWHEEL => {
            let shift = (msg.wParam & MK_SHIFT_FLAG) != 0;
            let ctrl = (msg.wParam & MK_CONTROL_FLAG) != 0;
            let alt = (BG_SYNTHETIC_MODS.with(Cell::get) & 0x04) != 0;
            unsafe {
                apply_thread_modifiers(shift, ctrl, alt);
            }
        }
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP => {
            let down = matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN);
            let vk = msg.wParam as u16;
            let bit = if vk == VK_SHIFT || vk == VK_LSHIFT || vk == VK_RSHIFT {
                0x01
            } else if vk == VK_CONTROL || vk == VK_LCONTROL || vk == VK_RCONTROL {
                0x02
            } else if vk == VK_MENU || vk == VK_LMENU || vk == VK_RMENU {
                0x04
            } else {
                0
            };
            let mods = BG_SYNTHETIC_MODS.with(|cell| {
                let mut cur = cell.get();
                if bit != 0 {
                    if down {
                        cur |= bit;
                    } else {
                        cur &= !bit;
                    }
                    cell.set(cur);
                }
                cur
            });
            unsafe {
                apply_thread_modifiers((mods & 0x01) != 0, (mods & 0x02) != 0, (mods & 0x04) != 0);
            }
        }
        _ => {}
    }
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn mouse_gesture_getmsg_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code == HC_ACTION as i32 && (wparam as u32 & PM_REMOVE) != 0 && lparam != 0 {
        let msg = unsafe { &*(lparam as *const MSG) };
        if is_background_test_mode() {
            sanitize_background_test_thread_modifiers(msg);
        }
        if msg.message == WM_LBUTTONUP || msg.message == WM_MBUTTONUP {
            let is_middle = msg.message == WM_MBUTTONUP;
            let bg_test = is_background_test_mode();
            let ctrl = (msg.wParam & MK_CONTROL_FLAG) != 0
                || (!bg_test && unsafe { GetKeyState(VK_CONTROL as i32) } < 0);
            let shift = (msg.wParam & MK_SHIFT_FLAG) != 0
                || (!bg_test && unsafe { GetKeyState(VK_SHIFT as i32) } < 0);
            if let Ok(mut slot) = LAST_MOUSE_CLICK.lock() {
                *slot = Some((
                    msg.hwnd as usize,
                    RecordedMouseGesture {
                        is_middle,
                        ctrl,
                        shift,
                    },
                    Instant::now(),
                ));
            }
        } else if matches!(
            msg.message,
            WM_LBUTTONDOWN | WM_MBUTTONDOWN | WM_RBUTTONDOWN
        ) && !msg.hwnd.is_null()
        {
            let style = unsafe { GetWindowLongPtrW(msg.hwnd, GWL_STYLE) };
            if (style & (WS_CHILD as isize)) != 0 {
                if let Ok(mut slot) = LAST_CHILD_POINTER_DOWN.lock() {
                    *slot = Some((msg.hwnd as usize, Instant::now()));
                }
                let shared = CONTEXT_MENU_SHARED_STATE
                    .with(|slot| slot.borrow().as_ref().and_then(Weak::upgrade));
                if let Some(shared) = shared {
                    let mut notify_focus = false;
                    let stale = shared.try_lock().ok().map(|mut state| {
                        let menus = if msg.message == WM_RBUTTONDOWN {
                            state
                                .active_context_menus
                                .drain()
                                .map(|(_, m)| m)
                                .collect::<Vec<_>>()
                        } else {
                            Vec::new()
                        };
                        for host in state.hosts.values_mut() {
                            if let Some(act_tab) = host.active_tab
                                && host.chrome_claims_focus
                                && let Some(host_hwnd) = raw_handle_hwnd(host.handle)
                                && unsafe { IsChild(host_hwnd, msg.hwnd) != 0 }
                            {
                                host.chrome_claims_focus = false;
                                host.events.push(vetra_engine::EngineEvent::WebViewFocused {
                                    tab_id: act_tab,
                                });
                                notify_focus = true;
                                break;
                            }
                        }
                        menus
                    });
                    if let Some(menus) = stale {
                        for menu in menus {
                            menu.callback.cancel();
                        }
                    }
                    if notify_focus {
                        CONTEXT_MENU_PUMP_WAKE.with(|slot| {
                            if let Some(ref wake) = *slot.borrow() {
                                notify_pump_wake_ui(wake);
                            }
                        });
                    }
                }
            }
        } else if msg.message == WM_MOUSEWHEEL && !msg.hwnd.is_null() {
            let bg_test = is_background_test_mode();
            let ctrl = (msg.wParam & MK_CONTROL_FLAG) != 0
                || (!bg_test && unsafe { GetKeyState(VK_CONTROL as i32) } < 0);
            if ctrl {
                let style = unsafe { GetWindowLongPtrW(msg.hwnd, GWL_STYLE) };
                if (style & (WS_CHILD as isize)) != 0 {
                    RECENT_CTRL_WHEEL.store(true, Ordering::Release);
                    let ui_sched = CONTEXT_MENU_SHARED_STATE
                        .with(|slot| slot.borrow().as_ref().and_then(Weak::upgrade))
                        .and_then(|shared| {
                            shared
                                .try_lock()
                                .ok()
                                .and_then(|state| state.ui_work_scheduler())
                        });
                    trigger_ui_work(ui_sched);
                }
            }
        } else if matches!(
            msg.message,
            WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP | WM_CHAR | WM_SYSCHAR
        ) {
            if msg.message == WM_KEYDOWN || msg.message == WM_SYSKEYDOWN {
                let vk = msg.wParam as u16;
                if !is_modifier_vk(vk)
                    && let Ok(mut slot) = LAST_MOUSE_CLICK.lock()
                {
                    *slot = None;
                }
            }
            let mut target_hwnd = msg.hwnd;
            if !target_hwnd.is_null() && !is_top_level_gpui_window(target_hwnd) {
                let style = unsafe { GetWindowLongPtrW(target_hwnd, GWL_STYLE) };
                if (style & (WS_CHILD as isize)) != 0
                    && let Some(host_hwnd) = resolve_claiming_gpui_host_for_child(target_hwnd)
                {
                    let child_tid =
                        unsafe { GetWindowThreadProcessId(target_hwnd, std::ptr::null_mut()) };
                    let host_tid =
                        unsafe { GetWindowThreadProcessId(host_hwnd, std::ptr::null_mut()) };
                    let msg_mut = unsafe { &mut *(lparam as *mut MSG) };
                    if child_tid != 0 && host_tid != 0 && child_tid != host_tid {
                        // In `multi_threaded_message_loop` mode, `host_hwnd` belongs to GPUI's
                        // main thread while this hook runs on `TID_UI`; post cross-thread instead
                        // of rewriting `msg.hwnd` in place (which would dispatch GPUI's wndproc on
                        // the wrong thread).
                        unsafe {
                            let _ = PostMessageW(host_hwnd, msg.message, msg.wParam, msg.lParam);
                        }
                        msg_mut.message = WM_NULL;
                        return unsafe {
                            CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
                        };
                    }
                    msg_mut.hwnd = host_hwnd;
                    target_hwnd = host_hwnd;
                    if !IN_CEF_MESSAGE_LOOP_WORK.with(Cell::get) {
                        unsafe {
                            if GetActiveWindow() == host_hwnd && GetFocus() != host_hwnd {
                                SetFocus(host_hwnd);
                            }
                        }
                    }
                }
            }
            if IN_CEF_MESSAGE_LOOP_WORK.with(Cell::get) && is_top_level_gpui_window(target_hwnd) {
                DEFERRED_GPUI_KEY_MSGS.with(|slot| {
                    slot.borrow_mut().push((
                        target_hwnd as usize,
                        msg.message,
                        msg.wParam,
                        msg.lParam,
                    ));
                });
                let msg_mut = unsafe { &mut *(lparam as *mut MSG) };
                msg_mut.message = WM_NULL;
            }
        }
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn bg_test_getmsg_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code == HC_ACTION as i32 && (wparam as u32 & PM_REMOVE) != 0 && lparam != 0 {
        let msg = unsafe { &*(lparam as *const MSG) };
        sanitize_background_test_thread_modifiers(msg);
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

pub(crate) fn ensure_cef_thread_mouse_gesture_hook(
    shared: Weak<Mutex<SharedState>>,
    pump_wake: PumpWakeSlot,
) {
    #[cfg(target_os = "windows")]
    {
        CONTEXT_MENU_SHARED_STATE.with(|slot| {
            *slot.borrow_mut() = Some(shared);
        });
        CONTEXT_MENU_PUMP_WAKE.with(|slot| {
            *slot.borrow_mut() = Some(pump_wake);
        });
        if MOUSE_GESTURE_HOOK.with(Cell::get) != 0 {
            return;
        }
        let tid = unsafe { GetCurrentThreadId() };
        if tid != 0 {
            let hook = unsafe {
                SetWindowsHookExW(
                    WH_GETMESSAGE,
                    Some(mouse_gesture_getmsg_proc),
                    std::ptr::null_mut(),
                    tid,
                )
            };
            if !hook.is_null() {
                MOUSE_GESTURE_HOOK.with(|slot| slot.set(hook as isize));
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (shared, pump_wake);
    }
}

pub(crate) fn ensure_main_thread_bg_test_hook() {
    #[cfg(target_os = "windows")]
    {
        if !is_background_test_mode() || MOUSE_GESTURE_HOOK.with(Cell::get) != 0 {
            return;
        }
        let tid = unsafe { GetCurrentThreadId() };
        if tid != 0 {
            let hook = unsafe {
                SetWindowsHookExW(
                    WH_GETMESSAGE,
                    Some(bg_test_getmsg_proc),
                    std::ptr::null_mut(),
                    tid,
                )
            };
            if !hook.is_null() {
                MOUSE_GESTURE_HOOK.with(|slot| slot.set(hook as isize));
            }
        }
    }
}

pub(crate) fn ensure_mouse_gesture_hook(
    anchor: cef::sys::cef_window_handle_t,
    shared: Weak<Mutex<SharedState>>,
    pump_wake: PumpWakeSlot,
) {
    #[cfg(target_os = "windows")]
    {
        CONTEXT_MENU_SHARED_STATE.with(|slot| {
            *slot.borrow_mut() = Some(shared);
        });
        CONTEXT_MENU_PUMP_WAKE.with(|slot| {
            *slot.borrow_mut() = Some(pump_wake);
        });
        let hwnd = anchor.0 as HWND;
        if hwnd.is_null() || MOUSE_GESTURE_HOOK.with(Cell::get) != 0 {
            return;
        }
        let tid = unsafe { GetWindowThreadProcessId(hwnd, std::ptr::null_mut()) };
        if tid != 0 {
            let hook = unsafe {
                SetWindowsHookExW(
                    WH_GETMESSAGE,
                    Some(mouse_gesture_getmsg_proc),
                    std::ptr::null_mut(),
                    tid,
                )
            };
            if !hook.is_null() {
                MOUSE_GESTURE_HOOK.with(|slot| slot.set(hook as isize));
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (anchor, shared, pump_wake);
    }
}

pub(crate) fn uninstall_mouse_gesture_hook() {
    #[cfg(target_os = "windows")]
    {
        let raw = MOUSE_GESTURE_HOOK.with(|slot| slot.replace(0));
        if let Ok(mut slot) = LAST_MOUSE_CLICK.lock() {
            *slot = None;
        }
        if let Ok(mut slot) = LAST_CHILD_POINTER_DOWN.lock() {
            *slot = None;
        }
        RECENT_CTRL_WHEEL.store(false, Ordering::Release);
        CONTEXT_MENU_SHARED_STATE.with(|slot| {
            *slot.borrow_mut() = None;
        });
        CONTEXT_MENU_PUMP_WAKE.with(|slot| {
            *slot.borrow_mut() = None;
        });
        IN_CEF_MESSAGE_LOOP_WORK.with(|flag| flag.set(false));
        DEFERRED_GPUI_KEY_MSGS.with(|slot| slot.borrow_mut().clear());
        if raw != 0 {
            unsafe {
                let _ = UnhookWindowsHookEx(raw as HHOOK);
            }
        }
    }
}

pub(crate) fn take_recent_ctrl_wheel() -> bool {
    #[cfg(target_os = "windows")]
    {
        RECENT_CTRL_WHEEL.swap(false, Ordering::AcqRel)
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

pub(crate) fn take_recent_mouse_gesture_for_browser(
    browser: Option<&Browser>,
) -> Option<RecordedMouseGesture> {
    #[cfg(target_os = "windows")]
    {
        let browser = browser?;
        let cef_hwnd = browser_child_hwnd(browser)?;
        let mut slot = LAST_MOUSE_CLICK.lock().ok()?;
        let (raw_hwnd, gesture, at) = (*slot)?;
        if at.elapsed() > RECENT_MOUSE_CLICK_MAX_AGE {
            *slot = None;
            return None;
        }
        let click_hwnd = raw_hwnd as HWND;
        if click_hwnd == cef_hwnd || unsafe { IsChild(cef_hwnd, click_hwnd) } != 0 {
            *slot = None;
            Some(gesture)
        } else {
            None
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = browser;
        None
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
