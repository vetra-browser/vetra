use std::time::{Duration, Instant};

use super::session::VetraSession;

pub fn find_live_gpui_window_hwnd(target_pid: u32) -> windows_sys::Win32::Foundation::HWND {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowThreadProcessId,
    };
    use windows_sys::core::BOOL;

    struct SearchCtx {
        target_pid: u32,
        found_hwnd: HWND,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = unsafe { &mut *(lparam as *mut SearchCtx) };
        let mut win_pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &raw mut win_pid) };
        if win_pid == ctx.target_pid {
            let mut buf = [0u16; 64];
            let len = unsafe {
                GetClassNameW(
                    hwnd,
                    buf.as_mut_ptr(),
                    vetra_core::num::usize_to_i32(buf.len()),
                )
            };
            if len > 0 {
                let class_name =
                    String::from_utf16_lossy(&buf[..vetra_core::num::i32_to_usize(len)]);
                if class_name == "Zed::Window" {
                    ctx.found_hwnd = hwnd;
                    return 0;
                }
            }
        }
        1
    }

    let mut ctx = SearchCtx {
        target_pid,
        found_hwnd: std::ptr::null_mut(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), &raw mut ctx as isize);
    }
    assert!(
        !ctx.found_hwnd.is_null(),
        "could not locate live GPUI Zed::Window HWND for pid {target_pid}"
    );
    ctx.found_hwnd
}

#[cfg(feature = "cef")]
pub fn is_closing_or_removed_gpui_hwnd(hwnd: windows_sys::Win32::Foundation::HWND) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetPropW;

    const CLICKTHROUGH_PROP: &[u16] = &[
        b'V' as u16,
        b'e' as u16,
        b't' as u16,
        b'r' as u16,
        b'a' as u16,
        b'C' as u16,
        b'l' as u16,
        b'k' as u16,
        b'T' as u16,
        b'h' as u16,
        b'r' as u16,
        b'u' as u16,
        b'P' as u16,
        b'r' as u16,
        b'o' as u16,
        b'c' as u16,
        0,
    ];
    const REMOVED_PROP: &[u16] = &[
        b'V' as u16,
        b'e' as u16,
        b't' as u16,
        b'r' as u16,
        b'a' as u16,
        b'R' as u16,
        b'm' as u16,
        b'W' as u16,
        b'n' as u16,
        b'd' as u16,
        b'P' as u16,
        b'r' as u16,
        b'o' as u16,
        b'c' as u16,
        0,
    ];

    hwnd.is_null()
        || unsafe {
            !GetPropW(hwnd, CLICKTHROUGH_PROP.as_ptr()).is_null()
                || !GetPropW(hwnd, REMOVED_PROP.as_ptr()).is_null()
        }
}

#[cfg(feature = "cef")]
pub fn find_all_gpui_window_hwnds(target_pid: u32) -> Vec<windows_sys::Win32::Foundation::HWND> {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowThreadProcessId,
    };
    use windows_sys::core::BOOL;

    struct SearchCtx {
        target_pid: u32,
        found: Vec<HWND>,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = unsafe { &mut *(lparam as *mut SearchCtx) };
        let mut win_pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &raw mut win_pid) };
        if win_pid == ctx.target_pid {
            let mut buf = [0u16; 64];
            let len = unsafe {
                GetClassNameW(
                    hwnd,
                    buf.as_mut_ptr(),
                    vetra_core::num::usize_to_i32(buf.len()),
                )
            };
            if len > 0 {
                let class_name =
                    String::from_utf16_lossy(&buf[..vetra_core::num::i32_to_usize(len)]);
                if class_name == "Zed::Window" && !is_closing_or_removed_gpui_hwnd(hwnd) {
                    ctx.found.push(hwnd);
                }
            }
        }
        1
    }

    let mut ctx = SearchCtx {
        target_pid,
        found: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), &raw mut ctx as isize);
    }
    ctx.found
}

#[cfg(feature = "cef")]
pub fn find_secondary_gpui_window_hwnd(
    target_pid: u32,
    primary_hwnd: windows_sys::Win32::Foundation::HWND,
) -> windows_sys::Win32::Foundation::HWND {
    find_all_gpui_window_hwnds(target_pid)
        .into_iter()
        .find(|&hwnd| hwnd != primary_hwnd)
        .unwrap_or(std::ptr::null_mut())
}

#[cfg(feature = "cef")]
pub fn is_chrome_widget_win_class(class_name: &str) -> bool {
    class_name
        .strip_prefix("Chrome_WidgetWin_")
        .is_some_and(|suffix| !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(feature = "cef")]
pub fn find_cef_widget_child_hwnd(
    parent_hwnd: windows_sys::Win32::Foundation::HWND,
) -> windows_sys::Win32::Foundation::HWND {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumChildWindows, GetClassNameW, IsWindowVisible,
    };
    use windows_sys::core::BOOL;

    struct ChildSearch {
        render_hwnd: HWND,
        widget_hwnd: HWND,
    }

    unsafe extern "system" fn enum_child(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if unsafe { IsWindowVisible(hwnd) } == 0 {
            return 1;
        }
        let ctx = unsafe { &mut *(lparam as *mut ChildSearch) };
        let mut buf = [0u16; 64];
        let len = unsafe {
            GetClassNameW(
                hwnd,
                buf.as_mut_ptr(),
                vetra_core::num::usize_to_i32(buf.len()),
            )
        };
        if len > 0 {
            let class_name = String::from_utf16_lossy(&buf[..vetra_core::num::i32_to_usize(len)]);
            if class_name == "Chrome_RenderWidgetHostHWND" {
                ctx.render_hwnd = hwnd;
                return 0;
            }
            if is_chrome_widget_win_class(&class_name) && ctx.widget_hwnd.is_null() {
                ctx.widget_hwnd = hwnd;
            }
        }
        1
    }

    let mut ctx = ChildSearch {
        render_hwnd: std::ptr::null_mut(),
        widget_hwnd: std::ptr::null_mut(),
    };
    unsafe {
        let _ = EnumChildWindows(parent_hwnd, Some(enum_child), &raw mut ctx as isize);
    }
    if ctx.render_hwnd.is_null() {
        ctx.widget_hwnd
    } else {
        ctx.render_hwnd
    }
}

#[cfg(feature = "cef")]
pub fn describe_child_hwnds(parent_hwnd: windows_sys::Win32::Foundation::HWND) -> String {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumChildWindows, GWL_STYLE, GetClassNameW, GetParent, GetWindowLongPtrW, IsWindowVisible,
        WS_VISIBLE,
    };
    use windows_sys::core::BOOL;

    unsafe extern "system" fn dump_child(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let out = unsafe { &mut *(lparam as *mut Vec<String>) };
        let mut buf = [0u16; 64];
        let len = unsafe {
            GetClassNameW(
                hwnd,
                buf.as_mut_ptr(),
                vetra_core::num::usize_to_i32(buf.len()),
            )
        };
        let cls = if len > 0 {
            String::from_utf16_lossy(&buf[..vetra_core::num::i32_to_usize(len)])
        } else {
            "?".to_string()
        };
        let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) };
        let self_vis = (style & vetra_core::num::u32_to_isize(WS_VISIBLE)) != 0;
        let win_vis = unsafe { IsWindowVisible(hwnd) } != 0;
        let parent = unsafe { GetParent(hwnd) };
        let (cw, ch) = client_dims(hwnd);
        out.push(format!(
            "{hwnd:?}(cls={cls},parent={parent:?},self_vis={self_vis},win_vis={win_vis},dims={cw}x{ch})"
        ));
        1
    }

    let mut children: Vec<String> = Vec::new();
    unsafe {
        let _ = EnumChildWindows(parent_hwnd, Some(dump_child), &raw mut children as isize);
    }
    children.join(", ")
}

pub fn read_window_title(hwnd: windows_sys::Win32::Foundation::HWND) -> String {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowTextLengthW, GetWindowTextW};

    let len = unsafe { GetWindowTextLengthW(hwnd) };
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; vetra_core::num::i32_to_usize(len) + 1];
    let copied = unsafe {
        GetWindowTextW(
            hwnd,
            buf.as_mut_ptr(),
            vetra_core::num::usize_to_i32(buf.len()),
        )
    };
    if copied <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..vetra_core::num::i32_to_usize(copied)])
}

pub fn assert_live_gpui_window_has_icon_and_title(target_pid: u32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GCLP_HICON, GCLP_HICONSM, GetClassLongPtrW};

    let hwnd = find_live_gpui_window_hwnd(target_pid);
    let (hicon_large, hicon_small) = unsafe {
        (
            GetClassLongPtrW(hwnd, GCLP_HICON),
            GetClassLongPtrW(hwnd, GCLP_HICONSM),
        )
    };
    assert!(
        hicon_large != 0 && hicon_small != 0,
        "expected non-zero GCLP_HICON ({hicon_large}) and GCLP_HICONSM ({hicon_small}) on GPUI window"
    );

    let title = read_window_title(hwnd);
    assert!(
        title == "Vetra" || title.ends_with(" • Vetra"),
        "expected live GPUI window title to be 'Vetra' or end with ' • Vetra', got {title:?}"
    );
}

pub fn pack_lparam(x: i32, y: i32) -> isize {
    ((y as isize) << 16) | ((x as isize) & 0xFFFF)
}

pub fn client_dims(hwnd: windows_sys::Win32::Foundation::HWND) -> (i32, i32) {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;

    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    unsafe {
        let _ = GetClientRect(hwnd, &raw mut rc);
    }
    ((rc.right - rc.left).max(0), (rc.bottom - rc.top).max(0))
}

pub fn window_rect(
    hwnd: windows_sys::Win32::Foundation::HWND,
) -> windows_sys::Win32::Foundation::RECT {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;

    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    unsafe {
        assert!(
            GetWindowRect(hwnd, &raw mut rc) != 0,
            "GetWindowRect failed"
        );
    }
    rc
}

pub fn pump_window_paint(hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
    use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_PAINT};

    unsafe {
        let _ = InvalidateRect(hwnd, std::ptr::null(), 0);
        let _ = SendMessageW(hwnd, WM_PAINT, 0, 0);
    }
}

pub fn post_left_click(hwnd: windows_sys::Win32::Foundation::HWND, x: i32, y: i32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_LBUTTONDOWN, WM_LBUTTONUP};

    const MK_LBUTTON_WPARAM: usize = 0x0001;
    let lparam = pack_lparam(x, y);
    unsafe {
        let _ = PostMessageW(hwnd, WM_LBUTTONDOWN, MK_LBUTTON_WPARAM, lparam);
        let _ = PostMessageW(hwnd, WM_LBUTTONUP, 0, lparam);
    }
}

pub fn post_middle_click(hwnd: windows_sys::Win32::Foundation::HWND, x: i32, y: i32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_MBUTTONDOWN, WM_MBUTTONUP};

    const MK_MBUTTON_WPARAM: usize = 0x0010;
    let lparam = pack_lparam(x, y);
    unsafe {
        let _ = PostMessageW(hwnd, WM_MBUTTONDOWN, MK_MBUTTON_WPARAM, lparam);
        let _ = PostMessageW(hwnd, WM_MBUTTONUP, 0, lparam);
    }
}

pub fn post_right_click(hwnd: windows_sys::Win32::Foundation::HWND, x: i32, y: i32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_RBUTTONDOWN, WM_RBUTTONUP};

    const MK_RBUTTON_WPARAM: usize = 0x0002;
    let lparam = pack_lparam(x, y);
    unsafe {
        let _ = PostMessageW(hwnd, WM_RBUTTONDOWN, MK_RBUTTON_WPARAM, lparam);
        let _ = PostMessageW(hwnd, WM_RBUTTONUP, 0, lparam);
    }
}

#[cfg(feature = "cef")]
pub fn focus_and_press_cef_key(pid: u32, vk: usize, scan_lparam: usize) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        PostMessageW, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN,
        WM_LBUTTONUP, WM_NULL,
    };

    const MK_LBUTTON_WPARAM: usize = 0x0001;
    const FOCUS_CLICK_LPARAM: isize = (4 << 16) | 4;

    unsafe {
        let click_hwnd = find_cef_widget_child_hwnd(find_live_gpui_window_hwnd(pid));
        if click_hwnd.is_null() {
            return false;
        }
        let _ = PostMessageW(
            click_hwnd,
            WM_LBUTTONDOWN,
            MK_LBUTTON_WPARAM,
            FOCUS_CLICK_LPARAM,
        );
        let _ = PostMessageW(click_hwnd, WM_LBUTTONUP, 0, FOCUS_CLICK_LPARAM);
        let mut sync_res = 0usize;
        let _ = SendMessageTimeoutW(
            click_hwnd,
            WM_NULL,
            0,
            0,
            SMTO_ABORTIFHUNG,
            2000,
            &raw mut sync_res,
        );
        std::thread::sleep(Duration::from_millis(120));
        let key_hwnd = find_cef_widget_child_hwnd(find_live_gpui_window_hwnd(pid));
        if key_hwnd.is_null() {
            return false;
        }
        PostMessageW(key_hwnd, WM_KEYDOWN, vk, scan_lparam.cast_signed()) != 0
            && PostMessageW(
                key_hwnd,
                WM_KEYUP,
                vk,
                vetra_core::num::u32_to_isize(
                    0xC000_0000u32 | vetra_core::num::usize_to_u32(scan_lparam),
                ),
            ) != 0
    }
}

pub fn post_vk_key(hwnd: windows_sys::Win32::Foundation::HWND, vk: u16) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MAPVK_VK_TO_VSC, MapVirtualKeyW, VK_DOWN, VK_LEFT, VK_RIGHT, VK_UP,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_KEYDOWN, WM_KEYUP};

    let scan = unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC) };
    let ext = if matches!(vk, VK_LEFT | VK_UP | VK_RIGHT | VK_DOWN) {
        0x0100_0000u32
    } else {
        0
    };
    let down_lparam = vetra_core::num::u32_to_isize(1u32 | (scan << 16) | ext);
    let up_lparam = vetra_core::num::u32_to_isize(0xC000_0001u32 | (scan << 16) | ext);
    unsafe {
        let _ = PostMessageW(hwnd, WM_KEYDOWN, vk as usize, down_lparam);
        let _ = PostMessageW(hwnd, WM_KEYUP, vk as usize, up_lparam);
    }
}

pub fn switch_window_to_english_keyboard_layout(hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayoutList;
    use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_INPUTLANGCHANGEREQUEST};

    const US_ENGLISH_HKL: isize = 0x0409_0409;
    const LANG_ENGLISH_PRIMARY: usize = 0x09;

    unsafe {
        let mut hkl = US_ENGLISH_HKL;
        let count = GetKeyboardLayoutList(0, std::ptr::null_mut());
        if count > 0 {
            let mut list = vec![std::ptr::null_mut(); vetra_core::num::i32_to_usize(count)];
            let got = GetKeyboardLayoutList(count, list.as_mut_ptr());
            if got > 0 {
                let layouts = &list[..vetra_core::num::i32_to_usize(got)];
                if let Some(&exact) = layouts.iter().find(|&&l| (l as isize) == US_ENGLISH_HKL) {
                    hkl = exact as isize;
                } else if let Some(&english) = layouts
                    .iter()
                    .find(|&&l| ((l as usize) & 0x3FF) == LANG_ENGLISH_PRIMARY)
                {
                    hkl = english as isize;
                }
            }
        }
        let _ = SendMessageW(hwnd, WM_INPUTLANGCHANGEREQUEST, 0, hkl);
    }
}

pub fn post_paint(hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_PAINT};
    unsafe {
        let _ = PostMessageW(hwnd, WM_PAINT, 0, 0);
    }
}

pub fn post_close(hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
    unsafe {
        let _ = PostMessageW(hwnd, WM_CLOSE, 0, 0);
    }
}

pub fn post_ascii_text(hwnd: windows_sys::Win32::Foundation::HWND, text: &str) {
    for ch in text.bytes() {
        let vk = u16::from(ch.to_ascii_uppercase());
        post_vk_key(hwnd, vk);
    }
}

pub fn child_window_rect_in_parent(
    parent: windows_sys::Win32::Foundation::HWND,
    child: windows_sys::Win32::Foundation::HWND,
) -> Option<(i32, i32, i32, i32)> {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;

    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    unsafe {
        if GetWindowRect(child, &raw mut rc) == 0 {
            return None;
        }
        let mut pt = POINT {
            x: rc.left,
            y: rc.top,
        };
        if ScreenToClient(parent, &raw mut pt) == 0 {
            return None;
        }
        Some((pt.x, pt.y, rc.right - rc.left, rc.bottom - rc.top))
    }
}

pub fn wait_gpui_hwnd(
    session: &mut VetraSession,
    timeout: Duration,
    label: &str,
) -> windows_sys::Win32::Foundation::HWND {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        assert!(session.is_running(), "vetra exited prematurely ({label})");
        if session.stdout().contains("GPUI window opened") {
            return find_live_gpui_window_hwnd(session.pid());
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    std::ptr::null_mut()
}

#[cfg(feature = "cef")]
pub fn wait_gpui_and_cef_hwnd(
    session: &mut VetraSession,
    timeout: Duration,
) -> (
    windows_sys::Win32::Foundation::HWND,
    windows_sys::Win32::Foundation::HWND,
) {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        assert!(
            session.is_running(),
            "vetra exited prematurely before CEF child HWND appeared"
        );
        let out = session.stdout();
        if out.contains("GPUI window opened") && out.contains("loading=false") {
            let parent = find_live_gpui_window_hwnd(session.pid());
            let child = find_cef_widget_child_hwnd(parent);
            if !child.is_null() {
                return (parent, child);
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    (std::ptr::null_mut(), std::ptr::null_mut())
}

pub fn click_and_wait_window_title(
    hwnd: windows_sys::Win32::Foundation::HWND,
    xy: (i32, i32),
    expected: &str,
    timeout: Duration,
) -> bool {
    pump_window_paint(hwnd);
    post_left_click(hwnd, xy.0, xy.1);
    let mut last_click = Instant::now();
    let dl = Instant::now() + timeout;
    while Instant::now() < dl {
        pump_window_paint(hwnd);
        if read_window_title(hwnd) == expected {
            return true;
        }
        if last_click.elapsed() >= Duration::from_millis(600) {
            post_left_click(hwnd, xy.0, xy.1);
            last_click = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}
