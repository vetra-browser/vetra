use super::super::{PhysicalRect, box_blur_bgra_in_place};
use super::dxgi_capture::DxgiMonitorDuplicator;
use super::windows::{BLUR_SRC_OFFSCREEN_POS, SCRIM_BLUR_HEIGHT, SCRIM_BLUR_WIDTH};
use std::time::Instant;
use windows_sys::Win32::Foundation::{HWND, POINT, SIZE};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, COLORONCOLOR,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HBITMAP,
    HDC, HGDIOBJ, ReleaseDC, SRCCOPY, SelectObject, SetStretchBltMode, StretchBlt,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SW_SHOWNOACTIVATE, ShowWindow, ULW_ALPHA, UpdateLayeredWindow,
};

const SCRIM_BLUR_RADIUS: usize = 7;
const SCRIM_BLUR_PASSES: usize = 2;

/// Reusable low-resolution 32-bit DIB used to capture and blur the source frame, then upload
/// it atomically to `blur_src_hwnd` (`UpdateLayeredWindow`, ~0.1 ms) so DWM scales and fades
/// it on the GPU at native monitor refresh rate (60–240 Hz) with zero CPU `StretchBlt`.
pub(in crate::fullscreen_anim) struct CachedScrimBlur {
    mem_dc: HDC,
    bmp: HBITMAP,
    bits: *mut u8,
    old_obj: HGDIOBJ,
    width: i32,
    height: i32,
}

impl CachedScrimBlur {
    pub(in crate::fullscreen_anim) fn new() -> Self {
        Self {
            mem_dc: std::ptr::null_mut(),
            bmp: std::ptr::null_mut(),
            bits: std::ptr::null_mut(),
            old_obj: std::ptr::null_mut(),
            width: 0,
            height: 0,
        }
    }

    fn ensure_allocated(&mut self, screen_dc: HDC) -> bool {
        if !self.mem_dc.is_null() && !self.bmp.is_null() && !self.bits.is_null() {
            return true;
        }
        self.release();
        unsafe {
            let mem_dc = CreateCompatibleDC(screen_dc);
            if mem_dc.is_null() {
                return false;
            }
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: vetra_core::num::usize_to_u32(std::mem::size_of::<BITMAPINFOHEADER>()),
                biWidth: SCRIM_BLUR_WIDTH,
                biHeight: -SCRIM_BLUR_HEIGHT, // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(
                mem_dc,
                &raw const bmi,
                DIB_RGB_COLORS,
                &raw mut bits,
                std::ptr::null_mut(),
                0,
            );
            if bmp.is_null() || bits.is_null() {
                if !bmp.is_null() {
                    let _ = DeleteObject(bmp.cast());
                }
                let _ = DeleteDC(mem_dc);
                return false;
            }
            let old_obj = SelectObject(mem_dc, bmp.cast());
            self.mem_dc = mem_dc;
            self.bmp = bmp;
            self.bits = bits.cast::<u8>();
            self.old_obj = old_obj;
            self.width = SCRIM_BLUR_WIDTH;
            self.height = SCRIM_BLUR_HEIGHT;
            true
        }
    }

    unsafe fn capture_source_pixels(
        &mut self,
        screen_dc: HDC,
        monitor_rect: PhysicalRect,
        from_rect: PhysicalRect,
        dxgi_dupl: &mut Option<DxgiMonitorDuplicator>,
        slice: &mut [u8],
    ) -> Option<&'static str> {
        if let Some(dupl) = dxgi_dupl.as_mut()
            && dupl.monitor_rect == monitor_rect
        {
            match dupl.capture_downsampled_bgra(
                slice,
                vetra_core::num::i32_to_usize(self.width),
                vetra_core::num::i32_to_usize(self.height),
                from_rect,
                0,
            ) {
                Ok(fresh) => return Some(if fresh { "dxgi_live" } else { "dxgi_cached" }),
                Err(()) => {
                    // Drop stale/lost duplication session and fall back to GDI.
                    *dxgi_dupl = None;
                }
            }
        }
        unsafe {
            let _ = SetStretchBltMode(self.mem_dc, COLORONCOLOR);
            let ok = StretchBlt(
                self.mem_dc,
                0,
                0,
                self.width,
                self.height,
                screen_dc,
                monitor_rect.left + from_rect.left,
                monitor_rect.top + from_rect.top,
                from_rect.width,
                from_rect.height,
                SRCCOPY,
            );
            (ok != 0).then_some("gdi")
        }
    }

    unsafe fn upload_blur_surface(&self, blur_src_hwnd: HWND, screen_dc: HDC) -> bool {
        let pt_dst = POINT {
            x: BLUR_SRC_OFFSCREEN_POS,
            y: BLUR_SRC_OFFSCREEN_POS,
        };
        let size = SIZE {
            cx: self.width,
            cy: self.height,
        };
        let pt_src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: vetra_core::num::u32_to_u8(AC_SRC_OVER),
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: 0,
        };
        unsafe {
            UpdateLayeredWindow(
                blur_src_hwnd,
                screen_dc,
                &raw const pt_dst,
                &raw const size,
                self.mem_dc,
                &raw const pt_src,
                0,
                &raw const blend,
                ULW_ALPHA,
            ) != 0
        }
    }

    pub(in crate::fullscreen_anim) fn capture_blur_and_upload(
        &mut self,
        blur_src_hwnd: HWND,
        monitor_rect: PhysicalRect,
        from_rect: PhysicalRect,
        dxgi_dupl: &mut Option<DxgiMonitorDuplicator>,
    ) -> bool {
        if blur_src_hwnd.is_null() || from_rect.width <= 0 || from_rect.height <= 0 {
            return false;
        }
        let t0 = Instant::now();
        unsafe {
            let screen_dc = GetDC(std::ptr::null_mut());
            if screen_dc.is_null() {
                return false;
            }
            if !self.ensure_allocated(screen_dc) {
                let _ = ReleaseDC(std::ptr::null_mut(), screen_dc);
                return false;
            }

            let len = vetra_core::num::i32_to_usize(self.width)
                * vetra_core::num::i32_to_usize(self.height)
                * 4;
            let slice = std::slice::from_raw_parts_mut(self.bits, len);

            let t_cap = Instant::now();
            let Some(source_kind) =
                self.capture_source_pixels(screen_dc, monitor_rect, from_rect, dxgi_dupl, slice)
            else {
                let _ = ReleaseDC(std::ptr::null_mut(), screen_dc);
                return false;
            };
            let cap_ms = t_cap.elapsed().as_secs_f32() * 1000.0;

            let t_blur = Instant::now();
            box_blur_bgra_in_place(
                slice,
                vetra_core::num::i32_to_usize(self.width),
                vetra_core::num::i32_to_usize(self.height),
                SCRIM_BLUR_RADIUS,
                SCRIM_BLUR_PASSES,
            );
            let blur_ms = t_blur.elapsed().as_secs_f32() * 1000.0;

            let t_ulw = Instant::now();
            let ok_ulw = self.upload_blur_surface(blur_src_hwnd, screen_dc);
            let ulw_ms = t_ulw.elapsed().as_secs_f32() * 1000.0;
            let _ = ReleaseDC(std::ptr::null_mut(), screen_dc);
            if !ok_ulw {
                return false;
            }
            let _ = ShowWindow(blur_src_hwnd, SW_SHOWNOACTIVATE);
            tracing::debug!(
                source = source_kind,
                cap_ms = format_args!("{cap_ms:.2}"),
                blur_ms = format_args!("{blur_ms:.2}"),
                ulw_ms = format_args!("{ulw_ms:.2}"),
                total_ms = format_args!("{:.2}", t0.elapsed().as_secs_f32() * 1000.0),
                "fs_anim scrim blur ready"
            );
            true
        }
    }

    pub(super) fn release(&mut self) {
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
        self.bits = std::ptr::null_mut();
        self.width = 0;
        self.height = 0;
    }
}

impl Drop for CachedScrimBlur {
    fn drop(&mut self) {
        self.release();
    }
}
