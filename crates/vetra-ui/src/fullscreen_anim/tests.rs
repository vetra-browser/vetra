use super::*;

#[test]
fn physical_rect_relative_and_intersection_handle_secondary_monitors() {
    let secondary = PhysicalRect {
        left: -1920,
        top: 0,
        width: 1920,
        height: 1080,
    };
    let win = PhysicalRect {
        left: -1620,
        top: 150,
        width: 1200,
        height: 750,
    };
    assert_eq!(
        win.relative_to(secondary),
        PhysicalRect {
            left: 300,
            top: 150,
            width: 1200,
            height: 750,
        }
    );

    let overlapping = PhysicalRect {
        left: -2000,
        top: 20,
        width: 1000,
        height: 1100,
    };
    assert_eq!(
        overlapping.intersect(secondary),
        Some(PhysicalRect {
            left: -1920,
            top: 20,
            width: 920,
            height: 1060,
        })
    );
}

#[test]
fn sample_dwm_morph_rect_starts_at_from_and_settles_at_to() {
    let from = PhysicalRect {
        left: 200,
        top: 120,
        width: 1280,
        height: 720,
    };
    let to = PhysicalRect {
        left: 0,
        top: 0,
        width: 2560,
        height: 1440,
    };
    assert_eq!(sample_dwm_morph_rect(from, to, Duration::ZERO), from);
    let mid = sample_dwm_morph_rect(from, to, Duration::from_millis(80));
    assert!(mid.left < from.left && mid.left > to.left);
    assert!(mid.width > from.width && mid.width < to.width);
    assert_eq!(sample_dwm_morph_rect(from, to, DWM_MORPH_DURATION), to);
}

#[test]
fn scrim_morph_and_alpha_samples_settle_symmetrically() {
    let windowed = PhysicalRect {
        left: 120,
        top: 60,
        width: 1280,
        height: 850,
    };
    let full = PhysicalRect {
        left: 0,
        top: 0,
        width: 2560,
        height: 1440,
    };

    assert_eq!(
        sample_scrim_morph_rect(windowed, full, Duration::ZERO),
        windowed
    );
    let mid_enter = sample_scrim_morph_rect(windowed, full, Duration::from_millis(75));
    assert!(mid_enter.width > windowed.width && mid_enter.width < full.width);
    assert!(mid_enter.left < windowed.left && mid_enter.left > full.left);
    assert_eq!(
        sample_scrim_morph_rect(windowed, full, SCRIM_MORPH_DURATION),
        full
    );

    assert_eq!(
        sample_scrim_morph_rect(full, windowed, Duration::ZERO),
        full
    );
    let mid_exit = sample_scrim_morph_rect(full, windowed, Duration::from_millis(75));
    assert!(mid_exit.width < full.width && mid_exit.width > windowed.width);
    assert_eq!(
        sample_scrim_morph_rect(full, windowed, SCRIM_MORPH_DURATION),
        windowed
    );

    assert_eq!(
        sample_scrim_alpha(Duration::ZERO, SCRIM_FADE_OUT_DURATION, true),
        0
    );
    assert_eq!(
        sample_scrim_alpha(SCRIM_FADE_OUT_DURATION, SCRIM_FADE_OUT_DURATION, true),
        255
    );
    assert_eq!(
        sample_scrim_alpha(Duration::ZERO, SCRIM_FADE_OUT_DURATION, false),
        255
    );
    assert_eq!(
        sample_scrim_alpha(SCRIM_FADE_OUT_DURATION, SCRIM_FADE_OUT_DURATION, false),
        0
    );
}

#[test]
fn box_blur_preserves_solid_frame_and_softens_sharp_edge() {
    assert_eq!(rgb_to_colorref((0x14, 0x16, 0x1C)), 0x001C_1614);

    let w = 16;
    let h = 12;
    let mut solid = vec![0u8; w * h * 4];
    for px in solid.as_chunks_mut::<4>().0 {
        *px = [0x33, 0x66, 0x99, 0x00];
    }
    box_blur_bgra_in_place(&mut solid, w, h, 3, 3);
    for px in solid.as_chunks::<4>().0 {
        assert_eq!(px, &[0x33, 0x66, 0x99, 0xFF]);
    }

    let mut split = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let idx = (y * w + x) * 4;
            let v = if x < w / 2 { 0u8 } else { 255u8 };
            split[idx..idx + 4].copy_from_slice(&[v, v, v, 255]);
        }
    }
    box_blur_bgra_in_place(&mut split, w, h, 3, 3);
    let left_edge = split[(h / 2 * w) * 4];
    let mid_left = split[(h / 2 * w + w / 2 - 1) * 4];
    let mid_right = split[(h / 2 * w + w / 2) * 4];
    let right_edge = split[(h / 2 * w + w - 1) * 4];
    assert!(left_edge < mid_left);
    assert!(mid_left < mid_right);
    assert!(mid_right < right_edge);
    assert!(mid_left > 20 && mid_right < 235);
}

#[test]
fn gpu_mip_level_selection_keeps_staging_compact_across_resolutions() {
    // 4K (3840x2160) -> 128x72 picks mip 4 (240x135 = 129.6 KB vs 33.2 MB).
    assert_eq!(select_gpu_mip_level(3840, 2160, 128, 72, 12), 4);
    // QHD (2560x1440) -> 128x72 picks mip 4 (160x90 = 57.6 KB vs 14.7 MB).
    assert_eq!(select_gpu_mip_level(2560, 1440, 128, 72, 12), 4);
    // FHD (1920x1080) -> 128x72 picks mip 3 (240x135 = 129.6 KB vs 8.3 MB).
    assert_eq!(select_gpu_mip_level(1920, 1080, 128, 72, 11), 3);
    // 5K (5120x2880) -> 128x72 picks mip 5 (160x90 = 57.6 KB vs 59.0 MB).
    assert_eq!(select_gpu_mip_level(5120, 2880, 128, 72, 13), 5);
    // Small sources or single-mip textures stay at mip 0.
    assert_eq!(select_gpu_mip_level(200, 100, 128, 72, 8), 0);
    assert_eq!(select_gpu_mip_level(3840, 2160, 128, 72, 1), 0);
}

#[cfg(target_os = "windows")]
static DWM_DESKTOP_CAPTURE_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(target_os = "windows")]
#[test]
fn offscreen_blur_source_registers_valid_dwm_thumbnail() {
    use windows_sys::Win32::Foundation::SIZE;
    use windows_sys::Win32::Graphics::Dwm::{
        DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow;

    let _guard = DWM_DESKTOP_CAPTURE_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);

    let overlay = win32_impl::create_overlay_hwnd();
    let blur_src = win32_impl::create_blur_src_hwnd();
    assert!(!overlay.is_null(), "overlay hwnd should be created");
    assert!(!blur_src.is_null(), "blur source hwnd should be created");
    let mut blur = win32_impl::CachedScrimBlur::new();
    let mut dxgi_dupl = None;
    let test_rect = PhysicalRect {
        left: 0,
        top: 0,
        width: 320,
        height: 180,
    };
    let uploaded = blur.capture_blur_and_upload(blur_src, test_rect, test_rect, &mut dxgi_dupl);
    assert!(uploaded, "capture_blur_and_upload should succeed");
    unsafe {
        let mut thumb: isize = 0;
        let hr = DwmRegisterThumbnail(overlay, blur_src, &raw mut thumb);
        assert!(
            hr >= 0 && thumb != 0,
            "DwmRegisterThumbnail failed: hr={hr}"
        );
        let mut sz: SIZE = std::mem::zeroed();
        let hr_sz = DwmQueryThumbnailSourceSize(thumb, &raw mut sz);
        assert!(hr_sz >= 0, "DwmQueryThumbnailSourceSize failed: hr={hr_sz}");
        assert_eq!(sz.cx, win32_impl::SCRIM_BLUR_WIDTH);
        assert_eq!(sz.cy, win32_impl::SCRIM_BLUR_HEIGHT);
        let _ = DwmUnregisterThumbnail(thumb);
        let _ = DestroyWindow(blur_src);
        let _ = DestroyWindow(overlay);
    }
}

#[cfg(target_os = "windows")]
fn create_test_d3d11_device() -> (
    windows::Win32::Graphics::Direct3D11::ID3D11Device,
    windows::Win32::Graphics::Direct3D11::ID3D11DeviceContext,
) {
    use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
        ID3D11DeviceContext,
    };

    let mut device: Option<ID3D11Device> = None;
    let mut context: Option<ID3D11DeviceContext> = None;
    for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
        let ok = unsafe {
            D3D11CreateDevice(
                None,
                driver,
                windows::Win32::Foundation::HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&raw mut device),
                None,
                Some(&raw mut context),
            )
            .is_ok()
        };
        if ok && device.is_some() && context.is_some() {
            break;
        }
    }
    (
        device.expect("D3D11 device (hardware or WARP) should be available"),
        context.expect("D3D11 immediate context should be available"),
    )
}

#[cfg(target_os = "windows")]
fn create_quadrant_test_texture(
    device: &windows::Win32::Graphics::Direct3D11::ID3D11Device,
    src_w: usize,
    src_h: usize,
) -> windows::Win32::Graphics::Direct3D11::ID3D11Texture2D {
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_BIND_SHADER_RESOURCE, D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE2D_DESC,
        D3D11_USAGE_DEFAULT, ID3D11Texture2D,
    };
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};

    let mut src_pixels = vec![0u8; src_w * src_h * 4];
    for y in 0..src_h {
        for x in 0..src_w {
            let px = match (x >= src_w / 2, y >= src_h / 2) {
                // Top-left: solid blue with zero source alpha (output must force alpha=255).
                (false, false) => [240, 20, 10, 0],
                // Top-right: 1px black/white checkerboard (GPU 2x2 mip filtering averages to ~127).
                (true, false) => {
                    if (x + y) % 2 == 0 {
                        [255, 255, 255, 128]
                    } else {
                        [0, 0, 0, 128]
                    }
                }
                // Bottom-left: solid green.
                (false, true) => [15, 230, 25, 255],
                // Bottom-right: solid red.
                (true, true) => [20, 30, 235, 255],
            };
            let off = (y * src_w + x) * 4;
            src_pixels[off..off + 4].copy_from_slice(&px);
        }
    }

    let desc = D3D11_TEXTURE2D_DESC {
        Width: vetra_core::num::usize_to_u32(src_w),
        Height: vetra_core::num::usize_to_u32(src_h),
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let init = D3D11_SUBRESOURCE_DATA {
        pSysMem: src_pixels.as_ptr().cast(),
        SysMemPitch: vetra_core::num::usize_to_u32(src_w * 4),
        SysMemSlicePitch: 0,
    };
    let mut src_tex: Option<ID3D11Texture2D> = None;
    unsafe {
        device
            .CreateTexture2D(
                &raw const desc,
                Some(&raw const init),
                Some(&raw mut src_tex),
            )
            .expect("source texture creation should succeed");
    }
    src_tex.unwrap()
}

#[cfg(target_os = "windows")]
fn bgra_pixel_at(buf: &[u8], width: usize, x: usize, y: usize) -> [u8; 4] {
    let off = (y * width + x) * 4;
    [buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]
}

#[cfg(target_os = "windows")]
fn assert_quadrant_downsample_colors(dst: &[u8], dst_w: usize, dst_h: usize) {
    let tl = bgra_pixel_at(dst, dst_w, dst_w / 4, dst_h / 4);
    assert!(
        tl[0] > 220 && tl[1] < 40 && tl[2] < 30,
        "top-left blue: {tl:?}"
    );

    let tr = bgra_pixel_at(dst, dst_w, dst_w * 3 / 4, dst_h / 4);
    assert!(
        (110..=145).contains(&tr[0])
            && (110..=145).contains(&tr[1])
            && (110..=145).contains(&tr[2]),
        "top-right 1px checkerboard should be GPU box-filtered to mid-gray (~127), got {tr:?}"
    );

    let bl = bgra_pixel_at(dst, dst_w, dst_w / 4, dst_h * 3 / 4);
    assert!(
        bl[1] > 210 && bl[0] < 35 && bl[2] < 45,
        "bottom-left green: {bl:?}"
    );

    let br = bgra_pixel_at(dst, dst_w, dst_w * 3 / 4, dst_h * 3 / 4);
    assert!(
        br[2] > 215 && br[0] < 40 && br[1] < 50,
        "bottom-right red: {br:?}"
    );
}

#[cfg(target_os = "windows")]
#[test]
fn d3d11_downsampler_filters_on_gpu_with_compact_staging_and_subrect_crop() {
    let (device, context) = create_test_d3d11_device();
    let src_w = 1920usize;
    let src_h = 1080usize;
    let src_tex = create_quadrant_test_texture(&device, src_w, src_h);

    let dst_w = win32_impl::SCRIM_BLUR_WIDTH as usize;
    let dst_h = win32_impl::SCRIM_BLUR_HEIGHT as usize;
    let mut downsampler = win32_impl::GpuTextureDownsampler::new();
    downsampler.preallocate(
        &device,
        vetra_core::num::usize_to_u32(src_w),
        vetra_core::num::usize_to_u32(src_h),
        dst_w,
        dst_h,
    );
    assert_eq!(
        downsampler.staging_dimensions(),
        Some((240, 135)),
        "1920x1080 -> 128x72 should preallocate compact mip-3 staging (240x135), not full frame"
    );

    let mut dst = vec![0u8; dst_w * dst_h * 4];
    let mut released_count = 0usize;
    downsampler
        .downsample_to_bgra(
            &device,
            &context,
            &src_tex,
            &mut dst,
            dst_w,
            dst_h,
            PhysicalRect {
                left: 0,
                top: 0,
                width: vetra_core::num::usize_to_i32(src_w),
                height: vetra_core::num::usize_to_i32(src_h),
            },
            || released_count += 1,
        )
        .expect("GPU mip downsampling should succeed");
    assert_eq!(
        released_count, 1,
        "source release callback should fire once"
    );
    assert_eq!(downsampler.staging_dimensions(), Some((240, 135)));
    assert!(
        dst.as_chunks::<4>().0.iter().all(|px| px[3] == 255),
        "all output BGRA pixels must be opaque"
    );
    assert_quadrant_downsample_colors(&dst, dst_w, dst_h);

    // Sub-rectangle crop of only the bottom-right red quadrant must keep staging compact and
    // fill the entire 128x72 output with red.
    let mut crop_dst = vec![0u8; dst_w * dst_h * 4];
    downsampler
        .downsample_to_bgra(
            &device,
            &context,
            &src_tex,
            &mut crop_dst,
            dst_w,
            dst_h,
            PhysicalRect {
                left: vetra_core::num::usize_to_i32(src_w / 2),
                top: vetra_core::num::usize_to_i32(src_h / 2),
                width: vetra_core::num::usize_to_i32(src_w / 2),
                height: vetra_core::num::usize_to_i32(src_h / 2),
            },
            || {},
        )
        .expect("cropped GPU mip downsampling should succeed");
    let (crop_width, crop_height) = downsampler.staging_dimensions().unwrap();
    assert!(
        crop_width <= vetra_core::num::usize_to_u32(dst_w * 2)
            && crop_height <= vetra_core::num::usize_to_u32(dst_h * 2),
        "cropped capture staging must stay compact, got {crop_width}x{crop_height}"
    );
    for &(cx, cy) in &[(4, 4), (dst_w / 2, dst_h / 2), (dst_w - 5, dst_h - 5)] {
        let p = bgra_pixel_at(&crop_dst, dst_w, cx, cy);
        assert!(
            p[2] > 215 && p[0] < 40 && p[1] < 50 && p[3] == 255,
            "cropped bottom-right pixel at ({cx}, {cy}) should be solid red, got {p:?}"
        );
    }
}

#[cfg(target_os = "windows")]
fn query_primary_monitor_rect() -> PhysicalRect {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
    };

    unsafe {
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = vetra_core::num::usize_to_u32(std::mem::size_of::<MONITORINFO>());
        assert_ne!(GetMonitorInfoW(monitor, &raw mut info), 0);
        PhysicalRect::from_ltrb(
            info.rcMonitor.left,
            info.rcMonitor.top,
            info.rcMonitor.right,
            info.rcMonitor.bottom,
        )
        .expect("primary monitor rect should be valid")
    }
}

#[cfg(target_os = "windows")]
fn prime_duplicator_with_dwm_nudge(
    dupl: &mut win32_impl::DxgiMonitorDuplicator,
    mon_rect: PhysicalRect,
    w: usize,
    h: usize,
) {
    use windows_sys::Win32::Graphics::Dwm::DwmFlush;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, LWA_ALPHA, SW_SHOWNOACTIVATE, SetLayeredWindowAttributes,
        ShowWindow, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
        WS_EX_TRANSPARENT, WS_POPUP,
    };

    if dupl.prime(w, h) {
        return;
    }
    // `IDXGIOutputDuplication` emits no frame while the desktop is completely motionless.
    // Nudge DWM composition with a 1x1 alpha=1 click-through tool window so `prime()`
    // deterministically receives a real frame even on an idle monitor.
    let static_cls: [u16; 7] = [
        u16::from(b'S'),
        u16::from(b'T'),
        u16::from(b'A'),
        u16::from(b'T'),
        u16::from(b'I'),
        u16::from(b'C'),
        0,
    ];
    let empty_title: [u16; 1] = [0];
    let nudge_hwnd = unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            static_cls.as_ptr(),
            empty_title.as_ptr(),
            WS_POPUP,
            mon_rect.left,
            mon_rect.top,
            1,
            1,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    };
    if !nudge_hwnd.is_null() {
        unsafe {
            let _ = SetLayeredWindowAttributes(nudge_hwnd, 0, 1, LWA_ALPHA);
            let _ = ShowWindow(nudge_hwnd, SW_SHOWNOACTIVATE);
            let _ = DwmFlush();
        }
    }
    let primed = dupl.prime(w, h);
    if !nudge_hwnd.is_null() {
        unsafe {
            let _ = DestroyWindow(nudge_hwnd);
            let _ = DwmFlush();
        }
    }
    assert!(
        primed,
        "expected DXGI duplicator prime() to receive a frame after DWM composition nudge"
    );
}

#[cfg(target_os = "windows")]
#[test]
fn dxgi_duplicator_captures_primary_monitor_when_desktop_is_available() {
    let _guard = DWM_DESKTOP_CAPTURE_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mon_rect = query_primary_monitor_rect();

    let Some(mut dupl) = win32_impl::DxgiMonitorDuplicator::open(mon_rect) else {
        // Headless/non-interactive CI sessions deny DXGI Desktop Duplication; GDI fallback
        // covers those environments.
        return;
    };
    let w = win32_impl::SCRIM_BLUR_WIDTH as usize;
    let h = win32_impl::SCRIM_BLUR_HEIGHT as usize;
    let (init_width, init_height) = dupl
        .staging_dimensions()
        .expect("DxgiMonitorDuplicator::open should preallocate compact staging");
    assert!(
        init_width <= vetra_core::num::usize_to_u32(w * 2)
            && init_height <= vetra_core::num::usize_to_u32(h * 2),
        "DXGI staging buffer should be GPU-downsampled (<= {}x{}), got {}x{} for monitor {}x{}",
        w * 2,
        h * 2,
        init_width,
        init_height,
        mon_rect.width,
        mon_rect.height
    );

    prime_duplicator_with_dwm_nudge(&mut dupl, mon_rect, w, h);

    let mut buf = vec![0u8; w * h * 4];
    let full = PhysicalRect {
        left: 0,
        top: 0,
        width: mon_rect.width,
        height: mon_rect.height,
    };
    let res = dupl.capture_downsampled_bgra(&mut buf, w, h, full, 0);
    assert!(
        res.is_ok(),
        "DXGI capture_downsampled_bgra(timeout=0) should succeed after prime"
    );
    assert!(
        buf.as_chunks::<4>().0.iter().all(|px| px[3] == 255),
        "all captured BGRA pixels should be opaque"
    );
    let (post_width, post_height) = dupl
        .staging_dimensions()
        .expect("staging texture should remain allocated");
    assert!(
        post_width <= vetra_core::num::usize_to_u32(w * 2)
            && post_height <= vetra_core::num::usize_to_u32(h * 2),
        "DXGI staging buffer must stay compact after capture, got {post_width}x{post_height}"
    );

    // Consecutive 0 ms poll without forcing DWM composition verifies deterministic reuse of
    // the primed cache when no new desktop frame was presented (or seamless live update).
    let mut second_buf = vec![0u8; w * h * 4];
    let second_res = dupl.capture_downsampled_bgra(&mut second_buf, w, h, full, 0);
    assert!(
        second_res.is_ok(),
        "back-to-back 0 ms capture must succeed via cached or fresh frame"
    );
    assert!(
        second_buf.as_chunks::<4>().0.iter().all(|px| px[3] == 255),
        "cached/back-to-back BGRA pixels should be opaque"
    );
}
