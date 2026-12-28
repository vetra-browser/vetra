use super::{
    DWM_ENTER_SETTLE_HOLD, DWM_EXIT_SETTLE_HOLD, DWM_MORPH_DURATION, DWM_SETTLE_FADE_OUT_DURATION,
    DwmTransitionRequest, DwmTransitionStyle, PhysicalRect, SCRIM_ENTER_SETTLE_HOLD,
    SCRIM_EXIT_SETTLE_HOLD, SCRIM_FADE_OUT_DURATION, SCRIM_MORPH_DURATION, WindowVisualGeometry,
    box_blur_bgra_in_place, rgb_to_colorref, sample_dwm_morph_rect, sample_scrim_alpha,
    sample_scrim_morph_rect, select_gpu_mip_level,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_BOX, D3D11_CPU_ACCESS_READ,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE,
    D3D11_RESOURCE_MISC_GENERATE_MIPS, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext,
    ID3D11ShaderResourceView, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO, IDXGIAdapter,
    IDXGIFactory1, IDXGIOutput1, IDXGIOutputDuplication,
};
use windows::core::Interface;
use windows_sys::Win32::Foundation::{
    GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows_sys::Win32::Graphics::Dwm::{
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_RECTSOURCE,
    DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE, DWMNCRP_DISABLED, DWMWA_EXTENDED_FRAME_BOUNDS,
    DWMWA_NCRENDERING_POLICY, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
    DwmExtendFrameIntoClientArea, DwmFlush, DwmGetWindowAttribute, DwmRegisterThumbnail,
    DwmSetWindowAttribute, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, BeginPaint, BitBlt,
    COLORONCOLOR, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, CreateDIBSection,
    CreateSolidBrush, DIB_RGB_COLORS, DeleteDC, DeleteObject, EndPaint, FillRect, GetDC,
    GetMonitorInfoW, HBITMAP, HBRUSH, HDC, HGDIOBJ, InvalidateRect, MONITOR_DEFAULTTONEAREST,
    MONITORINFO, MonitorFromWindow, PAINTSTRUCT, ReleaseDC, SRCCOPY, SelectObject,
    SetStretchBltMode, StretchBlt, UpdateWindow,
};
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GW_HWNDPREV, GetClientRect, GetMessageW, GetWindow, GetWindowRect, HWND_TOPMOST, IsWindow,
    LWA_ALPHA, MA_NOACTIVATE, MSG, PM_REMOVE, PeekMessageW, PostMessageW, RegisterClassExW,
    SW_HIDE, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetWindowPos, ShowWindow, TranslateMessage,
    ULW_ALPHA, UpdateLayeredWindow, WM_APP, WM_CLOSE, WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_PAINT,
    WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

const WM_APP_WAKE: u32 = WM_APP + 1;
const WM_APP_QUIT: u32 = WM_APP + 2;

/// Reusable offscreen GDI surface for `freeze_hwnd`, updated atomically via
/// `UpdateLayeredWindow` so showing the freeze frame never allocates per transition, never
/// triggers a second `WM_PAINT` `BitBlt`, and never flashes black/stale pixels.
struct CachedFreezeBuffer {
    mem_dc: HDC,
    bmp: HBITMAP,
    old_obj: HGDIOBJ,
    width: i32,
    height: i32,
}

impl CachedFreezeBuffer {
    fn new() -> Self {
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

    fn capture_and_show(&mut self, freeze_hwnd: HWND, mon_rect: PhysicalRect) -> bool {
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

pub fn post_wake(hwnd_raw: usize) {
    if hwnd_raw != 0 {
        unsafe {
            let _ = PostMessageW(hwnd_raw as HWND, WM_APP_WAKE, 0, 0);
        }
    }
}

pub fn post_quit(hwnd_raw: usize) {
    if hwnd_raw != 0 {
        unsafe {
            let _ = PostMessageW(hwnd_raw as HWND, WM_APP_QUIT, 0, 0);
        }
    }
}

pub fn query_window_visual_geometry(hwnd_raw: usize) -> Option<WindowVisualGeometry> {
    if hwnd_raw == 0 {
        return None;
    }
    let hwnd = hwnd_raw as HWND;
    unsafe {
        if IsWindow(hwnd) == 0 {
            return None;
        }
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = vetra_core::num::usize_to_u32(std::mem::size_of::<MONITORINFO>());
        if GetMonitorInfoW(monitor, &raw mut info) == 0 {
            return None;
        }
        let mon_rect = PhysicalRect::from_ltrb(
            info.rcMonitor.left,
            info.rcMonitor.top,
            info.rcMonitor.right,
            info.rcMonitor.bottom,
        )?;

        let mut win_rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let mut ext_rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let has_win = GetWindowRect(hwnd, &raw mut win_rc) != 0;
        let has_ext = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&raw mut ext_rc).cast(),
            vetra_core::num::usize_to_u32(std::mem::size_of::<RECT>()),
        ) == 0;

        if has_win
            && has_ext
            && let Some(win_rect) =
                PhysicalRect::from_ltrb(win_rc.left, win_rc.top, win_rc.right, win_rc.bottom)
            && let Some(ext_rect) =
                PhysicalRect::from_ltrb(ext_rc.left, ext_rc.top, ext_rc.right, ext_rc.bottom)
            && let Some(visible) = ext_rect.intersect(mon_rect)
        {
            let src_left = (visible.left - win_rect.left).max(0);
            let src_top = (visible.top - win_rect.top).max(0);
            let src_right = ((visible.left + visible.width) - win_rect.left).min(win_rect.width);
            let src_bottom = ((visible.top + visible.height) - win_rect.top).min(win_rect.height);
            let source_rect = PhysicalRect::from_ltrb(src_left, src_top, src_right, src_bottom);
            return Some(WindowVisualGeometry {
                visible,
                source: source_rect,
                monitor: mon_rect,
            });
        }

        // Fallback to client rect if extended frame bounds are unavailable.
        let mut client_rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetClientRect(hwnd, &raw mut client_rc) == 0 {
            return None;
        }
        let mut tl = POINT {
            x: client_rc.left,
            y: client_rc.top,
        };
        let mut br = POINT {
            x: client_rc.right,
            y: client_rc.bottom,
        };
        if ClientToScreen(hwnd, &raw mut tl) == 0 || ClientToScreen(hwnd, &raw mut br) == 0 {
            return None;
        }
        let client_screen = PhysicalRect::from_ltrb(tl.x, tl.y, br.x, br.y)?;
        let visible = client_screen.intersect(mon_rect)?;
        Some(WindowVisualGeometry {
            visible,
            source: None,
            monitor: mon_rect,
        })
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

pub(super) fn create_overlay_hwnd() -> HWND {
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

fn create_freeze_hwnd() -> HWND {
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

const DEFAULT_SCRIM_BG_COLORREF: u32 = 0x001C_1614; // #14161C in Win32 COLORREF (0x00BBGGRR)
pub(super) const SCRIM_BLUR_WIDTH: i32 = 128;
pub(super) const SCRIM_BLUR_HEIGHT: i32 = 72;
const SCRIM_BLUR_RADIUS: usize = 7;
const SCRIM_BLUR_PASSES: usize = 2;
/// Off-screen coordinates for `blur_src_hwnd` so DWM keeps a live GPU texture for
/// `DwmRegisterThumbnail` without ever showing the tiny `128×72` source surface on any monitor.
const BLUR_SRC_OFFSCREEN_POS: i32 = -30_000;

/// Active fallback color (from the browser theme) used if blurred DWM thumbnail capture is
/// unavailable.
static SCRIM_BG_COLORREF: AtomicU32 = AtomicU32::new(DEFAULT_SCRIM_BG_COLORREF);

/// Fast GPU-side desktop duplicator kept alive only while in HTML5 fullscreen so exiting
/// fullscreen captures the live frame in ~1–3 ms (instead of 30–43 ms GDI `GetDC(NULL)`
/// readback), beating Chromium's ~16 ms non-fullscreen repaint and eliminating exit flicker.
struct GpuMipChain {
    width: u32,
    height: u32,
    mip_levels: u32,
    tex: ID3D11Texture2D,
    srv: ID3D11ShaderResourceView,
}

/// Downsamples full-monitor VRAM textures on the GPU via `GenerateMips` and copies only the
/// compact target mip sub-rectangle (~60–130 KB instead of 15–33 MB) across `PCIe` into system
/// RAM for final bilinear resampling.
pub(super) struct GpuTextureDownsampler {
    mip_chain: Option<GpuMipChain>,
    staging: Option<(u32, u32, ID3D11Texture2D)>,
}

impl GpuTextureDownsampler {
    pub(super) fn new() -> Self {
        Self {
            mip_chain: None,
            staging: None,
        }
    }

    pub(super) fn preallocate(
        &mut self,
        device: &ID3D11Device,
        src_w: u32,
        src_h: u32,
        dst_w: usize,
        dst_h: usize,
    ) {
        if src_w == 0 || src_h == 0 {
            return;
        }
        let mip_count = self
            .ensure_mip_chain(device, src_w, src_h)
            .map_or(1, |(levels, _, _)| levels);
        let mip_level =
            select_gpu_mip_level(src_w as usize, src_h as usize, dst_w, dst_h, mip_count);
        let stage_w = (src_w >> mip_level).max(1);
        let stage_h = (src_h >> mip_level).max(1);
        let _ = self.ensure_staging(device, stage_w, stage_h);
    }

    #[cfg(test)]
    pub(super) fn staging_dimensions(&self) -> Option<(u32, u32)> {
        self.staging.as_ref().map(|(w, h, _)| (*w, *h))
    }

    fn ensure_mip_chain(
        &mut self,
        device: &ID3D11Device,
        width: u32,
        height: u32,
    ) -> Option<(u32, ID3D11Texture2D, ID3D11ShaderResourceView)> {
        if let Some(ref chain) = self.mip_chain
            && chain.width == width
            && chain.height == height
        {
            return Some((chain.mip_levels, chain.tex.clone(), chain.srv.clone()));
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 0,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
        };
        let mut tex: Option<ID3D11Texture2D> = None;
        unsafe {
            device
                .CreateTexture2D(&raw const desc, None, Some(&raw mut tex))
                .ok()?;
        }
        let tex = tex?;
        let mut actual_desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { tex.GetDesc(&raw mut actual_desc) };
        let mip_levels = actual_desc.MipLevels.max(1);

        let mut srv: Option<ID3D11ShaderResourceView> = None;
        unsafe {
            device
                .CreateShaderResourceView(&tex, None, Some(&raw mut srv))
                .ok()?;
        }
        let srv = srv?;
        self.mip_chain = Some(GpuMipChain {
            width,
            height,
            mip_levels,
            tex: tex.clone(),
            srv: srv.clone(),
        });
        Some((mip_levels, tex, srv))
    }

    fn ensure_staging(
        &mut self,
        device: &ID3D11Device,
        width: u32,
        height: u32,
    ) -> Option<ID3D11Texture2D> {
        if let Some((w, h, ref tex)) = self.staging
            && w == width
            && h == height
        {
            return Some(tex.clone());
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut tex: Option<ID3D11Texture2D> = None;
        unsafe {
            device
                .CreateTexture2D(&raw const desc, None, Some(&raw mut tex))
                .ok()?;
        }
        let tex = tex?;
        self.staging = Some((width, height, tex.clone()));
        Some(tex)
    }

    fn copy_to_staging(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        src_tex: &ID3D11Texture2D,
        tex_desc: &D3D11_TEXTURE2D_DESC,
        region: &DownsampleRegion,
        on_src_copied: impl FnOnce(),
    ) -> Result<(u32, D3D11_BOX, ID3D11Texture2D), ()> {
        let want_gpu_mips = select_gpu_mip_level(
            region.rel_w,
            region.rel_h,
            region.dst_w,
            region.dst_h,
            u32::MAX,
        ) > 0;
        let gpu_mip = if want_gpu_mips {
            self.ensure_mip_chain(device, tex_desc.Width, tex_desc.Height)
        } else {
            None
        };

        if let Some((mip_count, mip_tex, mip_srv)) = gpu_mip {
            let mip_level = select_gpu_mip_level(
                region.rel_w,
                region.rel_h,
                region.dst_w,
                region.dst_h,
                mip_count,
            );
            unsafe {
                context.CopySubresourceRegion(&mip_tex, 0, 0, 0, 0, src_tex, 0, None);
            }
            // Release the DXGI desktop duplication frame immediately once copied in VRAM.
            on_src_copied();
            if mip_level > 0 {
                unsafe {
                    context.GenerateMips(&mip_srv);
                }
            }
            let src_box = compute_mip_crop_box(
                tex_desc.Width,
                tex_desc.Height,
                mip_level,
                region.rel_x,
                region.rel_y,
                region.rel_w,
                region.rel_h,
            );
            let staging = self
                .ensure_staging(
                    device,
                    src_box.right - src_box.left,
                    src_box.bottom - src_box.top,
                )
                .ok_or(())?;
            unsafe {
                context.CopySubresourceRegion(
                    &staging,
                    0,
                    0,
                    0,
                    0,
                    &mip_tex,
                    mip_level,
                    Some(&raw const src_box),
                );
            }
            Ok((mip_level, src_box, staging))
        } else {
            let src_box = compute_mip_crop_box(
                tex_desc.Width,
                tex_desc.Height,
                0,
                region.rel_x,
                region.rel_y,
                region.rel_w,
                region.rel_h,
            );
            let staging = self
                .ensure_staging(
                    device,
                    src_box.right - src_box.left,
                    src_box.bottom - src_box.top,
                )
                .ok_or(())?;
            unsafe {
                context.CopySubresourceRegion(
                    &staging,
                    0,
                    0,
                    0,
                    0,
                    src_tex,
                    0,
                    Some(&raw const src_box),
                );
            }
            on_src_copied();
            Ok((0, src_box, staging))
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Win32 D3D11/DWM transition pipeline passes explicit surface geometry and handles"
    )]
    pub(super) fn downsample_to_bgra(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        src_tex: &ID3D11Texture2D,
        dst: &mut [u8],
        dst_w: usize,
        dst_h: usize,
        rel_rect: PhysicalRect,
        on_src_copied: impl FnOnce(),
    ) -> Result<(), ()> {
        let expected = dst_w.saturating_mul(dst_h).saturating_mul(4);
        if dst.len() < expected || dst_w == 0 || dst_h == 0 {
            return Err(());
        }
        let mut tex_desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { src_tex.GetDesc(&raw mut tex_desc) };
        if tex_desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM
            || tex_desc.Width == 0
            || tex_desc.Height == 0
        {
            return Err(());
        }

        let region = DownsampleRegion::new(&tex_desc, rel_rect, dst_w, dst_h);
        let (active_mip, src_box, staging) =
            self.copy_to_staging(device, context, src_tex, &tex_desc, &region, on_src_copied)?;

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        let map_ok = unsafe {
            context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&raw mut mapped))
                .is_ok()
        };
        if !map_ok || mapped.pData.is_null() {
            return Err(());
        }

        let mip_dims = (
            vetra_core::num::u32_to_f32((tex_desc.Width >> active_mip).max(1)),
            vetra_core::num::u32_to_f32((tex_desc.Height >> active_mip).max(1)),
        );
        unsafe {
            bilinear_resample_staged_bgra(
                mapped.pData as *const u8,
                mapped.RowPitch as usize,
                &region,
                &src_box,
                mip_dims,
                dst,
            );
            context.Unmap(&staging, 0);
        }
        Ok(())
    }
}

struct DownsampleRegion {
    tex_w: usize,
    tex_h: usize,
    rel_x: usize,
    rel_y: usize,
    rel_w: usize,
    rel_h: usize,
    dst_w: usize,
    dst_h: usize,
}

impl DownsampleRegion {
    fn new(
        tex_desc: &D3D11_TEXTURE2D_DESC,
        rel_rect: PhysicalRect,
        dst_w: usize,
        dst_h: usize,
    ) -> Self {
        let tex_w = tex_desc.Width as usize;
        let tex_h = tex_desc.Height as usize;
        let rel_x = vetra_core::num::i32_to_usize(rel_rect.left.max(0)).min(tex_w - 1);
        let rel_y = vetra_core::num::i32_to_usize(rel_rect.top.max(0)).min(tex_h - 1);
        let rel_w = vetra_core::num::i32_to_usize(rel_rect.width.max(1)).min(tex_w - rel_x);
        let rel_h = vetra_core::num::i32_to_usize(rel_rect.height.max(1)).min(tex_h - rel_y);
        Self {
            tex_w,
            tex_h,
            rel_x,
            rel_y,
            rel_w,
            rel_h,
            dst_w,
            dst_h,
        }
    }
}

unsafe fn bilinear_resample_staged_bgra(
    base: *const u8,
    row_pitch: usize,
    region: &DownsampleRegion,
    src_box: &D3D11_BOX,
    (mip_tex_w, mip_tex_h): (f32, f32),
    dst: &mut [u8],
) {
    let stage_w = (src_box.right - src_box.left) as usize;
    let stage_h = (src_box.bottom - src_box.top) as usize;

    // Precompute horizontal bilinear taps once across columns.
    let mut x_taps = Vec::with_capacity(region.dst_w);
    let scale_x = mip_tex_w / vetra_core::num::usize_to_f32(region.tex_w);
    let max_u = vetra_core::num::usize_to_f32(stage_w.saturating_sub(1));
    for dx in 0..region.dst_w {
        let src_cx = vetra_core::num::usize_to_f32(region.rel_x)
            + (vetra_core::num::usize_to_f32(dx) + 0.5)
                * (vetra_core::num::usize_to_f32(region.rel_w)
                    / vetra_core::num::usize_to_f32(region.dst_w));
        let u =
            (src_cx * scale_x - vetra_core::num::u32_to_f32(src_box.left) - 0.5).clamp(0.0, max_u);
        let x0 = vetra_core::num::f32_to_usize(u);
        let x1 = (x0 + 1).min(stage_w - 1);
        let wx1 =
            vetra_core::num::f32_to_u32((u - vetra_core::num::usize_to_f32(x0)) * 256.0 + 0.5);
        let wx0 = 256u32.saturating_sub(wx1);
        x_taps.push((x0 * 4, x1 * 4, wx0, wx1));
    }

    let scale_y = mip_tex_h / vetra_core::num::usize_to_f32(region.tex_h);
    let max_v = vetra_core::num::usize_to_f32(stage_h.saturating_sub(1));
    for dy in 0..region.dst_h {
        let src_cy = vetra_core::num::usize_to_f32(region.rel_y)
            + (vetra_core::num::usize_to_f32(dy) + 0.5)
                * (vetra_core::num::usize_to_f32(region.rel_h)
                    / vetra_core::num::usize_to_f32(region.dst_h));
        let v =
            (src_cy * scale_y - vetra_core::num::u32_to_f32(src_box.top) - 0.5).clamp(0.0, max_v);
        let y0 = vetra_core::num::f32_to_usize(v);
        let y1 = (y0 + 1).min(stage_h - 1);
        let wy1 =
            vetra_core::num::f32_to_u32((v - vetra_core::num::usize_to_f32(y0)) * 256.0 + 0.5);
        let wy0 = 256u32.saturating_sub(wy1);

        let row0 = unsafe { base.add(y0 * row_pitch) };
        let row1 = unsafe { base.add(y1 * row_pitch) };
        let dst_row = dy * region.dst_w * 4;

        for (dx, &(x0_off, x1_off, wx0, wx1)) in x_taps.iter().enumerate() {
            let p00 = unsafe { std::slice::from_raw_parts(row0.add(x0_off), 3) };
            let p10 = unsafe { std::slice::from_raw_parts(row0.add(x1_off), 3) };
            let p01 = unsafe { std::slice::from_raw_parts(row1.add(x0_off), 3) };
            let p11 = unsafe { std::slice::from_raw_parts(row1.add(x1_off), 3) };
            let out = &mut dst[dst_row + dx * 4..dst_row + dx * 4 + 4];
            for c in 0..3 {
                let top_mix = u32::from(p00[c]) * wx0 + u32::from(p10[c]) * wx1;
                let bot_mix = u32::from(p01[c]) * wx0 + u32::from(p11[c]) * wx1;
                out[c] = vetra_core::num::u32_to_u8((top_mix * wy0 + bot_mix * wy1 + 32_768) >> 16);
            }
            out[3] = 255;
        }
    }
}

fn compute_mip_crop_box(
    tex_w: u32,
    tex_h: u32,
    mip_level: u32,
    rel_x: usize,
    rel_y: usize,
    rel_w: usize,
    rel_h: usize,
) -> D3D11_BOX {
    let mip_tex_w = (tex_w >> mip_level).max(1);
    let mip_tex_h = (tex_h >> mip_level).max(1);
    let left =
        vetra_core::num::u64_to_u32((rel_x as u64 * u64::from(mip_tex_w)) / u64::from(tex_w))
            .min(mip_tex_w - 1);
    let top = vetra_core::num::u64_to_u32((rel_y as u64 * u64::from(mip_tex_h)) / u64::from(tex_h))
        .min(mip_tex_h - 1);
    let right = vetra_core::num::u64_to_u32(
        ((rel_x + rel_w) as u64 * u64::from(mip_tex_w)).div_ceil(u64::from(tex_w)),
    )
    .clamp(left + 1, mip_tex_w);
    let bottom = vetra_core::num::u64_to_u32(
        ((rel_y + rel_h) as u64 * u64::from(mip_tex_h)).div_ceil(u64::from(tex_h)),
    )
    .clamp(top + 1, mip_tex_h);
    D3D11_BOX {
        left,
        top,
        front: 0,
        right,
        bottom,
        back: 1,
    }
}

pub(super) struct DxgiMonitorDuplicator {
    monitor_rect: PhysicalRect,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    duplication: IDXGIOutputDuplication,
    downsampler: GpuTextureDownsampler,
    cached_bgra: Vec<u8>,
    cached_dims: (usize, usize),
}

impl DxgiMonitorDuplicator {
    pub(super) fn open(monitor_rect: PhysicalRect) -> Option<Self> {
        let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1().ok()? };
        let mut adapter_idx = 0u32;
        loop {
            let Ok(adapter) = (unsafe { factory.EnumAdapters1(adapter_idx) }) else {
                break;
            };
            adapter_idx += 1;

            let mut output_idx = 0u32;
            loop {
                let Ok(output) = (unsafe { adapter.EnumOutputs(output_idx) }) else {
                    break;
                };
                output_idx += 1;

                let Ok(desc) = (unsafe { output.GetDesc() }) else {
                    continue;
                };
                let rc = desc.DesktopCoordinates;
                let matches = rc.left == monitor_rect.left
                    && rc.top == monitor_rect.top
                    && rc.right == monitor_rect.left + monitor_rect.width
                    && rc.bottom == monitor_rect.top + monitor_rect.height;
                if !matches {
                    continue;
                }

                let adapter_base: IDXGIAdapter = adapter.cast().ok()?;
                let mut device: Option<ID3D11Device> = None;
                let mut context: Option<ID3D11DeviceContext> = None;
                unsafe {
                    D3D11CreateDevice(
                        &adapter_base,
                        D3D_DRIVER_TYPE_UNKNOWN,
                        windows::Win32::Foundation::HMODULE::default(),
                        D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                        None,
                        D3D11_SDK_VERSION,
                        Some(&raw mut device),
                        None,
                        Some(&raw mut context),
                    )
                    .ok()?;
                }
                let device = device?;
                let context = context?;
                let output1: IDXGIOutput1 = output.cast().ok()?;
                let duplication = unsafe { output1.DuplicateOutput(&device).ok()? };
                let mut this = Self {
                    monitor_rect,
                    device,
                    context,
                    duplication,
                    downsampler: GpuTextureDownsampler::new(),
                    cached_bgra: Vec::new(),
                    cached_dims: (0, 0),
                };
                this.downsampler.preallocate(
                    &this.device,
                    monitor_rect.width.cast_unsigned(),
                    monitor_rect.height.cast_unsigned(),
                    SCRIM_BLUR_WIDTH as usize,
                    SCRIM_BLUR_HEIGHT as usize,
                );
                return Some(this);
            }
        }
        None
    }

    #[cfg(test)]
    pub(super) fn staging_dimensions(&self) -> Option<(u32, u32)> {
        self.downsampler.staging_dimensions()
    }

    /// Primes the cached full-monitor BGRA frame right after entering fullscreen so a static
    /// fullscreen page (`DXGI_ERROR_WAIT_TIMEOUT`) still has an instant 0 ms capture on exit.
    pub(super) fn prime(&mut self, dst_w: usize, dst_h: usize) -> bool {
        let mut buf = vec![0u8; dst_w * dst_h * 4];
        let full = PhysicalRect {
            left: 0,
            top: 0,
            width: self.monitor_rect.width,
            height: self.monitor_rect.height,
        };
        for _ in 0..2 {
            if let Ok(true) = self.capture_downsampled_bgra(&mut buf, dst_w, dst_h, full, 50) {
                return true;
            }
        }
        false
    }

    /// Captures the current monitor frame (cropped to monitor-relative `rel_rect`) into a
    /// tightly packed `dst_w × dst_h` BGRA buffer.
    ///
    /// Returns `Ok(true)` on a fresh GPU frame, `Ok(false)` when no new DWM frame arrived
    /// (`DXGI_ERROR_WAIT_TIMEOUT`) and the cached frame was reused, or `Err(())` on failure.
    pub(super) fn capture_downsampled_bgra(
        &mut self,
        dst: &mut [u8],
        dst_w: usize,
        dst_h: usize,
        rel_rect: PhysicalRect,
        timeout_ms: u32,
    ) -> Result<bool, ()> {
        let expected = dst_w.saturating_mul(dst_h).saturating_mul(4);
        if dst.len() < expected || dst_w == 0 || dst_h == 0 {
            return Err(());
        }

        let mut frame_info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource = None;
        let acquire_res = unsafe {
            self.duplication
                .AcquireNextFrame(timeout_ms, &raw mut frame_info, &raw mut resource)
        };
        match acquire_res {
            Ok(()) => {
                let mut frame_released = false;
                let is_valid_frame =
                    frame_info.LastPresentTime != 0 || frame_info.AccumulatedFrames != 0;
                let result = if is_valid_frame {
                    if let Some(res) = resource
                        && let Ok(desktop_tex) = res.cast::<ID3D11Texture2D>()
                    {
                        let duplication = &self.duplication;
                        let copy_res = self.downsampler.downsample_to_bgra(
                            &self.device,
                            &self.context,
                            &desktop_tex,
                            dst,
                            dst_w,
                            dst_h,
                            rel_rect,
                            || {
                                if !frame_released {
                                    frame_released = true;
                                    let _ = unsafe { duplication.ReleaseFrame() };
                                }
                            },
                        );
                        if copy_res.is_ok() {
                            if rel_rect.left == 0
                                && rel_rect.top == 0
                                && rel_rect.width == self.monitor_rect.width
                                && rel_rect.height == self.monitor_rect.height
                            {
                                self.cached_bgra.clear();
                                self.cached_bgra.extend_from_slice(&dst[..expected]);
                                self.cached_dims = (dst_w, dst_h);
                            }
                            Ok(true)
                        } else {
                            Err(())
                        }
                    } else {
                        Err(())
                    }
                } else {
                    // First call after `DuplicateOutput` can return an empty frame; reuse cache
                    // if available or let the caller retry/fall back.
                    if self.cached_dims == (dst_w, dst_h) && self.cached_bgra.len() == expected {
                        dst[..expected].copy_from_slice(&self.cached_bgra);
                        Ok(false)
                    } else {
                        Err(())
                    }
                };
                if !frame_released {
                    let _ = unsafe { self.duplication.ReleaseFrame() };
                }
                result
            }
            Err(err) if err.code() == DXGI_ERROR_WAIT_TIMEOUT => {
                if self.cached_dims == (dst_w, dst_h) && self.cached_bgra.len() == expected {
                    dst[..expected].copy_from_slice(&self.cached_bgra);
                    Ok(false)
                } else {
                    Err(())
                }
            }
            Err(_) => Err(()),
        }
    }
}

/// Reusable low-resolution 32-bit DIB used to capture and blur the source frame, then upload
/// it atomically to `blur_src_hwnd` (`UpdateLayeredWindow`, ~0.1 ms) so DWM scales and fades
/// it on the GPU at native monitor refresh rate (60–240 Hz) with zero CPU `StretchBlt`.
pub(super) struct CachedScrimBlur {
    mem_dc: HDC,
    bmp: HBITMAP,
    bits: *mut u8,
    old_obj: HGDIOBJ,
    width: i32,
    height: i32,
}

impl CachedScrimBlur {
    pub(super) fn new() -> Self {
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

    pub(super) fn capture_blur_and_upload(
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

pub(super) fn create_blur_src_hwnd() -> HWND {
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

fn create_scrim_hwnd() -> (HWND, HBRUSH) {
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

fn hide_freeze_overlay(freeze_hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(freeze_hwnd, SW_HIDE);
    }
}

fn drain_overlay_messages(overlay_hwnd: HWND) -> bool {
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
fn is_hwnd_above(target: HWND, reference: HWND) -> bool {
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

fn wait_vsync_hold(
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

fn update_thumbnail(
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

fn place_scrim_rect(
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

fn animate_scrim_alpha(
    overlay_hwnd: HWND,
    scrim_hwnd: HWND,
    duration: Duration,
    fade_in: bool,
    is_current: &impl Fn() -> bool,
) -> u32 {
    let start = Instant::now();
    let mut frames = 0u32;
    while is_current() && drain_overlay_messages(overlay_hwnd) {
        let elapsed = start.elapsed();
        let alpha = sample_scrim_alpha(elapsed, duration, fade_in);
        unsafe {
            let _ = SetLayeredWindowAttributes(scrim_hwnd, 0, alpha, LWA_ALPHA);
        }
        frames += 1;
        if elapsed >= duration {
            break;
        }
        unsafe {
            let _ = DwmFlush();
        }
    }
    if is_current() {
        let final_alpha = if fade_in { 255 } else { 0 };
        unsafe {
            let _ = SetLayeredWindowAttributes(scrim_hwnd, 0, final_alpha, LWA_ALPHA);
            let _ = DwmFlush();
        }
    }
    frames
}

fn animate_scrim_morph(
    overlay_hwnd: HWND,
    scrim_hwnd: HWND,
    monitor_rect: PhysicalRect,
    from_rect: PhysicalRect,
    to_rect: PhysicalRect,
    is_current: &impl Fn() -> bool,
) -> u32 {
    let start = Instant::now();
    let mut frames = 0u32;
    while is_current() && drain_overlay_messages(overlay_hwnd) {
        let elapsed = start.elapsed();
        let cur = sample_scrim_morph_rect(from_rect, to_rect, elapsed);
        place_scrim_rect(scrim_hwnd, monitor_rect, cur, false);
        frames += 1;
        if elapsed >= SCRIM_MORPH_DURATION {
            break;
        }
        unsafe {
            let _ = DwmFlush();
        }
    }
    if is_current() {
        place_scrim_rect(scrim_hwnd, monitor_rect, to_rect, false);
        unsafe {
            let _ = DwmFlush();
        }
    }
    frames
}

fn animate_blur_thumb_morph(
    overlay_hwnd: HWND,
    thumb: isize,
    src_rect: Option<PhysicalRect>,
    from_rect: PhysicalRect,
    to_rect: PhysicalRect,
    is_current: &impl Fn() -> bool,
) -> u32 {
    let start = Instant::now();
    let mut frames = 0u32;
    while is_current() && drain_overlay_messages(overlay_hwnd) {
        let elapsed = start.elapsed();
        let cur = sample_scrim_morph_rect(from_rect, to_rect, elapsed);
        update_thumbnail(thumb, cur, src_rect, 255);
        frames += 1;
        if elapsed >= SCRIM_MORPH_DURATION {
            break;
        }
        unsafe {
            let _ = DwmFlush();
        }
    }
    if is_current() {
        update_thumbnail(thumb, to_rect, src_rect, 255);
        unsafe {
            let _ = DwmFlush();
        }
    }
    frames
}

fn animate_blur_thumb_fade_out(
    overlay_hwnd: HWND,
    thumb: isize,
    src_rect: Option<PhysicalRect>,
    target_rect: PhysicalRect,
    is_current: &impl Fn() -> bool,
) -> u32 {
    let start = Instant::now();
    let mut frames = 0u32;
    while is_current() && drain_overlay_messages(overlay_hwnd) {
        let elapsed = start.elapsed();
        let alpha = sample_scrim_alpha(elapsed, SCRIM_FADE_OUT_DURATION, false);
        update_thumbnail(thumb, target_rect, src_rect, alpha);
        frames += 1;
        if elapsed >= SCRIM_FADE_OUT_DURATION {
            break;
        }
        unsafe {
            let _ = DwmFlush();
        }
    }
    if is_current() {
        update_thumbnail(thumb, target_rect, src_rect, 0);
        unsafe {
            let _ = DwmFlush();
        }
    }
    frames
}

struct ScrimZoomContext<'a, F: Fn() -> bool> {
    overlay_hwnd: HWND,
    scrim_hwnd: HWND,
    blur_src_hwnd: HWND,
    main_hwnd: HWND,
    monitor_rect: PhysicalRect,
    from_rect: PhysicalRect,
    to_rect: PhysicalRect,
    entering: bool,
    on_scrim_opaque: &'a mut Option<Box<dyn FnOnce() + Send + 'static>>,
    on_apply: &'a mut Option<Box<dyn FnOnce() + Send + 'static>>,
    t0: Instant,
    is_current: &'a F,
}

impl<F: Fn() -> bool> ScrimZoomContext<'_, F> {
    fn notify_scrim_opaque(&mut self, mode: &'static str) {
        tracing::debug!(
            t_ms = format_args!("{:.1}", self.t0.elapsed().as_secs_f32() * 1000.0),
            entering = self.entering,
            mode,
            "fs_anim scrim opaque"
        );
        if (self.is_current)()
            && let Some(f) = self.on_scrim_opaque.take()
        {
            f();
        }
    }

    fn apply_and_hold(&mut self, hold_hwnd: HWND, duration: Duration) {
        if !(self.is_current)() {
            return;
        }
        if let Some(f) = self.on_apply.take() {
            f();
        }
        wait_vsync_hold(
            self.overlay_hwnd,
            duration,
            Some(hold_hwnd),
            self.is_current,
        );
        tracing::debug!(
            t_ms = format_args!("{:.1}", self.t0.elapsed().as_secs_f32() * 1000.0),
            entering = self.entering,
            main_above_scrim = is_hwnd_above(self.main_hwnd, hold_hwnd),
            "fs_anim scrim hold_done"
        );
    }

    fn resolve_exit_target_rect(&self) -> PhysicalRect {
        match query_window_visual_geometry(self.main_hwnd as usize) {
            Some(geom) if geom.monitor == self.monitor_rect => {
                geom.visible.relative_to(self.monitor_rect)
            }
            _ => self.to_rect,
        }
    }

    fn run_dwm_blur(&mut self, blur_thumb: isize) {
        let blur_src_rect = Some(PhysicalRect {
            left: 0,
            top: 0,
            width: SCRIM_BLUR_WIDTH,
            height: SCRIM_BLUR_HEIGHT,
        });
        // 1. Show the blurred thumbnail over `from_rect` immediately opaque so Chromium's
        //    async HTML5 fullscreen layout change cannot flash through.
        update_thumbnail(blur_thumb, self.from_rect, blur_src_rect, 255);
        unsafe {
            let _ = SetWindowPos(
                self.overlay_hwnd,
                HWND_TOPMOST,
                self.monitor_rect.left,
                self.monitor_rect.top,
                self.monitor_rect.width,
                self.monitor_rect.height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
            );
            let _ = DwmFlush();
        }
        self.notify_scrim_opaque("dwm_blur");

        let final_rect = if self.entering {
            // 2a. ENTER: smoothly expand the blurred glass from windowed bounds to full
            //     monitor on the GPU at native refresh rate.
            let morph_frames = animate_blur_thumb_morph(
                self.overlay_hwnd,
                blur_thumb,
                blur_src_rect,
                self.from_rect,
                self.to_rect,
                self.is_current,
            );
            tracing::debug!(
                t_ms = format_args!("{:.1}", self.t0.elapsed().as_secs_f32() * 1000.0),
                entering = true,
                morph_frames,
                "fs_anim scrim morph_done"
            );
            // 3a. Resize the real browser + CEF behind the full-monitor blurred glass.
            self.apply_and_hold(self.overlay_hwnd, SCRIM_ENTER_SETTLE_HOLD);
            self.to_rect
        } else {
            // 2b. EXIT: restore the real browser + CEF behind the full-monitor blurred glass.
            self.apply_and_hold(self.overlay_hwnd, SCRIM_EXIT_SETTLE_HOLD);
            // 3b. Query actual restored window bounds and smoothly shrink the blurred glass
            //     to land 1:1 on the restored frame.
            let target_rect = self.resolve_exit_target_rect();
            let morph_frames = animate_blur_thumb_morph(
                self.overlay_hwnd,
                blur_thumb,
                blur_src_rect,
                self.from_rect,
                target_rect,
                self.is_current,
            );
            tracing::debug!(
                t_ms = format_args!("{:.1}", self.t0.elapsed().as_secs_f32() * 1000.0),
                entering = false,
                morph_frames,
                ?target_rect,
                "fs_anim scrim morph_done"
            );
            target_rect
        };

        // 4. Symmetrically fade out the blurred glass on the GPU over the settled target.
        let fade_out_frames = animate_blur_thumb_fade_out(
            self.overlay_hwnd,
            blur_thumb,
            blur_src_rect,
            final_rect,
            self.is_current,
        );
        unsafe {
            let _ = DwmUnregisterThumbnail(blur_thumb);
            let _ = ShowWindow(self.overlay_hwnd, SW_HIDE);
            let _ = ShowWindow(self.blur_src_hwnd, SW_HIDE);
        }
        tracing::debug!(
            t_ms = format_args!("{:.1}", self.t0.elapsed().as_secs_f32() * 1000.0),
            entering = self.entering,
            fade_out_frames,
            "fs_anim scrim reveal_done"
        );
    }

    fn run_solid_fallback(&mut self) {
        if !self.blur_src_hwnd.is_null() {
            unsafe {
                let _ = ShowWindow(self.blur_src_hwnd, SW_HIDE);
            }
        }
        if self.scrim_hwnd.is_null() {
            if let Some(f) = self.on_apply.take() {
                f();
            }
            return;
        }

        unsafe {
            let _ = SetLayeredWindowAttributes(self.scrim_hwnd, 0, 255, LWA_ALPHA);
            let _ = InvalidateRect(self.scrim_hwnd, std::ptr::null(), 0);
        }
        place_scrim_rect(self.scrim_hwnd, self.monitor_rect, self.from_rect, true);
        self.notify_scrim_opaque("solid_fallback");

        if self.entering {
            let morph_frames = animate_scrim_morph(
                self.overlay_hwnd,
                self.scrim_hwnd,
                self.monitor_rect,
                self.from_rect,
                self.to_rect,
                self.is_current,
            );
            tracing::debug!(
                t_ms = format_args!("{:.1}", self.t0.elapsed().as_secs_f32() * 1000.0),
                entering = true,
                morph_frames,
                "fs_anim scrim morph_done"
            );
            self.apply_and_hold(self.scrim_hwnd, SCRIM_ENTER_SETTLE_HOLD);
        } else {
            self.apply_and_hold(self.scrim_hwnd, SCRIM_EXIT_SETTLE_HOLD);
            let target_rect = self.resolve_exit_target_rect();
            let morph_frames = animate_scrim_morph(
                self.overlay_hwnd,
                self.scrim_hwnd,
                self.monitor_rect,
                self.from_rect,
                target_rect,
                self.is_current,
            );
            tracing::debug!(
                t_ms = format_args!("{:.1}", self.t0.elapsed().as_secs_f32() * 1000.0),
                entering = false,
                morph_frames,
                ?target_rect,
                "fs_anim scrim morph_done"
            );
        }

        let fade_out_frames = animate_scrim_alpha(
            self.overlay_hwnd,
            self.scrim_hwnd,
            SCRIM_FADE_OUT_DURATION,
            false,
            self.is_current,
        );
        unsafe {
            let _ = ShowWindow(self.scrim_hwnd, SW_HIDE);
        }
        tracing::debug!(
            t_ms = format_args!("{:.1}", self.t0.elapsed().as_secs_f32() * 1000.0),
            entering = self.entering,
            fade_out_frames,
            "fs_anim scrim reveal_done"
        );
    }
}

fn execute_scrim_zoom_transition<F: Fn() -> bool>(
    ctx: &mut ScrimZoomContext<'_, F>,
    scrim_blur: &mut CachedScrimBlur,
    dxgi_dupl: &mut Option<DxgiMonitorDuplicator>,
    scrim_color_rgb: (u8, u8, u8),
) {
    // Capture and intentionally blur the current source frame into a compact 128×72 layered
    // off-screen window, then scale and fade it on the GPU via `DwmRegisterThumbnail` on
    // `overlay_hwnd` (0.05 ms/frame, native refresh rate, smooth hardware filtering).
    SCRIM_BG_COLORREF.store(rgb_to_colorref(scrim_color_rgb), Ordering::Relaxed);
    let blur_ready = scrim_blur.capture_blur_and_upload(
        ctx.blur_src_hwnd,
        ctx.monitor_rect,
        ctx.from_rect,
        dxgi_dupl,
    );
    let mut blur_thumb: isize = 0;
    if blur_ready && (ctx.is_current)() {
        let hr = unsafe {
            DwmRegisterThumbnail(ctx.overlay_hwnd, ctx.blur_src_hwnd, &raw mut blur_thumb)
        };
        if hr < 0 {
            blur_thumb = 0;
        }
    }

    if blur_thumb != 0 {
        ctx.run_dwm_blur(blur_thumb);
    } else {
        ctx.run_solid_fallback();
    }
}

fn run_dwm_thumb_morph(
    overlay_hwnd: HWND,
    thumb: isize,
    from_rect: PhysicalRect,
    to_rect: PhysicalRect,
    source_rect: Option<PhysicalRect>,
    is_current: &impl Fn() -> bool,
) -> u32 {
    let morph_start = Instant::now();
    let mut morph_frames = 0u32;
    while is_current() && drain_overlay_messages(overlay_hwnd) {
        let elapsed = morph_start.elapsed();
        let cur = sample_dwm_morph_rect(from_rect, to_rect, elapsed);
        update_thumbnail(thumb, cur, source_rect, 255);
        morph_frames += 1;
        if elapsed >= DWM_MORPH_DURATION {
            break;
        }
        unsafe {
            let _ = DwmFlush();
        }
    }
    morph_frames
}

fn run_dwm_thumb_fade_out(
    overlay_hwnd: HWND,
    thumb: isize,
    target_rect: PhysicalRect,
    source_rect: Option<PhysicalRect>,
    is_current: &impl Fn() -> bool,
) {
    let fade_start = Instant::now();
    while is_current() && drain_overlay_messages(overlay_hwnd) {
        let elapsed = fade_start.elapsed();
        let t =
            (elapsed.as_secs_f32() / DWM_SETTLE_FADE_OUT_DURATION.as_secs_f32()).clamp(0.0, 1.0);
        let opacity = vetra_core::num::f32_to_u8(((1.0 - t) * 255.0).round().clamp(0.0, 255.0));
        update_thumbnail(thumb, target_rect, source_rect, opacity);
        if elapsed >= DWM_SETTLE_FADE_OUT_DURATION {
            break;
        }
        unsafe {
            let _ = DwmFlush();
        }
    }
}

struct DwmTransitionRunner<'a, F: Fn() -> bool> {
    overlay_hwnd: HWND,
    freeze_hwnd: HWND,
    main_hwnd: HWND,
    monitor_rect: PhysicalRect,
    from_rect: PhysicalRect,
    to_rect: PhysicalRect,
    source_rect: Option<PhysicalRect>,
    on_apply: &'a mut Option<Box<dyn FnOnce() + Send + 'static>>,
    t0: Instant,
    is_current: &'a F,
}

impl<F: Fn() -> bool> DwmTransitionRunner<'_, F> {
    fn apply_behind_freeze(
        &mut self,
        freeze_active: bool,
        hold_duration: Duration,
        phase_label: &'static str,
    ) {
        if !(self.is_current)() {
            return;
        }
        if let Some(f) = self.on_apply.take() {
            f();
        }
        tracing::debug!(
            t_ms = format_args!("{:.1}", self.t0.elapsed().as_secs_f32() * 1000.0),
            freeze_active,
            phase = phase_label,
            "fs_anim apply_sent"
        );
        wait_vsync_hold(
            self.overlay_hwnd,
            hold_duration,
            freeze_active.then_some(self.freeze_hwnd),
            self.is_current,
        );
        tracing::debug!(
            t_ms = format_args!("{:.1}", self.t0.elapsed().as_secs_f32() * 1000.0),
            main_above_freeze = freeze_active && is_hwnd_above(self.main_hwnd, self.freeze_hwnd),
            phase = phase_label,
            "fs_anim hold_done"
        );
    }

    fn execute_enter(&mut self, freeze_buf: &mut CachedFreezeBuffer) {
        // 1. Freeze the current full-monitor frame (desktop + taskbar + windowed Vetra) onto
        //    `freeze_hwnd` atomically via `UpdateLayeredWindow` BEFORE resizing `main_hwnd`.
        let freeze_active = freeze_buf.capture_and_show(self.freeze_hwnd, self.monitor_rect);

        // 2. Apply the real Win32 fullscreen toggle + CEF viewport resize behind `freeze_hwnd`
        //    and wait briefly so Blink renders at full monitor resolution before the morph starts.
        self.apply_behind_freeze(freeze_active, DWM_ENTER_SETTLE_HOLD, "enter");

        // 3. Place `overlay_hwnd` ABOVE `freeze_hwnd` and morph the live fullscreen DWM thumbnail.
        let mut thumb: isize = 0;
        let hr = if (self.is_current)() {
            unsafe { DwmRegisterThumbnail(self.overlay_hwnd, self.main_hwnd, &raw mut thumb) }
        } else {
            -1
        };
        tracing::debug!(
            t_ms = format_args!("{:.1}", self.t0.elapsed().as_secs_f32() * 1000.0),
            hr,
            thumb,
            "fs_anim enter thumb_register"
        );

        if hr < 0 || thumb == 0 {
            if freeze_active {
                hide_freeze_overlay(self.freeze_hwnd);
            }
            return;
        }

        // Start fully opaque right over `from_rect` so the expanding surface never
        // double-exposes over the frozen windowed frame underneath.
        update_thumbnail(thumb, self.from_rect, None, 255);
        unsafe {
            let _ = SetWindowPos(
                self.overlay_hwnd,
                HWND_TOPMOST,
                self.monitor_rect.left,
                self.monitor_rect.top,
                self.monitor_rect.width,
                self.monitor_rect.height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
            );
            if freeze_active {
                // Anchor `freeze_hwnd` immediately underneath `overlay_hwnd` so both sit
                // strictly above `main_hwnd` for the entire morph.
                let _ = SetWindowPos(
                    self.freeze_hwnd,
                    self.overlay_hwnd,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                );
            }
            let _ = DwmFlush();
        }

        let morph_frames = run_dwm_thumb_morph(
            self.overlay_hwnd,
            thumb,
            self.from_rect,
            self.to_rect,
            None,
            self.is_current,
        );
        tracing::debug!(
            t_ms = format_args!("{:.1}", self.t0.elapsed().as_secs_f32() * 1000.0),
            morph_frames,
            main_above_freeze = freeze_active && is_hwnd_above(self.main_hwnd, self.freeze_hwnd),
            "fs_anim enter morph_done"
        );

        // 4. Ensure DWM composites the final full-monitor opaque frame before hiding
        //    `freeze_hwnd` underneath, then briefly blend `overlay_hwnd` onto `main_hwnd`.
        if (self.is_current)() {
            update_thumbnail(thumb, self.to_rect, None, 255);
            unsafe {
                let _ = DwmFlush();
            }
        }
        if freeze_active {
            hide_freeze_overlay(self.freeze_hwnd);
        }

        run_dwm_thumb_fade_out(
            self.overlay_hwnd,
            thumb,
            self.to_rect,
            None,
            self.is_current,
        );
        unsafe {
            let _ = DwmUnregisterThumbnail(thumb);
            let _ = ShowWindow(self.overlay_hwnd, SW_HIDE);
        }
    }

    fn execute_exit(&mut self, freeze_buf: &mut CachedFreezeBuffer, main_hwnd_raw: usize) {
        // 1. Freeze the current full-monitor frame atomically via `UpdateLayeredWindow`.
        let freeze_active = freeze_buf.capture_and_show(self.freeze_hwnd, self.monitor_rect);

        // 2. Restore `main_hwnd` (with full chrome already rendered) + CEF behind `freeze_hwnd`.
        self.apply_behind_freeze(freeze_active, DWM_EXIT_SETTLE_HOLD, "exit");

        // 3. Query the actual restored window geometry (including title bar, excluding invisible
        //    7px DWM borders) so the shrink morph lands 1:1 on the real restored frame.
        let (target_rect, exit_source_rect) = match query_window_visual_geometry(main_hwnd_raw) {
            Some(geom) if geom.monitor == self.monitor_rect => {
                (geom.visible.relative_to(self.monitor_rect), geom.source)
            }
            _ => (self.to_rect, self.source_rect),
        };

        // 4. Show `overlay_hwnd`'s live DWM thumbnail of the already-restored `main_hwnd`,
        //    drop `freeze_hwnd`, and smoothly shrink `full -> target_rect`.
        let mut thumb: isize = 0;
        let hr = if (self.is_current)() {
            unsafe { DwmRegisterThumbnail(self.overlay_hwnd, self.main_hwnd, &raw mut thumb) }
        } else {
            -1
        };
        tracing::debug!(
            t_ms = format_args!("{:.1}", self.t0.elapsed().as_secs_f32() * 1000.0),
            hr,
            thumb,
            ?target_rect,
            "fs_anim exit thumb_register"
        );

        if hr < 0 || thumb == 0 {
            if freeze_active {
                hide_freeze_overlay(self.freeze_hwnd);
            }
            return;
        }

        update_thumbnail(thumb, self.from_rect, exit_source_rect, 255);
        unsafe {
            let _ = SetWindowPos(
                self.overlay_hwnd,
                HWND_TOPMOST,
                self.monitor_rect.left,
                self.monitor_rect.top,
                self.monitor_rect.width,
                self.monitor_rect.height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
            );
            let _ = DwmFlush();
        }
        // Drop `freeze_hwnd` cleanly once the opaque `overlay_hwnd` frame is composited so
        // the shrink morph never double-exposes over the frozen fullscreen frame.
        if freeze_active {
            hide_freeze_overlay(self.freeze_hwnd);
        }

        let morph_frames = run_dwm_thumb_morph(
            self.overlay_hwnd,
            thumb,
            self.from_rect,
            target_rect,
            exit_source_rect,
            self.is_current,
        );
        tracing::debug!(
            t_ms = format_args!("{:.1}", self.t0.elapsed().as_secs_f32() * 1000.0),
            morph_frames,
            "fs_anim exit morph_done"
        );

        run_dwm_thumb_fade_out(
            self.overlay_hwnd,
            thumb,
            target_rect,
            exit_source_rect,
            self.is_current,
        );
        unsafe {
            let _ = DwmUnregisterThumbnail(thumb);
            let _ = ShowWindow(self.overlay_hwnd, SW_HIDE);
        }
    }
}

fn update_dxgi_duplicator_after_scrim_zoom(
    dxgi_dupl: &mut Option<DxgiMonitorDuplicator>,
    monitor_rect: PhysicalRect,
    entering: bool,
    is_current: &impl Fn() -> bool,
) {
    if entering {
        // Prepare DXGI desktop duplication only while in HTML5 fullscreen so exiting
        // fullscreen captures the live frame in ~1–3 ms instead of 30–43 ms GDI readback.
        unsafe {
            let _ = DwmFlush();
        }
        if is_current() {
            let needs_open = dxgi_dupl
                .as_ref()
                .is_none_or(|d| d.monitor_rect != monitor_rect);
            if needs_open {
                *dxgi_dupl = DxgiMonitorDuplicator::open(monitor_rect);
            }
            if let Some(dupl) = dxgi_dupl.as_mut() {
                let primed = dupl.prime(SCRIM_BLUR_WIDTH as usize, SCRIM_BLUR_HEIGHT as usize);
                tracing::debug!(primed, "fs_anim dxgi duplicator ready for exit");
            }
        }
    } else {
        // Release DXGI duplication once back in windowed mode so normal browsing
        // holds zero background capture sessions.
        *dxgi_dupl = None;
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "Win32 D3D11/DWM transition pipeline passes explicit surface geometry and handles"
)]
fn execute_transition(
    overlay_hwnd: HWND,
    freeze_hwnd: HWND,
    scrim_hwnd: HWND,
    blur_src_hwnd: HWND,
    freeze_buf: &mut CachedFreezeBuffer,
    scrim_blur: &mut CachedScrimBlur,
    dxgi_dupl: &mut Option<DxgiMonitorDuplicator>,
    req: DwmTransitionRequest,
    generation: &AtomicU64,
) {
    let mut on_scrim_opaque = req.on_scrim_opaque;
    let mut on_apply = Some(req.on_apply_fullscreen);
    let mut on_complete = Some(req.on_complete);

    let main_hwnd = req.main_hwnd_raw as HWND;
    if main_hwnd.is_null() || unsafe { IsWindow(main_hwnd) } == 0 {
        if let Some(f) = on_apply.take() {
            f();
        }
        if let Some(f) = on_complete.take() {
            f();
        }
        return;
    }

    let is_current = || generation.load(Ordering::SeqCst) == req.generation;
    if !is_current() {
        return;
    }

    let t0 = Instant::now();
    tracing::debug!(
        gen = req.generation,
        entering = req.entering,
        style = ?req.style,
        from = ?req.from_rect,
        to = ?req.to_rect,
        mon = ?req.monitor_rect,
        "fs_anim start"
    );

    if req.style == DwmTransitionStyle::ScrimZoom {
        let mut scrim_ctx = ScrimZoomContext {
            overlay_hwnd,
            scrim_hwnd,
            blur_src_hwnd,
            main_hwnd,
            monitor_rect: req.monitor_rect,
            from_rect: req.from_rect,
            to_rect: req.to_rect,
            entering: req.entering,
            on_scrim_opaque: &mut on_scrim_opaque,
            on_apply: &mut on_apply,
            t0,
            is_current: &is_current,
        };
        execute_scrim_zoom_transition(&mut scrim_ctx, scrim_blur, dxgi_dupl, req.scrim_color_rgb);
        tracing::debug!(
            t_ms = format_args!("{:.1}", t0.elapsed().as_secs_f32() * 1000.0),
            gen = req.generation,
            entering = req.entering,
            style = ?req.style,
            still_current = is_current(),
            "fs_anim complete"
        );
        if is_current() {
            if let Some(f) = on_apply.take() {
                f();
            }
            if let Some(f) = on_complete.take() {
                f();
            }
            update_dxgi_duplicator_after_scrim_zoom(
                dxgi_dupl,
                req.monitor_rect,
                req.entering,
                &is_current,
            );
        }
        return;
    }

    let mut runner = DwmTransitionRunner {
        overlay_hwnd,
        freeze_hwnd,
        main_hwnd,
        monitor_rect: req.monitor_rect,
        from_rect: req.from_rect,
        to_rect: req.to_rect,
        source_rect: req.source_rect,
        on_apply: &mut on_apply,
        t0,
        is_current: &is_current,
    };
    if req.entering {
        runner.execute_enter(freeze_buf);
    } else {
        runner.execute_exit(freeze_buf, req.main_hwnd_raw);
    }

    tracing::debug!(
        t_ms = format_args!("{:.1}", t0.elapsed().as_secs_f32() * 1000.0),
        gen = req.generation,
        entering = req.entering,
        still_current = is_current(),
        "fs_anim complete"
    );

    if is_current() {
        if let Some(f) = on_apply.take() {
            f();
        }
        if let Some(f) = on_complete.take() {
            f();
        }
    }
}

pub fn run_dwm_overlay_thread(
    rx: &Receiver<DwmTransitionRequest>,
    generation: &Arc<AtomicU64>,
    wake_hwnd: &Arc<AtomicUsize>,
) {
    let overlay_hwnd = create_overlay_hwnd();
    if overlay_hwnd.is_null() {
        return;
    }
    let freeze_hwnd = create_freeze_hwnd();
    let (scrim_hwnd, scrim_brush) = create_scrim_hwnd();
    let blur_src_hwnd = create_blur_src_hwnd();
    let mut freeze_buf = CachedFreezeBuffer::new();
    let mut scrim_blur = CachedScrimBlur::new();
    let mut dxgi_dupl: Option<DxgiMonitorDuplicator> = None;
    wake_hwnd.store(overlay_hwnd as usize, Ordering::SeqCst);

    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&raw mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if msg.message == WM_APP_QUIT || (msg.message == WM_CLOSE && msg.hwnd == overlay_hwnd) {
                break;
            }
            let _ = TranslateMessage(&raw const msg);
            let _ = DispatchMessageW(&raw const msg);

            // Drain queued requests, keeping only the latest generation.
            let mut latest: Option<DwmTransitionRequest> = None;
            while let Ok(req) = rx.try_recv() {
                latest = Some(req);
            }
            if let Some(req) = latest {
                execute_transition(
                    overlay_hwnd,
                    freeze_hwnd,
                    scrim_hwnd,
                    blur_src_hwnd,
                    &mut freeze_buf,
                    &mut scrim_blur,
                    &mut dxgi_dupl,
                    req,
                    generation,
                );
            }
        }
        wake_hwnd.store(0, Ordering::SeqCst);
        drop(dxgi_dupl);
        scrim_blur.release();
        if !blur_src_hwnd.is_null() {
            let _ = DestroyWindow(blur_src_hwnd);
        }
        if !scrim_hwnd.is_null() {
            let _ = DestroyWindow(scrim_hwnd);
        }
        if !scrim_brush.is_null() {
            let _ = DeleteObject(scrim_brush.cast());
        }
        if !freeze_hwnd.is_null() {
            let _ = DestroyWindow(freeze_hwnd);
        }
        let _ = DestroyWindow(overlay_hwnd);
    }
}
