use super::super::{PhysicalRect, select_gpu_mip_level};
use super::windows::{SCRIM_BLUR_HEIGHT, SCRIM_BLUR_WIDTH};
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
pub(in crate::fullscreen_anim) struct GpuTextureDownsampler {
    mip_chain: Option<GpuMipChain>,
    staging: Option<(u32, u32, ID3D11Texture2D)>,
}

impl GpuTextureDownsampler {
    pub(in crate::fullscreen_anim) fn new() -> Self {
        Self {
            mip_chain: None,
            staging: None,
        }
    }

    pub(in crate::fullscreen_anim) fn preallocate(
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
    pub(in crate::fullscreen_anim) fn staging_dimensions(&self) -> Option<(u32, u32)> {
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
    pub(in crate::fullscreen_anim) fn downsample_to_bgra(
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

pub(in crate::fullscreen_anim) struct DxgiMonitorDuplicator {
    pub(super) monitor_rect: PhysicalRect,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    duplication: IDXGIOutputDuplication,
    downsampler: GpuTextureDownsampler,
    cached_bgra: Vec<u8>,
    cached_dims: (usize, usize),
}

impl DxgiMonitorDuplicator {
    pub(in crate::fullscreen_anim) fn open(monitor_rect: PhysicalRect) -> Option<Self> {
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
    pub(in crate::fullscreen_anim) fn staging_dimensions(&self) -> Option<(u32, u32)> {
        self.downsampler.staging_dimensions()
    }

    /// Primes the cached full-monitor BGRA frame right after entering fullscreen so a static
    /// fullscreen page (`DXGI_ERROR_WAIT_TIMEOUT`) still has an instant 0 ms capture on exit.
    pub(in crate::fullscreen_anim) fn prime(&mut self, dst_w: usize, dst_h: usize) -> bool {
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
    pub(in crate::fullscreen_anim) fn capture_downsampled_bgra(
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
