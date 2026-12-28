use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=vetra.rc");
    println!("cargo:rerun-if-changed=../../assets/icon.ico");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS");
    if target_os.as_deref() == Ok("linux") {
        // Resolve libcef.so and component libffmpeg.so sitting next to the vetra binary.
        println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN");
    }

    if target_os.as_deref() == Ok("windows") {
        let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR must be set by Cargo");
        let major: u16 = std::env::var("CARGO_PKG_VERSION_MAJOR")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let minor: u16 = std::env::var("CARGO_PKG_VERSION_MINOR")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let patch: u16 = std::env::var("CARGO_PKG_VERSION_PATCH")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let pkg_version =
            std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.1.0".to_string());

        let header = format!(
            "#define VETRA_VER_TUPLE {major},{minor},{patch},0\n#define VETRA_VER_STR \"{pkg_version}\\0\"\n"
        );
        std::fs::write(Path::new(&out_dir).join("vetra_version.h"), header)
            .expect("failed to write vetra_version.h");

        embed_resource::compile("vetra.rc", embed_resource::ParamsIncludeDirs(&[&out_dir]))
            .manifest_required()
            .expect("failed to compile Windows resource vetra.rc");

        #[cfg(target_os = "windows")]
        windows_bootstrap::stage_sandbox_bootstrap_exe(
            Path::new(&out_dir),
            major,
            minor,
            patch,
            &pkg_version,
        );
    }
}

#[cfg(target_os = "windows")]
mod windows_bootstrap {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use windows_sys::Win32::System::LibraryLoader::{
        BeginUpdateResourceW, EndUpdateResourceW, UpdateResourceW,
    };

    const RT_ICON: *const u16 = 3 as *const u16;
    const RT_GROUP_ICON: *const u16 = 14 as *const u16;
    const RT_VERSION: *const u16 = 16 as *const u16;
    const LANG_EN_US: u16 = 0x0409;

    pub fn stage_sandbox_bootstrap_exe(
        out_dir: &Path,
        major: u16,
        minor: u16,
        patch: u16,
        pkg_version: &str,
    ) {
        let Some(target_dir) = out_dir
            .ancestors()
            .find(|dir| dir.file_name().is_some_and(|name| name == "build"))
            .and_then(Path::parent)
        else {
            return;
        };

        let is_release = std::env::var("PROFILE").as_deref() == Ok("release");
        let bootstrap_src = if is_release {
            target_dir.join("bootstrap.exe")
        } else {
            let console_bootstrap = target_dir.join("bootstrapc.exe");
            if console_bootstrap.is_file() {
                console_bootstrap
            } else {
                target_dir.join("bootstrap.exe")
            }
        };
        println!("cargo:rerun-if-changed={}", bootstrap_src.display());
        if !bootstrap_src.is_file() {
            return;
        }

        let manifest_dir =
            std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR must be set");
        let icon_path = Path::new(&manifest_dir).join("../../assets/icon.ico");
        let ico_bytes = std::fs::read(&icon_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", icon_path.display()));

        let dest_exe = target_dir.join("vetra.exe");
        let tmp_exe = target_dir.join("vetra.exe.bootstrap.tmp");
        std::fs::copy(&bootstrap_src, &tmp_exe).unwrap_or_else(|e| {
            panic!(
                "failed to copy {} to {}: {e}",
                bootstrap_src.display(),
                tmp_exe.display()
            )
        });

        patch_exe_resources(&tmp_exe, &ico_bytes, major, minor, patch, pkg_version);

        if let Err(err) = std::fs::rename(&tmp_exe, &dest_exe) {
            let _ = std::fs::remove_file(&tmp_exe);
            panic!(
                "failed to update {} (close running vetra.exe first): {err}",
                dest_exe.display()
            );
        }
    }

    fn wide_nul(path: &Path) -> Vec<u16> {
        OsStr::new(path)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn patch_exe_resources(
        exe_path: &Path,
        ico_bytes: &[u8],
        major: u16,
        minor: u16,
        patch: u16,
        pkg_version: &str,
    ) {
        let wide_path = wide_nul(exe_path);
        let handle = unsafe { BeginUpdateResourceW(wide_path.as_ptr(), 0) };
        assert!(
            !handle.is_null(),
            "BeginUpdateResourceW failed for {}",
            exe_path.display()
        );

        let (group_icon, icons) = parse_ico_for_resources(ico_bytes);
        for (idx, icon_data) in icons.iter().enumerate() {
            let icon_id = (idx + 1) as *const u16;
            let ok = unsafe {
                UpdateResourceW(
                    handle,
                    RT_ICON,
                    icon_id,
                    LANG_EN_US,
                    icon_data.as_ptr().cast(),
                    u32::try_from(icon_data.len()).expect("icon resource exceeds u32::MAX"),
                )
            };
            assert!(ok != 0, "UpdateResourceW(RT_ICON #{}) failed", idx + 1);
        }

        let ok = unsafe {
            UpdateResourceW(
                handle,
                RT_GROUP_ICON,
                std::ptr::without_provenance::<u16>(1),
                LANG_EN_US,
                group_icon.as_ptr().cast(),
                u32::try_from(group_icon.len()).expect("group icon resource exceeds u32::MAX"),
            )
        };
        assert!(ok != 0, "UpdateResourceW(RT_GROUP_ICON) failed");

        let ver_info = build_vs_version_info(major, minor, patch, pkg_version);
        let ok = unsafe {
            UpdateResourceW(
                handle,
                RT_VERSION,
                std::ptr::without_provenance::<u16>(1),
                LANG_EN_US,
                ver_info.as_ptr().cast(),
                u32::try_from(ver_info.len()).expect("version info resource exceeds u32::MAX"),
            )
        };
        assert!(ok != 0, "UpdateResourceW(RT_VERSION) failed");

        let committed = unsafe { EndUpdateResourceW(handle, 0) };
        assert!(
            committed != 0,
            "EndUpdateResourceW failed for {}",
            exe_path.display()
        );
    }

    fn parse_ico_for_resources(ico: &[u8]) -> (Vec<u8>, Vec<&[u8]>) {
        assert!(ico.len() >= 6, "icon.ico too small");
        let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
        assert!(count > 0, "icon.ico contains no images");
        let mut group = Vec::with_capacity(6 + count * 14);
        group.extend_from_slice(&ico[0..6]);
        let mut icons = Vec::with_capacity(count);
        for i in 0..count {
            let entry_off = 6 + i * 16;
            let entry = &ico[entry_off..entry_off + 16];
            let size = u32::from_le_bytes([entry[8], entry[9], entry[10], entry[11]]) as usize;
            let offset = u32::from_le_bytes([entry[12], entry[13], entry[14], entry[15]]) as usize;
            icons.push(&ico[offset..offset + size]);
            group.extend_from_slice(&entry[0..12]);
            group.extend_from_slice(
                &u16::try_from(i + 1)
                    .expect("icon count exceeds u16::MAX")
                    .to_le_bytes(),
            );
        }
        (group, icons)
    }

    fn pad4(buf: &mut Vec<u8>) {
        while !buf.len().is_multiple_of(4) {
            buf.push(0);
        }
    }

    fn push_utf16_nul(buf: &mut Vec<u8>, s: &str) {
        for u in s.encode_utf16().chain(std::iter::once(0)) {
            buf.extend_from_slice(&u.to_le_bytes());
        }
    }

    fn build_block(
        key: &str,
        value_len: u16,
        block_type: u16,
        value_bytes: &[u8],
        children: &[Vec<u8>],
    ) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&value_len.to_le_bytes());
        out.extend_from_slice(&block_type.to_le_bytes());
        push_utf16_nul(&mut out, key);
        pad4(&mut out);
        out.extend_from_slice(value_bytes);
        for child in children {
            pad4(&mut out);
            out.extend_from_slice(child);
        }
        let total_len = u16::try_from(out.len()).expect("VS_VERSION_INFO block exceeds u16::MAX");
        out[0..2].copy_from_slice(&total_len.to_le_bytes());
        out
    }

    fn build_string_entry(key: &str, value: &str) -> Vec<u8> {
        let mut val_bytes = Vec::new();
        push_utf16_nul(&mut val_bytes, value);
        let val_words =
            u16::try_from(val_bytes.len() / 2).expect("version string exceeds u16::MAX");
        build_block(key, val_words, 1, &val_bytes, &[])
    }

    fn build_vs_version_info(major: u16, minor: u16, patch: u16, pkg_version: &str) -> Vec<u8> {
        let mut fixed = Vec::with_capacity(52);
        let ms = (u32::from(major) << 16) | u32::from(minor);
        let ls = u32::from(patch) << 16;
        for word in [
            0xFEEF_04BDu32, // dwSignature
            0x0001_0000u32, // dwStrucVersion
            ms,             // dwFileVersionMS
            ls,             // dwFileVersionLS
            ms,             // dwProductVersionMS
            ls,             // dwProductVersionLS
            0x0000_003Fu32, // dwFileFlagsMask
            0x0000_0000u32, // dwFileFlags
            0x0004_0004u32, // dwFileOS (VOS_NT_WINDOWS32)
            0x0000_0001u32, // dwFileType (VFT_APP)
            0x0000_0000u32, // dwFileSubtype
            0x0000_0000u32, // dwFileDateMS
            0x0000_0000u32, // dwFileDateLS
        ] {
            fixed.extend_from_slice(&word.to_le_bytes());
        }

        let strings = vec![
            build_string_entry("FileDescription", "Vetra"),
            build_string_entry("FileVersion", pkg_version),
            build_string_entry("InternalName", "vetra"),
            build_string_entry("OriginalFilename", "vetra.exe"),
            build_string_entry("ProductName", "Vetra"),
            build_string_entry("ProductVersion", pkg_version),
        ];
        let string_table = build_block("040904B0", 0, 1, &[], &strings);
        let string_file_info = build_block("StringFileInfo", 0, 1, &[], &[string_table]);

        let mut trans_val = Vec::with_capacity(4);
        trans_val.extend_from_slice(&LANG_EN_US.to_le_bytes());
        trans_val.extend_from_slice(&1200u16.to_le_bytes());
        let var_entry = build_block("Translation", 4, 0, &trans_val, &[]);
        let var_file_info = build_block("VarFileInfo", 0, 1, &[], &[var_entry]);

        build_block(
            "VS_VERSION_INFO",
            u16::try_from(fixed.len()).expect("VS_FIXEDFILEINFO exceeds u16::MAX"),
            0,
            &fixed,
            &[string_file_info, var_file_info],
        )
    }
}
