use crate::state::SharedState;
use cef::{Browser, WindowInfo};
use std::sync::{Mutex, Weak};
use vetra_engine::ViewportRect;

#[cfg(target_os = "windows")]
use cef::{ImplBrowser, ImplBrowserHost, ImplRunContextMenuCallback};
#[cfg(target_os = "windows")]
use std::cell::{Cell, RefCell};
#[cfg(target_os = "windows")]
use std::time::{Duration, Instant};
#[cfg(target_os = "windows")]
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
#[cfg(target_os = "windows")]
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetActiveWindow, GetFocus, GetKeyState, SetFocus, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT,
    VK_MENU, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_SHIFT,
};
#[cfg(target_os = "windows")]
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DestroyWindow, GWL_STYLE, GetClassNameW, GetWindowLongPtrW,
    GetWindowThreadProcessId, HC_ACTION, HHOOK, HWND_TOP, IsChild, IsWindow, MSG, PM_REMOVE,
    PostMessageW, SW_HIDE, SW_SHOWNA, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOCOPYBITS,
    SWP_NOZORDER, SetParent, SetWindowLongPtrW, SetWindowPos, SetWindowsHookExW, ShowWindow,
    UnhookWindowsHookEx, WH_GETMESSAGE, WM_CHAR, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONUP, WM_MBUTTONUP,
    WM_NULL, WM_RBUTTONDOWN, WM_SYSCHAR, WM_SYSKEYDOWN, WM_SYSKEYUP, WS_CHILD, WS_CLIPSIBLINGS,
    WS_VISIBLE,
};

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

#[cfg(target_os = "windows")]
const MK_SHIFT_FLAG: usize = 0x0004;
#[cfg(target_os = "windows")]
const MK_CONTROL_FLAG: usize = 0x0008;
#[cfg(target_os = "windows")]
const RECENT_MOUSE_CLICK_MAX_AGE: Duration = Duration::from_secs(2);

#[cfg(target_os = "windows")]
type DeferredKeyMsg = (usize, u32, WPARAM, LPARAM);

#[cfg(target_os = "windows")]
thread_local! {
    static MOUSE_GESTURE_HOOK: Cell<isize> = const { Cell::new(0) };
    static LAST_MOUSE_CLICK: Cell<Option<(usize, RecordedMouseGesture, Instant)>> = const { Cell::new(None) };
    static CONTEXT_MENU_SHARED_STATE: RefCell<Option<Weak<Mutex<SharedState>>>> = const { RefCell::new(None) };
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
unsafe extern "system" fn mouse_gesture_getmsg_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code == HC_ACTION as i32 && (wparam as u32 & PM_REMOVE) != 0 && lparam != 0 {
        let msg = unsafe { &*(lparam as *const MSG) };
        if msg.message == WM_LBUTTONUP || msg.message == WM_MBUTTONUP {
            let is_middle = msg.message == WM_MBUTTONUP;
            let bg_test = is_background_test_mode();
            let ctrl = (msg.wParam & MK_CONTROL_FLAG) != 0
                || (!bg_test && unsafe { GetKeyState(VK_CONTROL as i32) } < 0);
            let shift = (msg.wParam & MK_SHIFT_FLAG) != 0
                || (!bg_test && unsafe { GetKeyState(VK_SHIFT as i32) } < 0);
            LAST_MOUSE_CLICK.with(|slot| {
                slot.set(Some((
                    msg.hwnd as usize,
                    RecordedMouseGesture {
                        is_middle,
                        ctrl,
                        shift,
                    },
                    Instant::now(),
                )));
            });
        } else if msg.message == WM_RBUTTONDOWN && !msg.hwnd.is_null() {
            let style = unsafe { GetWindowLongPtrW(msg.hwnd, GWL_STYLE) };
            if (style & (WS_CHILD as isize)) != 0 {
                let shared = CONTEXT_MENU_SHARED_STATE
                    .with(|slot| slot.borrow().as_ref().and_then(Weak::upgrade));
                if let Some(shared) = shared {
                    let stale = shared.try_lock().ok().map(|mut state| {
                        state
                            .active_context_menus
                            .drain()
                            .map(|(_, m)| m)
                            .collect::<Vec<_>>()
                    });
                    if let Some(menus) = stale {
                        for menu in menus {
                            menu.callback.cancel();
                        }
                    }
                }
            }
        } else if matches!(
            msg.message,
            WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP | WM_CHAR | WM_SYSCHAR
        ) {
            if msg.message == WM_KEYDOWN || msg.message == WM_SYSKEYDOWN {
                let vk = msg.wParam as u16;
                if !is_modifier_vk(vk) {
                    LAST_MOUSE_CLICK.with(|slot| slot.set(None));
                }
            }
            if IN_CEF_MESSAGE_LOOP_WORK.with(Cell::get) && is_top_level_gpui_window(msg.hwnd) {
                DEFERRED_GPUI_KEY_MSGS.with(|slot| {
                    slot.borrow_mut().push((
                        msg.hwnd as usize,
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

pub(crate) fn ensure_mouse_gesture_hook(
    anchor: cef::sys::cef_window_handle_t,
    shared: Weak<Mutex<SharedState>>,
) {
    #[cfg(target_os = "windows")]
    {
        CONTEXT_MENU_SHARED_STATE.with(|slot| {
            *slot.borrow_mut() = Some(shared);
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
        let _ = (anchor, shared);
    }
}

pub(crate) fn uninstall_mouse_gesture_hook() {
    #[cfg(target_os = "windows")]
    {
        let raw = MOUSE_GESTURE_HOOK.with(|slot| slot.replace(0));
        LAST_MOUSE_CLICK.with(|slot| slot.set(None));
        CONTEXT_MENU_SHARED_STATE.with(|slot| {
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

pub(crate) fn take_recent_mouse_gesture_for_browser(
    browser: Option<&Browser>,
) -> Option<RecordedMouseGesture> {
    #[cfg(target_os = "windows")]
    {
        let browser = browser?;
        let cef_hwnd = browser_child_hwnd(browser)?;
        LAST_MOUSE_CLICK.with(|slot| {
            let (raw_hwnd, gesture, at) = slot.get()?;
            if at.elapsed() > RECENT_MOUSE_CLICK_MAX_AGE {
                slot.set(None);
                return None;
            }
            let click_hwnd = raw_hwnd as HWND;
            if click_hwnd == cef_hwnd || unsafe { IsChild(cef_hwnd, click_hwnd) } != 0 {
                slot.set(None);
                Some(gesture)
            } else {
                None
            }
        })
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = browser;
        None
    }
}
