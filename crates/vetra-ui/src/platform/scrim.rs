use crate::fullscreen_anim;

#[cfg(target_os = "windows")]
use super::popups::ensure_clickthrough_popup_hwnd;
#[cfg(target_os = "windows")]
use super::window::set_window_enabled;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DimmingScrimInput {
    Block,
}

#[cfg(target_os = "windows")]
const SCRIM_FOCUS_TARGET_PROP: &[u16] = &[
    b'V' as u16,
    b'e' as u16,
    b't' as u16,
    b'r' as u16,
    b'a' as u16,
    b'S' as u16,
    b'c' as u16,
    b'r' as u16,
    b'i' as u16,
    b'm' as u16,
    b'F' as u16,
    b'o' as u16,
    b'c' as u16,
    b'u' as u16,
    b's' as u16,
    0,
];

#[cfg(target_os = "windows")]
unsafe fn is_enabled_live_hwnd(hwnd: windows_sys::Win32::Foundation::HWND) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetWindowLongPtrW, IsWindow, WS_DISABLED,
    };

    !hwnd.is_null()
        && unsafe { IsWindow(hwnd) != 0 }
        && (unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) }
            & vetra_core::num::u32_to_isize(WS_DISABLED))
            == 0
}

#[cfg(target_os = "windows")]
unsafe fn activate_scrim_focus_target(scrim_hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetActiveWindow, SetFocus};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GW_OWNER, GetPropW, GetWindow, IsChild, SetForegroundWindow,
    };

    if super::is_background_test_mode() {
        return;
    }
    unsafe {
        let prop_target = GetPropW(scrim_hwnd, SCRIM_FOCUS_TARGET_PROP.as_ptr());
        let target = if is_enabled_live_hwnd(prop_target) {
            prop_target
        } else {
            let owner = GetWindow(scrim_hwnd, GW_OWNER);
            if is_enabled_live_hwnd(owner) {
                owner
            } else {
                std::ptr::null_mut()
            }
        };
        if !target.is_null() {
            let _ = SetForegroundWindow(target);
            let _ = SetActiveWindow(target);
            let cur_focus = GetFocus();
            let focus_inside =
                !cur_focus.is_null() && (cur_focus == target || IsChild(target, cur_focus) != 0);
            if !focus_inside {
                let _ = SetFocus(target);
            }
        }
    }
}

pub(crate) fn set_dimming_scrim_focus_target(scrim_hwnd_raw: usize, target_hwnd_raw: usize) {
    #[cfg(target_os = "windows")]
    if scrim_hwnd_raw != 0 {
        use windows_sys::Win32::Foundation::{HANDLE, HWND};
        use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindow, RemovePropW, SetPropW};

        let hwnd = scrim_hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 {
                if target_hwnd_raw != 0 && IsWindow(target_hwnd_raw as HWND) != 0 {
                    let _ = SetPropW(
                        hwnd,
                        SCRIM_FOCUS_TARGET_PROP.as_ptr(),
                        target_hwnd_raw as HANDLE,
                    );
                } else {
                    let _ = RemovePropW(hwnd, SCRIM_FOCUS_TARGET_PROP.as_ptr());
                }
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (scrim_hwnd_raw, target_hwnd_raw);
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn dimming_scrim_wndproc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::Graphics::Gdi::{
        BLACK_BRUSH, BeginPaint, EndPaint, FillRect, GetStockObject, PAINTSTRUCT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DefWindowProcW, MA_NOACTIVATE, RemovePropW, WM_ERASEBKGND, WM_LBUTTONDBLCLK,
        WM_LBUTTONDOWN, WM_MBUTTONDBLCLK, WM_MBUTTONDOWN, WM_MOUSEACTIVATE, WM_NCDESTROY, WM_PAINT,
        WM_RBUTTONDBLCLK, WM_RBUTTONDOWN, WM_XBUTTONDOWN,
    };

    match msg {
        WM_MOUSEACTIVATE => vetra_core::num::u32_to_isize(MA_NOACTIVATE),
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN | WM_LBUTTONDBLCLK
        | WM_RBUTTONDBLCLK | WM_MBUTTONDBLCLK => {
            unsafe { activate_scrim_focus_target(hwnd) };
            0
        }
        WM_NCDESTROY => unsafe {
            let _ = RemovePropW(hwnd, SCRIM_FOCUS_TARGET_PROP.as_ptr());
            DefWindowProcW(hwnd, msg, wparam, lparam)
        },
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
            let hdc = unsafe { BeginPaint(hwnd, &raw mut ps) };
            if !hdc.is_null() {
                let brush = unsafe { GetStockObject(BLACK_BRUSH) };
                unsafe {
                    FillRect(hdc, &raw const ps.rcPaint, brush);
                    EndPaint(hwnd, &raw const ps);
                }
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

pub(crate) fn ensure_dimming_scrim_hwnd(
    existing_raw: usize,
    owner_hwnd_raw: usize,
    input: DimmingScrimInput,
) -> usize {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::Graphics::Dwm::{
            DWMNCRP_DISABLED, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_NCRENDERING_POLICY,
            DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmSetWindowAttribute,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, IDC_ARROW, IsWindow, LoadCursorW, RegisterClassExW, WNDCLASSEXW,
            WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
        };

        unsafe {
            if existing_raw != 0 && IsWindow(existing_raw as HWND) != 0 {
                if owner_hwnd_raw != 0 {
                    set_dimming_scrim_focus_target(existing_raw, owner_hwnd_raw);
                }
                return existing_raw;
            }
            let owner = if owner_hwnd_raw != 0 && IsWindow(owner_hwnd_raw as HWND) != 0 {
                owner_hwnd_raw as HWND
            } else {
                std::ptr::null_mut()
            };
            let class_name: Vec<u16> = "VetraDimmingScrim\0".encode_utf16().collect();
            let arrow_cursor = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
            let wc = WNDCLASSEXW {
                cbSize: vetra_core::num::usize_to_u32(std::mem::size_of::<WNDCLASSEXW>()),
                style: 0,
                lpfnWndProc: Some(dimming_scrim_wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: std::ptr::null_mut(),
                hIcon: std::ptr::null_mut(),
                hCursor: arrow_cursor,
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class_name.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            let _ = RegisterClassExW(&raw const wc);
            let ex_style = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED;
            let _ = input;
            let hwnd = CreateWindowExW(
                ex_style,
                class_name.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                -30_500,
                -30_500,
                1,
                1,
                owner,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return 0;
            }
            let corner_pref = DWMWCP_DONOTROUND as u32;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&raw const corner_pref).cast(),
                vetra_core::num::usize_to_u32(std::mem::size_of::<u32>()),
            );
            let nc_policy = DWMNCRP_DISABLED as u32;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_NCRENDERING_POLICY as u32,
                (&raw const nc_policy).cast(),
                vetra_core::num::usize_to_u32(std::mem::size_of::<u32>()),
            );
            let border_none = DWMWA_COLOR_NONE;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR as u32,
                (&raw const border_none).cast(),
                vetra_core::num::usize_to_u32(std::mem::size_of::<u32>()),
            );
            if owner_hwnd_raw != 0 {
                set_dimming_scrim_focus_target(hwnd as usize, owner_hwnd_raw);
            }
            hwnd as usize
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (existing_raw, owner_hwnd_raw, input);
        0
    }
}

pub(crate) fn destroy_dimming_scrim_hwnd(scrim_hwnd_raw: usize) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyWindow, IsWindow};
        if scrim_hwnd_raw == 0 {
            return;
        }
        let hwnd = scrim_hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 {
                let _ = DestroyWindow(hwnd);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = scrim_hwnd_raw;
}

pub(crate) const CUSTOMIZE_SCRIM_ALPHA: u8 = 128;
pub(crate) const MODAL_SCRIM_ALPHA: u8 = 148;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ModalScrimGeometry {
    pub(crate) rect: fullscreen_anim::PhysicalRect,
    pub(crate) top_radius_px: f32,
    pub(crate) bottom_radius_px: f32,
}

pub(crate) fn compute_customize_scrim_geometry(
    full_geom: ModalScrimGeometry,
    top_chrome_bottom_screen_y: i32,
    bottom_chrome_top_screen_y: Option<i32>,
) -> ModalScrimGeometry {
    compute_customize_scrim_geometry_4_edges(
        full_geom,
        top_chrome_bottom_screen_y,
        bottom_chrome_top_screen_y,
        None,
        None,
    )
}

pub(crate) fn compute_customize_scrim_geometry_4_edges(
    full_geom: ModalScrimGeometry,
    top_chrome_bottom_screen_y: i32,
    bottom_chrome_top_screen_y: Option<i32>,
    left_chrome_right_screen_x: Option<i32>,
    right_chrome_left_screen_x: Option<i32>,
) -> ModalScrimGeometry {
    let full_bottom = full_geom.rect.top + full_geom.rect.height;
    let max_top = (full_bottom - 1).max(full_geom.rect.top);
    let top = top_chrome_bottom_screen_y.clamp(full_geom.rect.top, max_top);
    let bottom = bottom_chrome_top_screen_y.map_or(full_bottom, |y| {
        y.clamp((top + 1).min(full_bottom), full_bottom)
    });
    let height = (bottom - top).max(1);

    let full_right = full_geom.rect.left + full_geom.rect.width;
    let max_left = (full_right - 1).max(full_geom.rect.left);
    let left = left_chrome_right_screen_x.map_or(full_geom.rect.left, |x| {
        x.clamp(full_geom.rect.left, max_left)
    });
    let right = right_chrome_left_screen_x.map_or(full_right, |x| {
        x.clamp((left + 1).min(full_right), full_right)
    });
    let width = (right - left).max(1);
    let clipped_sides = left > full_geom.rect.left || right < full_right;
    ModalScrimGeometry {
        rect: fullscreen_anim::PhysicalRect {
            left,
            top,
            width,
            height,
        },
        top_radius_px: if top <= full_geom.rect.top && !clipped_sides {
            full_geom.top_radius_px
        } else {
            0.0
        },
        bottom_radius_px: if bottom >= full_bottom && !clipped_sides {
            full_geom.bottom_radius_px
        } else {
            0.0
        },
    }
}

pub(crate) fn compute_modal_scrim_geometry(
    client_rect: fullscreen_anim::PhysicalRect,
    extended_frame_rect: Option<fullscreen_anim::PhysicalRect>,
    scale_factor: f32,
    system_window_frame: bool,
    is_maximized: bool,
    is_fullscreen: bool,
) -> ModalScrimGeometry {
    let s = if scale_factor.is_finite() && scale_factor > 0.01 {
        scale_factor
    } else {
        1.0
    };
    if is_maximized || is_fullscreen {
        return ModalScrimGeometry {
            rect: client_rect,
            top_radius_px: 0.0,
            bottom_radius_px: 0.0,
        };
    }

    let outer_radius = 8.0 * s;
    if let Some(ext) = extended_frame_rect {
        let inferred_border = (client_rect.left - ext.left)
            .max((ext.left + ext.width) - (client_rect.left + client_rect.width))
            .max((ext.top + ext.height) - (client_rect.top + client_rect.height));
        let border_px = if inferred_border > 0 {
            inferred_border.min(vetra_core::num::f32_to_i32((4.0 * s).ceil()))
        } else {
            vetra_core::num::f32_to_i32(s.round().max(1.0))
        };
        let left = client_rect.left.max(ext.left + border_px);
        let top = client_rect.top.max(ext.top + border_px);
        let right = (client_rect.left + client_rect.width).min(ext.left + ext.width - border_px);
        let bottom = (client_rect.top + client_rect.height).min(ext.top + ext.height - border_px);
        let rect = fullscreen_anim::PhysicalRect::from_ltrb(left, top, right, bottom)
            .unwrap_or(client_rect);
        let inner_radius = (outer_radius - vetra_core::num::i32_to_f32(border_px)).max(0.0);
        ModalScrimGeometry {
            rect,
            top_radius_px: if system_window_frame {
                0.0
            } else {
                inner_radius
            },
            bottom_radius_px: inner_radius,
        }
    } else {
        let border_px = vetra_core::num::f32_to_i32(s.round().max(1.0));
        let top = if system_window_frame {
            client_rect.top
        } else {
            client_rect.top + border_px
        };
        let rect = fullscreen_anim::PhysicalRect::from_ltrb(
            client_rect.left,
            top,
            client_rect.left + client_rect.width,
            client_rect.top + client_rect.height,
        )
        .unwrap_or(client_rect);
        let inner_radius = (outer_radius - vetra_core::num::i32_to_f32(border_px)).max(0.0);
        ModalScrimGeometry {
            rect,
            top_radius_px: if system_window_frame {
                0.0
            } else {
                inner_radius
            },
            bottom_radius_px: inner_radius,
        }
    }
}

pub(crate) fn fill_rounded_scrim_premultiplied_bgra(
    buf: &mut [u32],
    width: usize,
    height: usize,
    top_radius_px: f32,
    bottom_radius_px: f32,
    alpha: u8,
) {
    let total = width.saturating_mul(height);
    if total == 0 || buf.len() < total {
        return;
    }
    let buf = &mut buf[..total];
    let solid = u32::from(alpha) << 24;
    let max_r = 0.5 * vetra_core::num::usize_to_f32(width.min(height));
    let r_top = top_radius_px.clamp(0.0, max_r);
    let r_bot = bottom_radius_px.clamp(0.0, max_r);
    if r_top <= 0.01 && r_bot <= 0.01 {
        buf.fill(solid);
        return;
    }

    let paint_corner_row = |row: &mut [u32], dist_y: f32, r: f32| {
        row.fill(solid);
        if r <= 0.01 || dist_y >= r {
            return;
        }
        let cols = vetra_core::num::f32_to_usize(r.ceil())
            .min(width / 2 + 1)
            .min(width);
        let dy = r - dist_y;
        for i in 0..cols {
            let dist_x = vetra_core::num::usize_to_f32(i) + 0.5;
            if dist_x < r {
                let d = (r - dist_x).hypot(dy);
                let cov = (r + 0.5 - d).clamp(0.0, 1.0);
                let a = vetra_core::num::f32_to_u8((f32::from(alpha) * cov).round());
                let px_val = u32::from(a) << 24;
                row[i] = px_val;
                row[width - 1 - i] = px_val;
            }
        }
    };

    let top_rows = vetra_core::num::f32_to_usize(r_top.ceil()).min(height);
    let bot_rows = vetra_core::num::f32_to_usize(r_bot.ceil()).min(height.saturating_sub(top_rows));
    let mid_end = height - bot_rows;
    if top_rows < mid_end {
        buf[top_rows * width..mid_end * width].fill(solid);
    }
    for y in 0..top_rows {
        let row = &mut buf[y * width..(y + 1) * width];
        paint_corner_row(row, vetra_core::num::usize_to_f32(y) + 0.5, r_top);
    }
    for y in mid_end..height {
        let row = &mut buf[y * width..(y + 1) * width];
        let dist_from_bottom = vetra_core::num::usize_to_f32(height - 1 - y) + 0.5;
        paint_corner_row(row, dist_from_bottom, r_bot);
    }
}

pub(crate) fn query_modal_scrim_geometry(
    parent_hwnd_raw: usize,
    fallback_rect: fullscreen_anim::PhysicalRect,
    scale_factor: f32,
    system_window_frame: bool,
    is_fullscreen: bool,
) -> ModalScrimGeometry {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
        use windows_sys::Win32::Graphics::Dwm::{
            DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
        };
        use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetClientRect, IsWindow, IsZoomed};

        if parent_hwnd_raw != 0 {
            let hwnd = parent_hwnd_raw as HWND;
            unsafe {
                if IsWindow(hwnd) != 0 {
                    let is_maximized = !is_fullscreen && IsZoomed(hwnd) != 0;
                    let mut rc = RECT {
                        left: 0,
                        top: 0,
                        right: 0,
                        bottom: 0,
                    };
                    let client_rect = if GetClientRect(hwnd, &raw mut rc) != 0 {
                        let mut tl = POINT {
                            x: rc.left,
                            y: rc.top,
                        };
                        let mut br = POINT {
                            x: rc.right,
                            y: rc.bottom,
                        };
                        if ClientToScreen(hwnd, &raw mut tl) != 0
                            && ClientToScreen(hwnd, &raw mut br) != 0
                        {
                            fullscreen_anim::PhysicalRect::from_ltrb(tl.x, tl.y, br.x, br.y)
                                .unwrap_or(fallback_rect)
                        } else {
                            fallback_rect
                        }
                    } else {
                        fallback_rect
                    };

                    let mut ext_rc = RECT {
                        left: 0,
                        top: 0,
                        right: 0,
                        bottom: 0,
                    };
                    let ext_rect = if DwmGetWindowAttribute(
                        hwnd,
                        DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                        (&raw mut ext_rc).cast(),
                        vetra_core::num::usize_to_u32(std::mem::size_of::<RECT>()),
                    ) == 0
                    {
                        fullscreen_anim::PhysicalRect::from_ltrb(
                            ext_rc.left,
                            ext_rc.top,
                            ext_rc.right,
                            ext_rc.bottom,
                        )
                    } else {
                        None
                    };

                    return compute_modal_scrim_geometry(
                        client_rect,
                        ext_rect,
                        scale_factor,
                        system_window_frame,
                        is_maximized,
                        is_fullscreen,
                    );
                }
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = parent_hwnd_raw;

    compute_modal_scrim_geometry(
        fallback_rect,
        None,
        scale_factor,
        system_window_frame,
        false,
        is_fullscreen,
    )
}

#[cfg(test)]
pub(crate) fn present_dimming_scrim_hwnd(
    scrim_hwnd_raw: usize,
    geom: ModalScrimGeometry,
    alpha: u8,
    background_test: bool,
) {
    present_dimming_scrim_hwnd_with_factor(scrim_hwnd_raw, geom, alpha, 255, background_test);
}

#[cfg(target_os = "windows")]
unsafe fn is_hwnd_topmost(hwnd: windows_sys::Win32::Foundation::HWND) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, WS_EX_TOPMOST,
    };

    unsafe {
        (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & vetra_core::num::u32_to_isize(WS_EX_TOPMOST)) != 0
    }
}

#[cfg(target_os = "windows")]
unsafe fn resolve_scrim_insert_after_hwnd(
    scrim_hwnd: windows_sys::Win32::Foundation::HWND,
    explicit_above_raw: usize,
) -> windows_sys::Win32::Foundation::HWND {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GW_HWNDPREV, GW_OWNER, GetWindow, HWND_TOP, IsWindow, IsWindowVisible,
    };

    unsafe {
        if explicit_above_raw != 0 {
            let explicit = explicit_above_raw as HWND;
            // Never insert `scrim_hwnd` after a `WS_EX_TOPMOST` window: Win32's `SetWindowPos`
            // silently promotes any non-topmost window inserted beneath a topmost window into the
            // topmost band, which would leave the blocking scrim stuck above every app and above
            // the modal dialog once that dialog is demoted to non-topmost.
            if explicit != scrim_hwnd && IsWindow(explicit) != 0 && !is_hwnd_topmost(explicit) {
                return explicit;
            }
        }
        let owner = GetWindow(scrim_hwnd, GW_OWNER);
        if !owner.is_null() && IsWindow(owner) != 0 {
            // Walk upward from `owner` to find the lowest visible non-topmost owned overlay popup
            // (such as `CustomizeToolbarBarView`, `JsDialogView`, or `ModalConfirmDialogView`),
            // placing `scrim_hwnd` strictly beneath all visible owned overlays while still above
            // `owner`.
            let mut cur = GetWindow(owner, GW_HWNDPREV);
            let mut steps = 0usize;
            while !cur.is_null() && steps < 256 {
                if cur != scrim_hwnd
                    && GetWindow(cur, GW_OWNER) == owner
                    && IsWindowVisible(cur) != 0
                    && !is_hwnd_topmost(cur)
                {
                    return cur;
                }
                cur = GetWindow(cur, GW_HWNDPREV);
                steps += 1;
            }
        }
        HWND_TOP
    }
}

#[cfg(target_os = "windows")]
unsafe fn render_scrim_dib_and_present(
    hwnd: windows_sys::Win32::Foundation::HWND,
    above_overlay_hwnd_raw: usize,
    screen_dc: windows_sys::Win32::Graphics::Gdi::HDC,
    mem_dc: windows_sys::Win32::Graphics::Gdi::HDC,
    geom: ModalScrimGeometry,
    alpha: u8,
    factor_alpha: u8,
) {
    use windows_sys::Win32::Foundation::{POINT, SIZE};
    use windows_sys::Win32::Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
        CreateDIBSection, DIB_RGB_COLORS, DeleteObject, SelectObject,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_NOTOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_SHOWWINDOW,
        SetWindowPos, ULW_ALPHA, UpdateLayeredWindow,
    };

    unsafe {
        let w = geom.rect.width.max(1);
        let h = geom.rect.height.max(1);
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader.biSize =
            vetra_core::num::usize_to_u32(std::mem::size_of::<BITMAPINFOHEADER>());
        bmi.bmiHeader.biWidth = w;
        bmi.bmiHeader.biHeight = -h; // top-down DIB
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let dib = CreateDIBSection(
            screen_dc,
            &raw const bmi,
            DIB_RGB_COLORS,
            &raw mut bits,
            std::ptr::null_mut(),
            0,
        );
        if dib.is_null() {
            return;
        }
        if !bits.is_null() {
            let old_obj = SelectObject(mem_dc, dib.cast());
            let pixel_len =
                vetra_core::num::i32_to_usize(w).saturating_mul(vetra_core::num::i32_to_usize(h));
            let pixels = std::slice::from_raw_parts_mut(bits.cast::<u32>(), pixel_len);
            fill_rounded_scrim_premultiplied_bgra(
                pixels,
                vetra_core::num::i32_to_usize(w),
                vetra_core::num::i32_to_usize(h),
                geom.top_radius_px,
                geom.bottom_radius_px,
                alpha,
            );
            let pt_dst = POINT {
                x: geom.rect.left,
                y: geom.rect.top,
            };
            let size = SIZE { cx: w, cy: h };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: vetra_core::num::u32_to_u8(AC_SRC_OVER),
                BlendFlags: 0,
                SourceConstantAlpha: factor_alpha,
                AlphaFormat: vetra_core::num::u32_to_u8(AC_SRC_ALPHA),
            };
            let _ = UpdateLayeredWindow(
                hwnd,
                screen_dc,
                &raw const pt_dst,
                &raw const size,
                mem_dc,
                &raw const pt_src,
                0,
                &raw const blend,
                ULW_ALPHA,
            );
            if is_hwnd_topmost(hwnd) {
                let _ = SetWindowPos(
                    hwnd,
                    HWND_NOTOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER,
                );
            }
            let insert_after = resolve_scrim_insert_after_hwnd(hwnd, above_overlay_hwnd_raw);
            let _ = SetWindowPos(
                hwnd,
                insert_after,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER,
            );
            let _ = SelectObject(mem_dc, old_obj);
        }
        let _ = DeleteObject(dib.cast());
    }
}

#[cfg(test)]
pub(crate) fn present_dimming_scrim_hwnd_with_factor(
    scrim_hwnd_raw: usize,
    geom: ModalScrimGeometry,
    alpha: u8,
    factor_alpha: u8,
    background_test: bool,
) {
    present_dimming_scrim_hwnd_below(
        scrim_hwnd_raw,
        0,
        geom,
        alpha,
        factor_alpha,
        background_test,
    );
}

pub(crate) fn present_dimming_scrim_hwnd_below(
    scrim_hwnd_raw: usize,
    above_overlay_hwnd_raw: usize,
    geom: ModalScrimGeometry,
    alpha: u8,
    factor_alpha: u8,
    background_test: bool,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::Graphics::Gdi::{CreateCompatibleDC, DeleteDC, GetDC, ReleaseDC};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            HWND_BOTTOM, IsWindow, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetWindowPos,
        };

        if scrim_hwnd_raw == 0 {
            return;
        }
        let hwnd = scrim_hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 {
                return;
            }
            if background_test {
                let insert_after = if above_overlay_hwnd_raw != 0
                    && above_overlay_hwnd_raw != scrim_hwnd_raw
                    && IsWindow(above_overlay_hwnd_raw as HWND) != 0
                {
                    above_overlay_hwnd_raw as HWND
                } else {
                    HWND_BOTTOM
                };
                let (bg_x, bg_y, bg_w, bg_h) =
                    if geom.rect.left <= -10_000 && geom.rect.top <= -10_000 {
                        (
                            geom.rect.left,
                            geom.rect.top,
                            geom.rect.width.max(1),
                            geom.rect.height.max(1),
                        )
                    } else {
                        (-30_500, -30_500, 1, 1)
                    };
                let _ = SetWindowPos(
                    hwnd,
                    insert_after,
                    bg_x,
                    bg_y,
                    bg_w,
                    bg_h,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                return;
            }

            let screen_dc = GetDC(std::ptr::null_mut());
            if screen_dc.is_null() {
                return;
            }
            let mem_dc = CreateCompatibleDC(screen_dc);
            if !mem_dc.is_null() {
                render_scrim_dib_and_present(
                    hwnd,
                    above_overlay_hwnd_raw,
                    screen_dc,
                    mem_dc,
                    geom,
                    alpha,
                    factor_alpha,
                );
                let _ = DeleteDC(mem_dc);
            }
            let _ = ReleaseDC(std::ptr::null_mut(), screen_dc);
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (
        scrim_hwnd_raw,
        above_overlay_hwnd_raw,
        geom,
        alpha,
        factor_alpha,
        background_test,
    );
}

#[derive(Clone, Copy)]
pub(crate) struct StagedCustomizeOverlaySync {
    pub(crate) owner_hwnd_raw: usize,
    pub(crate) bar_hwnd_raw: usize,
    pub(crate) bar_rect_px: Option<(i32, i32, i32, i32)>,
    pub(crate) scrim_hwnd_raw: usize,
    pub(crate) scrim_update: Option<(ModalScrimGeometry, u8, u8)>,
    pub(crate) background_test: bool,
}

#[cfg(target_os = "windows")]
std::thread_local! {
    static STAGED_CUSTOMIZE_OVERLAY_SYNCS: std::cell::RefCell<Vec<StagedCustomizeOverlaySync>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

pub(crate) fn stage_customize_overlay_sync(next: StagedCustomizeOverlaySync) {
    #[cfg(target_os = "windows")]
    STAGED_CUSTOMIZE_OVERLAY_SYNCS.with(|cell| {
        let mut list = cell.borrow_mut();
        if let Some(existing) = list
            .iter_mut()
            .find(|item| item.owner_hwnd_raw == next.owner_hwnd_raw)
        {
            if next.bar_hwnd_raw != 0 {
                existing.bar_hwnd_raw = next.bar_hwnd_raw;
            }
            if next.bar_rect_px.is_some() {
                existing.bar_rect_px = next.bar_rect_px;
            }
            if next.scrim_hwnd_raw != 0 {
                existing.scrim_hwnd_raw = next.scrim_hwnd_raw;
            }
            if next.scrim_update.is_some() {
                existing.scrim_update = next.scrim_update;
            }
            existing.background_test = next.background_test;
        } else {
            list.push(next);
        }
    });
    #[cfg(not(target_os = "windows"))]
    let _ = next;
}

pub(crate) fn clear_staged_customize_overlay_sync(owner_hwnd_raw: usize) {
    #[cfg(target_os = "windows")]
    STAGED_CUSTOMIZE_OVERLAY_SYNCS.with(|cell| {
        cell.borrow_mut()
            .retain(|item| item.owner_hwnd_raw != owner_hwnd_raw);
    });
    #[cfg(not(target_os = "windows"))]
    let _ = owner_hwnd_raw;
}

pub(crate) fn flush_staged_customize_overlay_syncs() {
    #[cfg(target_os = "windows")]
    {
        let batch = STAGED_CUSTOMIZE_OVERLAY_SYNCS.with(|cell| {
            let mut list = cell.borrow_mut();
            if list.is_empty() {
                Vec::new()
            } else {
                std::mem::take(&mut *list)
            }
        });
        for item in batch {
            if item.bar_hwnd_raw != 0
                && let Some((x, y, w, h)) = item.bar_rect_px
            {
                super::popups::sync_owned_floating_panel_rect_px(
                    item.bar_hwnd_raw,
                    x,
                    y,
                    w,
                    h,
                    item.background_test,
                );
            }
            if item.scrim_hwnd_raw != 0
                && let Some((geom, alpha, factor)) = item.scrim_update
            {
                present_dimming_scrim_hwnd_below(
                    item.scrim_hwnd_raw,
                    item.bar_hwnd_raw,
                    geom,
                    alpha,
                    factor,
                    item.background_test,
                );
            }
        }
    }
}

pub(crate) fn set_dimming_scrim_opacity_factor(
    scrim_hwnd_raw: usize,
    factor_alpha: u8,
    background_test: bool,
) -> bool {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::Graphics::Gdi::{AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            IsWindow, ULW_ALPHA, UpdateLayeredWindow,
        };

        if scrim_hwnd_raw == 0 || background_test {
            return false;
        }
        STAGED_CUSTOMIZE_OVERLAY_SYNCS.with(|cell| {
            for item in cell.borrow_mut().iter_mut() {
                if item.scrim_hwnd_raw == scrim_hwnd_raw
                    && let Some((_, _, ref mut staged_factor)) = item.scrim_update
                {
                    *staged_factor = factor_alpha;
                }
            }
        });
        let hwnd = scrim_hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 {
                return false;
            }
            let blend = BLENDFUNCTION {
                BlendOp: vetra_core::num::u32_to_u8(AC_SRC_OVER),
                BlendFlags: 0,
                SourceConstantAlpha: factor_alpha,
                AlphaFormat: vetra_core::num::u32_to_u8(AC_SRC_ALPHA),
            };
            UpdateLayeredWindow(
                hwnd,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null(),
                0,
                &raw const blend,
                ULW_ALPHA,
            ) != 0
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (scrim_hwnd_raw, factor_alpha, background_test);
        false
    }
}

pub(crate) fn set_dimming_scrim_passthrough(scrim_hwnd_raw: usize) {
    #[cfg(target_os = "windows")]
    if scrim_hwnd_raw != 0 {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GetWindowLongPtrW, IsWindow, SetWindowLongPtrW, WS_EX_TRANSPARENT,
        };

        let hwnd = scrim_hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 {
                let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                let next = ex | vetra_core::num::u32_to_isize(WS_EX_TRANSPARENT);
                if next != ex {
                    let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
                }
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = scrim_hwnd_raw;
}

pub(crate) fn set_dimming_scrim_blocking(scrim_hwnd_raw: usize) {
    #[cfg(target_os = "windows")]
    if scrim_hwnd_raw != 0 {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GetWindowLongPtrW, IsWindow, SetWindowLongPtrW, WS_EX_TRANSPARENT,
        };

        let hwnd = scrim_hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 {
                let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                let next = ex & !vetra_core::num::u32_to_isize(WS_EX_TRANSPARENT);
                if next != ex {
                    let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
                }
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = scrim_hwnd_raw;
}

pub(crate) fn focus_owner_from_modal_popup_hwnd(
    owner_hwnd_raw: usize,
    popup_hwnd_raw: usize,
    background_test: bool,
) {
    #[cfg(target_os = "windows")]
    if !background_test && owner_hwnd_raw != 0 {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
        use windows_sys::Win32::UI::WindowsAndMessaging::{IsChild, IsWindow, SetForegroundWindow};

        unsafe {
            let cur_focus = GetFocus();
            let popup_holds_focus = popup_hwnd_raw == 0
                || cur_focus == popup_hwnd_raw as HWND
                || (!cur_focus.is_null() && IsChild(popup_hwnd_raw as HWND, cur_focus) != 0);
            let owner = owner_hwnd_raw as HWND;
            if popup_holds_focus && IsWindow(owner) != 0 {
                let _ = SetForegroundWindow(owner);
                let _ = SetFocus(owner);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (owner_hwnd_raw, popup_hwnd_raw, background_test);
}

pub(crate) fn sync_modal_overlay_hwnds(
    popup_hwnd_raw: usize,
    scrim_hwnd_raw: usize,
    target_x_px: i32,
    y_px: i32,
    scrim_factor: u8,
    background_test: bool,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            IsWindow, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
        };

        if background_test {
            return;
        }
        let _ = set_dimming_scrim_opacity_factor(scrim_hwnd_raw, scrim_factor, false);
        if popup_hwnd_raw != 0 {
            let hwnd = popup_hwnd_raw as HWND;
            unsafe {
                if IsWindow(hwnd) != 0 {
                    let _ = SetWindowPos(
                        hwnd,
                        std::ptr::null_mut(),
                        target_x_px,
                        y_px,
                        0,
                        0,
                        SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE,
                    );
                }
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (
        popup_hwnd_raw,
        scrim_hwnd_raw,
        target_x_px,
        y_px,
        scrim_factor,
        background_test,
    );
}

pub(crate) fn prepare_modal_exit_hwnds(
    owner_hwnd_raw: usize,
    scrim_hwnd_raw: usize,
    popup_hwnd_raw: usize,
    background_test: bool,
) {
    prepare_tab_modal_exit_hwnds(
        owner_hwnd_raw,
        scrim_hwnd_raw,
        popup_hwnd_raw,
        true,
        background_test,
    );
}

pub(crate) fn prepare_tab_modal_exit_hwnds(
    owner_hwnd_raw: usize,
    scrim_hwnd_raw: usize,
    popup_hwnd_raw: usize,
    force_owner_focus: bool,
    background_test: bool,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            HWND_TOP, IsChild, IsWindow, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
            SetForegroundWindow, SetWindowPos,
        };

        set_window_enabled(owner_hwnd_raw, true);
        set_dimming_scrim_passthrough(scrim_hwnd_raw);
        if popup_hwnd_raw != 0 {
            ensure_clickthrough_popup_hwnd(popup_hwnd_raw as HWND);
        }
        if background_test {
            return;
        }
        unsafe {
            let cur_focus = GetFocus();
            let popup_holds_focus = popup_hwnd_raw != 0
                && (cur_focus == popup_hwnd_raw as HWND
                    || (!cur_focus.is_null() && IsChild(popup_hwnd_raw as HWND, cur_focus) != 0));
            if (force_owner_focus || popup_holds_focus)
                && owner_hwnd_raw != 0
                && IsWindow(owner_hwnd_raw as HWND) != 0
            {
                let owner = owner_hwnd_raw as HWND;
                let _ = SetForegroundWindow(owner);
                let _ = SetFocus(owner);
            }
            if scrim_hwnd_raw != 0 && IsWindow(scrim_hwnd_raw as HWND) != 0 {
                let _ = SetWindowPos(
                    scrim_hwnd_raw as HWND,
                    HWND_TOP,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                );
            }
            if popup_hwnd_raw != 0 && IsWindow(popup_hwnd_raw as HWND) != 0 {
                let _ = SetWindowPos(
                    popup_hwnd_raw as HWND,
                    HWND_TOP,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                );
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (
        owner_hwnd_raw,
        scrim_hwnd_raw,
        popup_hwnd_raw,
        force_owner_focus,
        background_test,
    );
}
