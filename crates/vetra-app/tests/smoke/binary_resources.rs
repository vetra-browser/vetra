#[cfg(target_os = "windows")]
#[test]
fn embeds_app_icon_resources_in_binary() {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use windows_sys::Win32::Foundation::FreeLibrary;
    use windows_sys::Win32::System::LibraryLoader::{
        FindResourceW, LOAD_LIBRARY_AS_DATAFILE, LOAD_LIBRARY_AS_IMAGE_RESOURCE, LoadLibraryExW,
        LoadResource, LockResource, SizeofResource,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DestroyIcon, IMAGE_ICON, LoadImageW, RT_ICON,
    };

    let assets_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let framed_svg = assets_dir.join("icon-framed.svg");
    let framed_ico = assets_dir.join("icon-framed.ico");
    assert!(
        framed_svg.is_file() && framed_ico.is_file(),
        "expected preserved framed icon backups at {} and {}",
        framed_svg.display(),
        framed_ico.display()
    );

    let bin = super::common::vetra_exe_path();
    let wide_bin: Vec<u16> = OsStr::new(bin.as_os_str())
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let hmod = LoadLibraryExW(
            wide_bin.as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE,
        );
        assert!(
            !hmod.is_null(),
            "failed to load vetra.exe as image resource"
        );

        for size in [16, 24, 32, 48, 64, 256] {
            let hicon = LoadImageW(
                hmod,
                std::ptr::without_provenance::<u16>(1),
                IMAGE_ICON,
                size,
                size,
                0,
            );
            assert!(
                !hicon.is_null(),
                "missing embedded icon resource ID 1 at {size}x{size} in vetra.exe"
            );
            let _ = DestroyIcon(hicon);
        }

        // Locate the 32x32 32-bpp DIB RT_ICON payload (40 + 32*32*4 + 128 = 4264 bytes)
        // and verify frameless transparency outside the V silhouette + opaque blue crest inside.
        let mut found_32 = false;
        for icon_id in 1usize..=16 {
            let hres = FindResourceW(hmod, std::ptr::without_provenance::<u16>(icon_id), RT_ICON);
            if hres.is_null() {
                continue;
            }
            let len = SizeofResource(hmod, hres) as usize;
            if len != 4264 {
                continue;
            }
            let hglob = LoadResource(hmod, hres);
            assert!(!hglob.is_null(), "LoadResource failed for 32x32 RT_ICON");
            let ptr = LockResource(hglob) as *const u8;
            assert!(!ptr.is_null(), "LockResource failed for 32x32 RT_ICON");
            let dib = std::slice::from_raw_parts(ptr, len);

            let width = i32::from_le_bytes(dib[4..8].try_into().unwrap());
            let height_x2 = i32::from_le_bytes(dib[8..12].try_into().unwrap());
            let bpp = u16::from_le_bytes(dib[14..16].try_into().unwrap());
            if width == 32 && height_x2 == 64 && bpp == 32 {
                found_32 = true;
                let px_at = |x: usize, y: usize| -> [u8; 4] {
                    let row = 31 - y;
                    let off = 40 + (row * 32 + x) * 4;
                    [dib[off], dib[off + 1], dib[off + 2], dib[off + 3]] // B, G, R, A
                };
                // (3, 16) sits inside the old dark tile wall, outside the open V silhouette.
                let side_bg = px_at(3, 16);
                assert_eq!(
                    side_bg[3], 0,
                    "expected frameless icon side margin (3, 16) to be transparent, got BGRA={side_bg:?}"
                );
                // (15, 13) sits dead-center inside the top blue V crest.
                let crest = px_at(15, 13);
                assert_eq!(
                    crest[3], 255,
                    "expected center V crest (15, 13) to be opaque, got BGRA={crest:?}"
                );
                assert!(
                    crest[0] > crest[2],
                    "expected blue channel > red channel in V crest, got BGRA={crest:?}"
                );
                break;
            }
        }
        assert!(found_32, "missing 32x32 32-bpp DIB RT_ICON in vetra.exe");

        let _ = FreeLibrary(hmod);
    }
}

#[cfg(target_os = "windows")]
#[test]
fn embeds_version_info_app_name_in_binary() {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    };

    fn wide_nul(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    let bin = super::common::vetra_exe_path();
    let wide_bin: Vec<u16> = OsStr::new(bin.as_os_str())
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let mut handle = 0u32;
        let size = GetFileVersionInfoSizeW(wide_bin.as_ptr(), &raw mut handle);
        assert!(
            size > 0,
            "vetra.exe is missing VS_VERSION_INFO resource (GetFileVersionInfoSizeW returned 0)"
        );

        let mut data = vec![0u8; size as usize];
        let ok = GetFileVersionInfoW(wide_bin.as_ptr(), 0, size, data.as_mut_ptr().cast());
        assert!(ok != 0, "GetFileVersionInfoW failed on vetra.exe");

        for (field, expected) in [
            ("FileDescription", "Vetra"),
            ("ProductName", "Vetra"),
            ("OriginalFilename", "vetra.exe"),
        ] {
            let query = wide_nul(&format!("\\StringFileInfo\\040904B0\\{field}"));
            let mut value_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
            let mut value_len = 0u32;
            let found = VerQueryValueW(
                data.as_ptr().cast(),
                query.as_ptr(),
                &raw mut value_ptr,
                &raw mut value_len,
            );
            assert!(
                found != 0 && !value_ptr.is_null() && value_len > 0,
                "missing {field} in vetra.exe VS_VERSION_INFO"
            );
            let slice = std::slice::from_raw_parts(value_ptr.cast::<u16>(), value_len as usize);
            let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
            let actual = String::from_utf16_lossy(&slice[..end]);
            assert_eq!(
                actual, expected,
                "unexpected {field} in vetra.exe VS_VERSION_INFO"
            );
        }
    }
}
