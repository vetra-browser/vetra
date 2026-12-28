use gpui::App;

const BITMAPINFOHEADER_SIZE: usize = 40;
const BITMAPV5HEADER_SIZE: usize = 124;
const BI_RGB_COMPRESSION: u32 = 0;
const LCS_SRGB_COLORSPACE: u32 = 0x7352_4742;

fn validate_bgra_dimensions(width: u32, height: u32, top_down_bgra: &[u8]) -> Option<usize> {
    if width == 0 || height == 0 || width > (i32::MAX as u32) || height > (i32::MAX as u32) {
        return None;
    }
    let pixel_bytes = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    (top_down_bgra.len() == pixel_bytes).then_some(pixel_bytes)
}

/// Encodes a 32-bit bottom-up `CF_DIBV5` (`BITMAPV5HEADER` + straight-alpha BGRA pixels)
/// so alpha-aware Win32 consumers (Office, Paint, editors) preserve full transparency.
pub(crate) fn build_cf_dibv5_bytes(
    width: u32,
    height: u32,
    top_down_bgra: &[u8],
) -> Option<Vec<u8>> {
    let pixel_bytes = validate_bgra_dimensions(width, height, top_down_bgra)?;
    let total = BITMAPV5HEADER_SIZE.checked_add(pixel_bytes)?;
    let mut out = vec![0u8; total];

    out[0..4].copy_from_slice(&vetra_core::num::usize_to_u32(BITMAPV5HEADER_SIZE).to_le_bytes());
    out[4..8].copy_from_slice(&width.cast_signed().to_le_bytes());
    out[8..12].copy_from_slice(&height.cast_signed().to_le_bytes());
    out[12..14].copy_from_slice(&1u16.to_le_bytes());
    out[14..16].copy_from_slice(&32u16.to_le_bytes());
    out[16..20].copy_from_slice(&BI_RGB_COMPRESSION.to_le_bytes());
    out[20..24].copy_from_slice(&vetra_core::num::usize_to_u32(pixel_bytes).to_le_bytes());
    out[40..44].copy_from_slice(&0x00FF_0000_u32.to_le_bytes());
    out[44..48].copy_from_slice(&0x0000_FF00_u32.to_le_bytes());
    out[48..52].copy_from_slice(&0x0000_00FF_u32.to_le_bytes());
    out[52..56].copy_from_slice(&0xFF00_0000_u32.to_le_bytes());
    out[56..60].copy_from_slice(&LCS_SRGB_COLORSPACE.to_le_bytes());

    let stride = (width as usize) * 4;
    let h = height as usize;
    for row in 0..h {
        let src_start = (h - 1 - row) * stride;
        let dst_start = BITMAPV5HEADER_SIZE + row * stride;
        out[dst_start..dst_start + stride]
            .copy_from_slice(&top_down_bgra[src_start..src_start + stride]);
    }
    Some(out)
}

/// Encodes a 32-bit bottom-up `CF_DIB` (`BITMAPINFOHEADER` + white-composited opaque BGRX pixels)
/// so legacy GDI consumers that ignore the 4th byte never render transparent regions as black.
pub(crate) fn build_cf_dib_bytes(width: u32, height: u32, top_down_bgra: &[u8]) -> Option<Vec<u8>> {
    let pixel_bytes = validate_bgra_dimensions(width, height, top_down_bgra)?;
    let total = BITMAPINFOHEADER_SIZE.checked_add(pixel_bytes)?;
    let mut out = vec![0u8; total];

    out[0..4].copy_from_slice(&vetra_core::num::usize_to_u32(BITMAPINFOHEADER_SIZE).to_le_bytes());
    out[4..8].copy_from_slice(&width.cast_signed().to_le_bytes());
    out[8..12].copy_from_slice(&height.cast_signed().to_le_bytes());
    out[12..14].copy_from_slice(&1u16.to_le_bytes());
    out[14..16].copy_from_slice(&32u16.to_le_bytes());
    out[16..20].copy_from_slice(&BI_RGB_COMPRESSION.to_le_bytes());
    out[20..24].copy_from_slice(&vetra_core::num::usize_to_u32(pixel_bytes).to_le_bytes());

    let stride = (width as usize) * 4;
    let h = height as usize;
    for row in 0..h {
        let src_row = &top_down_bgra[(h - 1 - row) * stride..(h - row) * stride];
        let dst_start = BITMAPINFOHEADER_SIZE + row * stride;
        let dst_row = &mut out[dst_start..dst_start + stride];
        let (src_pixels, _) = src_row.as_chunks::<4>();
        let (dst_pixels, _) = dst_row.as_chunks_mut::<4>();
        for (src_px, dst_px) in src_pixels.iter().zip(dst_pixels.iter_mut()) {
            let a = u32::from(src_px[3]);
            if a == 255 {
                *dst_px = *src_px;
            } else if a == 0 {
                *dst_px = [255, 255, 255, 255];
            } else {
                let inv = 255 - a;
                let blend = |ch: u8| -> u8 {
                    vetra_core::num::u32_to_u8((u32::from(ch) * a + 255 * inv + 127) / 255)
                };
                dst_px[0] = blend(src_px[0]);
                dst_px[1] = blend(src_px[1]);
                dst_px[2] = blend(src_px[2]);
                dst_px[3] = 255;
            }
        }
    }
    Some(out)
}

#[cfg(target_os = "windows")]
unsafe fn place_clipboard_bytes(format: u32, data: &[u8]) -> bool {
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::DataExchange::SetClipboardData;
    use windows_sys::Win32::System::Memory::{
        GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock,
    };

    if format == 0 || data.is_empty() {
        return false;
    }
    unsafe {
        let hmem = GlobalAlloc(GMEM_MOVEABLE, data.len());
        if hmem.is_null() {
            return false;
        }
        let locked = GlobalLock(hmem);
        if locked.is_null() {
            let _ = GlobalFree(hmem);
            return false;
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), locked.cast::<u8>(), data.len());
        let _ = GlobalUnlock(hmem);
        if SetClipboardData(format, hmem).is_null() {
            let _ = GlobalFree(hmem);
            return false;
        }
        true
    }
}

pub(crate) fn write_image_to_clipboard(
    owner_hwnd_raw: usize,
    png_bytes: &[u8],
    width: u32,
    height: u32,
    bgra_bytes: &[u8],
    cx: &mut App,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::System::DataExchange::{
            CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::IsWindow;

        const CF_DIB_FMT: u32 = 8;
        const CF_DIBV5_FMT: u32 = 17;

        let dibv5 = build_cf_dibv5_bytes(width, height, bgra_bytes);
        let dib = build_cf_dib_bytes(width, height, bgra_bytes);
        if png_bytes.is_empty() && dibv5.is_none() && dib.is_none() {
            return;
        }

        let owner: HWND = if owner_hwnd_raw != 0 && unsafe { IsWindow(owner_hwnd_raw as HWND) } != 0
        {
            owner_hwnd_raw as HWND
        } else {
            std::ptr::null_mut()
        };

        let mut opened = false;
        for attempt in 0..4 {
            if unsafe { OpenClipboard(owner) } != 0 {
                opened = true;
                break;
            }
            if !owner.is_null() && unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
                opened = true;
                break;
            }
            if attempt < 3 {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        if !opened {
            tracing::warn!("OpenClipboard failed when copying image to clipboard");
            if !png_bytes.is_empty() {
                let img = gpui::Image::from_bytes(gpui::ImageFormat::Png, png_bytes.to_vec());
                cx.write_to_clipboard(gpui::ClipboardItem::new_image(&img));
            }
            return;
        }

        unsafe {
            let _ = EmptyClipboard();
            if !png_bytes.is_empty() {
                let png_name: [u16; 4] = [u16::from(b'P'), u16::from(b'N'), u16::from(b'G'), 0];
                let png_fmt = RegisterClipboardFormatW(png_name.as_ptr());
                let _ = place_clipboard_bytes(png_fmt, png_bytes);
            }
            if let Some(ref bytes) = dibv5 {
                let _ = place_clipboard_bytes(CF_DIBV5_FMT, bytes);
            }
            if let Some(ref bytes) = dib {
                let _ = place_clipboard_bytes(CF_DIB_FMT, bytes);
            }
            let _ = CloseClipboard();
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (owner_hwnd_raw, width, height, bgra_bytes);
        if !png_bytes.is_empty() {
            let img = gpui::Image::from_bytes(gpui::ImageFormat::Png, png_bytes.to_vec());
            cx.write_to_clipboard(gpui::ClipboardItem::new_image(&img));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_bottom_up_cf_dibv5_and_white_composited_cf_dib_from_top_down_bgra() {
        // 1x2 image: top row semi-transparent red (B=0, G=0, R=200, A=128),
        // bottom row opaque blue (B=255, G=16, R=0, A=255).
        let top_down = [0u8, 0, 200, 128, 255, 16, 0, 255];

        let dibv5 = build_cf_dibv5_bytes(1, 2, &top_down).expect("valid CF_DIBV5");
        assert_eq!(dibv5.len(), BITMAPV5HEADER_SIZE + 8);
        assert_eq!(
            u32::from_le_bytes(dibv5[0..4].try_into().unwrap()),
            vetra_core::num::usize_to_u32(BITMAPV5HEADER_SIZE)
        );
        assert_eq!(i32::from_le_bytes(dibv5[4..8].try_into().unwrap()), 1);
        assert_eq!(i32::from_le_bytes(dibv5[8..12].try_into().unwrap()), 2);
        // Bottom row comes first in bottom-up DIB, preserving exact straight alpha.
        assert_eq!(
            &dibv5[BITMAPV5HEADER_SIZE..BITMAPV5HEADER_SIZE + 4],
            &[255, 16, 0, 255]
        );
        assert_eq!(
            &dibv5[BITMAPV5HEADER_SIZE + 4..BITMAPV5HEADER_SIZE + 8],
            &[0, 0, 200, 128]
        );

        let dib = build_cf_dib_bytes(1, 2, &top_down).expect("valid CF_DIB");
        assert_eq!(dib.len(), BITMAPINFOHEADER_SIZE + 8);
        assert_eq!(
            u32::from_le_bytes(dib[0..4].try_into().unwrap()),
            vetra_core::num::usize_to_u32(BITMAPINFOHEADER_SIZE)
        );
        // Bottom opaque row unchanged; top semi-transparent red row composited onto white.
        assert_eq!(
            &dib[BITMAPINFOHEADER_SIZE..BITMAPINFOHEADER_SIZE + 4],
            &[255, 16, 0, 255]
        );
        let top_comp = &dib[BITMAPINFOHEADER_SIZE + 4..BITMAPINFOHEADER_SIZE + 8];
        assert_eq!(top_comp[0], 127); // B blended toward white
        assert_eq!(top_comp[1], 127); // G blended toward white
        assert!(top_comp[2] > 220); // R blended toward white
        assert_eq!(top_comp[3], 255);

        assert!(build_cf_dib_bytes(0, 2, &[]).is_none());
        assert!(build_cf_dibv5_bytes(2, 2, &top_down).is_none());
    }
}
