use super::super::PhysicalRect;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows_sys::Win32::Graphics::Dwm::{
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_RECTSOURCE,
    DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE, DWMNCRP_DISABLED, DWMWA_NCRENDERING_POLICY,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmExtendFrameIntoClientArea, DwmFlush,
    DwmSetWindowAttribute, DwmUpdateThumbnailProperties,
};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_OVER, BLENDFUNCTION, BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC,
    CreateSolidBrush, DeleteDC, DeleteObject, EndPaint, FillRect, GetDC, HBITMAP, HBRUSH, HDC,
    HGDIOBJ, PAINTSTRUCT, ReleaseDC, SRCCOPY, SelectObject, UpdateWindow,
};
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DispatchMessageW, GW_HWNDPREV,
    GetClientRect, GetWindow, HWND_TOPMOST, LWA_ALPHA, MA_NOACTIVATE, MSG, PM_REMOVE, PeekMessageW,
    RegisterClassExW, SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
    SetLayeredWindowAttributes, SetWindowPos, ShowWindow, TranslateMessage, ULW_ALPHA,
    UpdateLayeredWindow, WM_APP, WM_CLOSE, WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_PAINT, WNDCLASSEXW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

pub(super) const WM_APP_WAKE: u32 = WM_APP + 1;
pub(super) const WM_APP_QUIT: u32 = WM_APP + 2;

const DEFAULT_SCRIM_BG_COLORREF: u32 = 0x001C_1614; // #14161C in Win32 COLORREF (0x00BBGGRR)
pub(in crate::fullscreen_anim) const SCRIM_BLUR_WIDTH: i32 = 128;
pub(in crate::fullscreen_anim) const SCRIM_BLUR_HEIGHT: i32 = 72;
/// Off-screen coordinates for `blur_src_hwnd` so DWM keeps a live GPU texture for
/// `DwmRegisterThumbnail` without ever showing the tiny `128×72` source surface on any monitor.
pub(super) const BLUR_SRC_OFFSCREEN_POS: i32 = -30_000;

/// Active fallback color (from the browser theme) used if blurred DWM thumbnail capture is
/// unavailable.
pub(super) static SCRIM_BG_COLORREF: AtomicU32 = AtomicU32::new(DEFAULT_SCRIM_BG_COLORREF);

/// Reusable offscreen GDI surface for `freeze_hwnd`, updated atomically via
/// `UpdateLayeredWindow` so showing the freeze frame never allocates per transition, never
/// triggers a second `WM_PAINT` `BitBlt`, and never flashes black/stale pixels.
pub(super) struct CachedFreezeBuffer {
    mem_dc: HDC,
    bmp: HBITMAP,
    old_obj: HGDIOBJ,
    width: i32,
    height: i32,
}

impl CachedFreezeBuffer {
    pub(super) fn new() -> Self {
        Self {
            mem_dc: std::ptr::null_mut(),
            bmp: std::ptr::null_mut(),
            old_obj: std::ptr::null_mut(),
            width: 0,
            height: 0,
        }
    }

    fn release(&mut self) {
        unsafe {
            if !self.mem_dc.is_null() {
                if !self.old_obj.is_null() {
                    let _ = SelectObject(self.mem_dc, self.old_obj);
                    self.old_obj = std::ptr::null_mut();
                }
                let _ = DeleteDC(self.mem_dc);
                self.mem_dc = std::ptr::null_mut();
            }
            if !self.bmp.is_null() {
                let _ = DeleteObject(self.bmp.cast());
                self.bmp = std::ptr::null_mut();
            }
        }
        self.width = 0;
        self.height = 0;
    }

    unsafe fn ensure_allocated(
        &mut self,
        screen_dc: HDC,
        width: i32,
        height: i32,
    ) -> Result<bool, ()> {
        if !self.mem_dc.is_null()
            && !self.bmp.is_null()
            && self.width == width
            && self.height == height
        {
            return Ok(false);
        }
        self.release();
        unsafe {
            let mem_dc = CreateCompatibleDC(screen_dc);
            if mem_dc.is_null() {
                tracing::debug!(
                    err = GetLastError(),
                    "fs_anim freeze CreateCompatibleDC failed"
                );
                return Err(());
            }
            let bmp = CreateCompatibleBitmap(screen_dc, width, height);
            if bmp.is_null() {
                let _ = DeleteDC(mem_dc);
                tracing::debug!(
                    err = GetLastError(),
                    "fs_anim freeze CreateCompatibleBitmap failed"
                );
                return Err(());
            }
            let old_obj = SelectObject(mem_dc, bmp.cast());
            self.mem_dc = mem_dc;
            self.bmp = bmp;
            self.old_obj = old_obj;
            self.width = width;
            self.height = height;
            Ok(true)
        }
    }

    pub(super) fn capture_and_show(&mut self, freeze_hwnd: HWND, mon_rect: PhysicalRect) -> bool {
        let t0 = Instant::now();
        if freeze_hwnd.is_null() || mon_rect.width <= 0 || mon_rect.height <= 0 {
            tracing::debug!("fs_anim freeze capture_and_show skipped (invalid hwnd/rect)");
            return false;
        }
        unsafe {
            let screen_dc = GetDC(std::ptr::null_mut());
            if screen_dc.is_null() {
                tracing::debug!(err = GetLastError(), "fs_anim freeze GetDC failed");
                return false;
            }

            let Ok(reallocated) = self.ensure_allocated(screen_dc, mon_rect.width, mon_rect.height)
            else {
                let _ = ReleaseDC(std::ptr::null_mut(), screen_dc);
                return false;
            };

            let t_blt = Instant::now();
            let ok_blt = BitBlt(
                self.mem_dc,
                0,
                0,
                mon_rect.width,
                mon_rect.height,
                screen_dc,
                mon_rect.left,
                mon_rect.top,
                SRCCOPY,
            );
            let blt_ms = t_blt.elapsed().as_secs_f32() * 1000.0;
            if ok_blt == 0 {
                let err = GetLastError();
                let _ = ReleaseDC(std::ptr::null_mut(), screen_dc);
                tracing::debug!(err, blt_ms, "fs_anim freeze BitBlt failed");
                return false;
            }

            let pt_dst = POINT {
                x: mon_rect.left,
                y: mon_rect.top,
            };
            let size = SIZE {
                cx: mon_rect.width,
                cy: mon_rect.height,
            };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: vetra_core::num::u32_to_u8(AC_SRC_OVER),
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: 0,
            };
            let t_ulw = Instant::now();
            let ok_ulw = UpdateLayeredWindow(
                freeze_hwnd,
                screen_dc,
                &raw const pt_dst,
                &raw const size,
                self.mem_dc,
                &raw const pt_src,
                0,
                &raw const blend,
                ULW_ALPHA,
            );
            let ulw_ms = t_ulw.elapsed().as_secs_f32() * 1000.0;
            let err_ulw = if ok_ulw == 0 { GetLastError() } else { 0 };
            let _ = ReleaseDC(std::ptr::null_mut(), screen_dc);
            if ok_ulw == 0 {
                tracing::debug!(
                    err = err_ulw,
                    blt_ms,
                    ulw_ms,
                    "fs_anim freeze UpdateLayeredWindow failed"
                );
                return false;
            }

            let _ = SetWindowPos(
                freeze_hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            let _ = DwmFlush();
            tracing::debug!(
                reallocated,
                blt_ms = format_args!("{blt_ms:.1}"),
                ulw_ms = format_args!("{ulw_ms:.1}"),
                total_ms = format_args!("{:.1}", t0.elapsed().as_secs_f32() * 1000.0),
                "fs_anim freeze shown"
            );
            true
        }
    }
}

impl Drop for CachedFreezeBuffer {
    fn drop(&mut self) {
        self.release();
    }
}

unsafe extern "system" fn overlay_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => vetra_core::num::u32_to_isize(MA_NOACTIVATE),
        WM_ERASEBKGND => 1,
        WM_PAINT => unsafe {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let _ = BeginPaint(hwnd, &raw mut ps);
            let _ = EndPaint(hwnd, &raw const ps);
            0
        },
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

pub(in crate::fullscreen_anim) fn create_overlay_hwnd() -> HWND {
    let class_name: Vec<u16> = "VetraFsDwmOverlay\0".encode_utf16().collect();
    unsafe {
        let wc = WNDCLASSEXW {
            cbSize: vetra_core::num::usize_to_u32(std::mem::size_of::<WNDCLASSEXW>()),
            style: 0,
            lpfnWndProc: Some(overlay_wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: std::ptr::null_mut(),
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: std::ptr::null_mut(),
        };
        let _ = RegisterClassExW(&raw const wc);

        let ex_style = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT;
        let hwnd = CreateWindowExW(
            ex_style,
            class_name.as_ptr(),
            std::ptr::null(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return std::ptr::null_mut();
        }

        let margins = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &raw const margins);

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
        hwnd
    }
}

pub(super) fn create_freeze_hwnd() -> HWND {
    let class_name: Vec<u16> = "VetraFsFreezeOverlay\0".encode_utf16().collect();
    unsafe {
        let wc = WNDCLASSEXW {
            cbSize: vetra_core::num::usize_to_u32(std::mem::size_of::<WNDCLASSEXW>()),
            style: 0,
            lpfnWndProc: Some(overlay_wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: std::ptr::null_mut(),
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: std::ptr::null_mut(),
        };
        let _ = RegisterClassExW(&raw const wc);

        let ex_style =
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED;
        let hwnd = CreateWindowExW(
            ex_style,
            class_name.as_ptr(),
            std::ptr::null(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return std::ptr::null_mut();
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
        hwnd
    }
}

pub(in crate::fullscreen_anim) fn create_blur_src_hwnd() -> HWND {
    let class_name: Vec<u16> = "VetraFsBlurSource\0".encode_utf16().collect();
    unsafe {
        let wc = WNDCLASSEXW {
            cbSize: vetra_core::num::usize_to_u32(std::mem::size_of::<WNDCLASSEXW>()),
            style: 0,
            lpfnWndProc: Some(overlay_wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: std::ptr::null_mut(),
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: std::ptr::null_mut(),
        };
        let _ = RegisterClassExW(&raw const wc);

        let ex_style = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED;
        let hwnd = CreateWindowExW(
            ex_style,
            class_name.as_ptr(),
            std::ptr::null(),
            WS_POPUP,
            BLUR_SRC_OFFSCREEN_POS,
            BLUR_SRC_OFFSCREEN_POS,
            SCRIM_BLUR_WIDTH,
            SCRIM_BLUR_HEIGHT,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return std::ptr::null_mut();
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
        hwnd
    }
}

unsafe extern "system" fn scrim_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => vetra_core::num::u32_to_isize(MA_NOACTIVATE),
        WM_ERASEBKGND => 1,
        WM_PAINT => unsafe {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &raw mut ps);
            if !hdc.is_null() {
                let mut client_rc: RECT = std::mem::zeroed();
                let paint_rc = if GetClientRect(hwnd, &raw mut client_rc) != 0 {
                    client_rc
                } else {
                    ps.rcPaint
                };
                let brush = CreateSolidBrush(SCRIM_BG_COLORREF.load(Ordering::Relaxed));
                if !brush.is_null() {
                    let _ = FillRect(hdc, &raw const paint_rc, brush);
                    let _ = DeleteObject(brush.cast());
                }
            }
            let _ = EndPaint(hwnd, &raw const ps);
            0
        },
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

pub(super) fn create_scrim_hwnd() -> (HWND, HBRUSH) {
    let class_name: Vec<u16> = "VetraFsScrimOverlay\0".encode_utf16().collect();
    unsafe {
        let brush = CreateSolidBrush(DEFAULT_SCRIM_BG_COLORREF);
        let wc = WNDCLASSEXW {
            cbSize: vetra_core::num::usize_to_u32(std::mem::size_of::<WNDCLASSEXW>()),
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(scrim_wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: std::ptr::null_mut(),
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: brush,
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: std::ptr::null_mut(),
        };
        let _ = RegisterClassExW(&raw const wc);

        let ex_style =
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED;
        let hwnd = CreateWindowExW(
            ex_style,
            class_name.as_ptr(),
            std::ptr::null(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return (std::ptr::null_mut(), brush);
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
        let _ = SetLayeredWindowAttributes(hwnd, 0, 0, LWA_ALPHA);
        (hwnd, brush)
    }
}

pub(super) fn hide_freeze_overlay(freeze_hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(freeze_hwnd, SW_HIDE);
    }
}

pub(super) fn drain_overlay_messages(overlay_hwnd: HWND) -> bool {
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        // Pump messages for ALL windows on this thread (`overlay_hwnd`, `freeze_hwnd`,
        // `scrim_hwnd`), not just `overlay_hwnd`. Filtering `PeekMessageW`/`GetMessageW` to
        // one HWND leaves queued messages for `scrim_hwnd` unread, triggering Windows' 5-second
        // ghost-window ("Not Responding") replacement after repeated fullscreen toggles.
        while PeekMessageW(&raw mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            if msg.message == WM_APP_QUIT || (msg.message == WM_CLOSE && msg.hwnd == overlay_hwnd) {
                return false;
            }
            let _ = TranslateMessage(&raw const msg);
            let _ = DispatchMessageW(&raw const msg);
        }
    }
    true
}

/// Returns `true` if `target` sits above `reference` in the Win32 Z-order.
pub(super) fn is_hwnd_above(target: HWND, reference: HWND) -> bool {
    if target.is_null() || reference.is_null() {
        return false;
    }
    unsafe {
        let mut cur = GetWindow(reference, GW_HWNDPREV);
        let mut steps = 0;
        while !cur.is_null() && steps < 256 {
            if cur == target {
                return true;
            }
            cur = GetWindow(cur, GW_HWNDPREV);
            steps += 1;
        }
    }
    false
}

pub(super) fn wait_vsync_hold(
    overlay_hwnd: HWND,
    duration: Duration,
    keep_topmost: Option<HWND>,
    is_current: &impl Fn() -> bool,
) {
    let hold_start = Instant::now();
    while is_current() && hold_start.elapsed() < duration && drain_overlay_messages(overlay_hwnd) {
        if let Some(top_hwnd) = keep_topmost {
            unsafe {
                let _ = SetWindowPos(
                    top_hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
        unsafe {
            let _ = DwmFlush();
        }
    }
}

pub(super) fn update_thumbnail(
    thumb: isize,
    rect: PhysicalRect,
    source_rect: Option<PhysicalRect>,
    opacity: u8,
) {
    let (dw_flags, rc_source, client_only) = if let Some(src) = source_rect {
        (
            DWM_TNP_RECTDESTINATION
                | DWM_TNP_RECTSOURCE
                | DWM_TNP_OPACITY
                | DWM_TNP_VISIBLE
                | DWM_TNP_SOURCECLIENTAREAONLY,
            RECT {
                left: src.left,
                top: src.top,
                right: src.left + src.width,
                bottom: src.top + src.height,
            },
            0,
        )
    } else {
        (
            DWM_TNP_RECTDESTINATION
                | DWM_TNP_OPACITY
                | DWM_TNP_VISIBLE
                | DWM_TNP_SOURCECLIENTAREAONLY,
            RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            1,
        )
    };
    let props = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: dw_flags,
        rcDestination: RECT {
            left: rect.left,
            top: rect.top,
            right: rect.left + rect.width,
            bottom: rect.top + rect.height,
        },
        rcSource: rc_source,
        opacity,
        fVisible: 1,
        fSourceClientAreaOnly: client_only,
    };
    unsafe {
        let _ = DwmUpdateThumbnailProperties(thumb, &raw const props);
    }
}

pub(super) fn place_scrim_rect(
    scrim_hwnd: HWND,
    monitor_rect: PhysicalRect,
    rel_rect: PhysicalRect,
    show: bool,
) {
    let flags = if show {
        SWP_NOACTIVATE | SWP_SHOWWINDOW
    } else {
        SWP_NOACTIVATE
    };
    unsafe {
        let _ = SetWindowPos(
            scrim_hwnd,
            HWND_TOPMOST,
            monitor_rect.left + rel_rect.left,
            monitor_rect.top + rel_rect.top,
            rel_rect.width,
            rel_rect.height,
            flags,
        );
        let _ = UpdateWindow(scrim_hwnd);
    }
}
