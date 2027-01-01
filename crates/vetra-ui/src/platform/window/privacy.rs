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
            if IsWindow(hwnd) == 0 || crate::platform::popups::is_hwnd_quiesced_for_removal(hwnd) {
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
