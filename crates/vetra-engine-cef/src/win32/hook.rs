use super::{
    AtomicBool, Browser, CallNextHookEx, Cell, Duration, GWL_STYLE, GetActiveWindow, GetClassNameW,
    GetCurrentThreadId, GetFocus, GetKeyState, GetKeyboardState, GetWindowLongPtrW,
    GetWindowThreadProcessId, HC_ACTION, HHOOK, HWND, ImplRunContextMenuCallback, Instant, IsChild,
    IsWindow, LPARAM, LRESULT, MSG, Mutex, Ordering, PM_REMOVE, PostMessageW, PumpWakeSlot,
    RecordedMouseGesture, RefCell, SetFocus, SetKeyboardState, SetWindowsHookExW, SharedState,
    UnhookWindowsHookEx, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_MENU, VK_RCONTROL,
    VK_RMENU, VK_RSHIFT, VK_SHIFT, WH_GETMESSAGE, WM_CHAR, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NULL,
    WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSCHAR, WM_SYSKEYDOWN, WM_SYSKEYUP, WPARAM, WS_CHILD, Weak,
    browser_child_hwnd, host_should_hold_win32_focus, notify_pump_wake_ui, trigger_ui_work,
};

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
pub(super) fn is_top_level_gpui_window(hwnd: HWND) -> bool {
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

    if hwnd.is_null() {
        return false;
    }
    let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) };
    if (style & vetra_core::num::u32_to_isize(WS_CHILD)) != 0 {
        return false;
    }
    let mut buf = [0u16; 16];
    let len = unsafe {
        GetClassNameW(
            hwnd,
            buf.as_mut_ptr(),
            vetra_core::num::usize_to_i32(buf.len()),
        )
    };
    vetra_core::num::i32_to_usize(len) == ZED_WINDOW_UTF16.len()
        && &buf[..ZED_WINDOW_UTF16.len()] == ZED_WINDOW_UTF16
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
pub(super) fn is_background_test_mode() -> bool {
    static BG_TEST: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *BG_TEST.get_or_init(|| vetra_core::is_env_flag_enabled("VETRA_TEST_BACKGROUND"))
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
fn lock_shared_bounded(
    shared: &Mutex<SharedState>,
) -> Option<std::sync::MutexGuard<'_, SharedState>> {
    if let Ok(guard) = shared.try_lock() {
        return Some(guard);
    }
    let deadline = Instant::now() + std::time::Duration::from_millis(5);
    while Instant::now() < deadline {
        std::thread::yield_now();
        if let Ok(guard) = shared.try_lock() {
            return Some(guard);
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn resolve_claiming_gpui_host_for_child(child_hwnd: HWND) -> Option<HWND> {
    if child_hwnd.is_null() {
        return None;
    }
    let shared =
        CONTEXT_MENU_SHARED_STATE.with(|slot| slot.borrow().as_ref().and_then(Weak::upgrade))?;
    let state = lock_shared_bounded(&shared)?;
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
pub(super) fn had_recent_child_pointer_down_in_host(host_raw: usize) -> bool {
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
            let vk = u16::try_from(msg.wParam & 0xFFFF).unwrap_or(0);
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
    if code == HC_ACTION.cast_signed()
        && (vetra_core::num::usize_to_u32(wparam) & PM_REMOVE) != 0
        && lparam != 0
    {
        let msg = unsafe { &*(lparam as *const MSG) };
        if is_background_test_mode() {
            sanitize_background_test_thread_modifiers(msg);
        }
        if msg.message == WM_LBUTTONUP || msg.message == WM_MBUTTONUP {
            record_mouse_gesture_button_up(msg);
        } else if matches!(
            msg.message,
            WM_LBUTTONDOWN | WM_MBUTTONDOWN | WM_RBUTTONDOWN
        ) && !msg.hwnd.is_null()
        {
            handle_child_pointer_down(msg);
        } else if msg.message == WM_MOUSEWHEEL && !msg.hwnd.is_null() {
            handle_ctrl_mouse_wheel(msg);
        } else if matches!(
            msg.message,
            WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP | WM_CHAR | WM_SYSCHAR
        ) {
            let msg_mut = unsafe { &mut *(lparam as *mut MSG) };
            route_keyboard_message_in_hook(msg_mut);
        }
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

#[cfg(target_os = "windows")]
fn record_mouse_gesture_button_up(msg: &MSG) {
    let is_middle = msg.message == WM_MBUTTONUP;
    let bg_test = is_background_test_mode();
    let ctrl = (msg.wParam & MK_CONTROL_FLAG) != 0
        || (!bg_test && unsafe { GetKeyState(i32::from(VK_CONTROL)) } < 0);
    let shift = (msg.wParam & MK_SHIFT_FLAG) != 0
        || (!bg_test && unsafe { GetKeyState(i32::from(VK_SHIFT)) } < 0);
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
}

#[cfg(target_os = "windows")]
fn handle_child_pointer_down(msg: &MSG) {
    let style = unsafe { GetWindowLongPtrW(msg.hwnd, GWL_STYLE) };
    if (style & vetra_core::num::u32_to_isize(WS_CHILD)) == 0 {
        return;
    }
    if let Ok(mut slot) = LAST_CHILD_POINTER_DOWN.lock() {
        *slot = Some((msg.hwnd as usize, Instant::now()));
    }
    let shared =
        CONTEXT_MENU_SHARED_STATE.with(|slot| slot.borrow().as_ref().and_then(Weak::upgrade));
    let Some(shared) = shared else {
        return;
    };
    let mut notify_focus = false;
    let stale_menus = lock_shared_bounded(&shared).map(|mut state| {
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
                host.events
                    .push(vetra_engine::EngineEvent::WebViewFocused { tab_id: act_tab });
                notify_focus = true;
                break;
            }
        }
        menus
    });
    if let Some(menus) = stale_menus {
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

#[cfg(target_os = "windows")]
fn handle_ctrl_mouse_wheel(msg: &MSG) {
    let bg_test = is_background_test_mode();
    let ctrl = (msg.wParam & MK_CONTROL_FLAG) != 0
        || (!bg_test && unsafe { GetKeyState(i32::from(VK_CONTROL)) } < 0);
    if !ctrl {
        return;
    }
    let style = unsafe { GetWindowLongPtrW(msg.hwnd, GWL_STYLE) };
    if (style & vetra_core::num::u32_to_isize(WS_CHILD)) == 0 {
        return;
    }
    RECENT_CTRL_WHEEL.store(true, Ordering::Release);
    let ui_sched = CONTEXT_MENU_SHARED_STATE
        .with(|slot| slot.borrow().as_ref().and_then(Weak::upgrade))
        .and_then(|shared| {
            lock_shared_bounded(&shared).and_then(|state| state.ui_work_scheduler())
        });
    trigger_ui_work(ui_sched);
}

#[cfg(target_os = "windows")]
fn route_keyboard_message_in_hook(msg_mut: &mut MSG) {
    if msg_mut.message == WM_KEYDOWN || msg_mut.message == WM_SYSKEYDOWN {
        let vk = u16::try_from(msg_mut.wParam & 0xFFFF).unwrap_or(0);
        if !is_modifier_vk(vk)
            && let Ok(mut slot) = LAST_MOUSE_CLICK.lock()
        {
            *slot = None;
        }
    }
    let mut target_hwnd = msg_mut.hwnd;
    if !target_hwnd.is_null() && !is_top_level_gpui_window(target_hwnd) {
        let style = unsafe { GetWindowLongPtrW(target_hwnd, GWL_STYLE) };
        if (style & vetra_core::num::u32_to_isize(WS_CHILD)) != 0
            && let Some(host_hwnd) = resolve_claiming_gpui_host_for_child(target_hwnd)
        {
            let child_tid = unsafe { GetWindowThreadProcessId(target_hwnd, std::ptr::null_mut()) };
            let host_tid = unsafe { GetWindowThreadProcessId(host_hwnd, std::ptr::null_mut()) };
            if child_tid != 0 && host_tid != 0 && child_tid != host_tid {
                // In `multi_threaded_message_loop` mode, `host_hwnd` belongs to GPUI's main thread
                // while this hook runs on `TID_UI`; post cross-thread instead of rewriting
                // `msg.hwnd` in place (which would dispatch GPUI's wndproc on the wrong thread).
                unsafe {
                    let _ =
                        PostMessageW(host_hwnd, msg_mut.message, msg_mut.wParam, msg_mut.lParam);
                }
                msg_mut.message = WM_NULL;
                return;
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
                msg_mut.message,
                msg_mut.wParam,
                msg_mut.lParam,
            ));
        });
        msg_mut.message = WM_NULL;
    }
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn bg_test_getmsg_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code == HC_ACTION.cast_signed()
        && (vetra_core::num::usize_to_u32(wparam) & PM_REMOVE) != 0
        && lparam != 0
    {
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
