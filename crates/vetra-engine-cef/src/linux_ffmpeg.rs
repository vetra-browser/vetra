//! Runtime lookup and ABI verification for user/distro-installed `libffmpeg.so` on Linux.
//!
//! Vetra's Linux `cef-builds` distributions compile Chromium with `is_component_ffmpeg=true` and
//! `ffmpeg_branding="Chromium"`, shipping a 100% patent-clean `libffmpeg.so` alongside
//! `libcef.so` (zero H.264/AAC software decoder objects inside the distributed archive).
//!
//! Because `vetra` links dynamically against `libcef.so` (`DT_NEEDED: libffmpeg.so`), glibc's
//! `ld.so` resolves `libffmpeg.so` before `main()` runs. When the bundled `libffmpeg.so` lacks
//! H.264/AAC decoders and the user has installed a compatible Chromium `FFmpeg` codecs package from
//! their Linux distribution (e.g. `chromium-codecs-ffmpeg-extra`), [`ensure_linux_system_ffmpeg`]
//! verifies ABI + symbol compatibility in an isolated `RTLD_LOCAL` handle, stages a single
//! `libffmpeg.so` symlink inside Vetra's runtime cache directory, prepends that directory to
//! `LD_LIBRARY_PATH`, and re-execs `vetra` once before initializing CEF.

use std::path::{Path, PathBuf};

/// Environment variable set after the one-shot startup probe so `vetra` never re-execs twice.
pub const ENV_FFMPEG_CHECKED: &str = "VETRA_LINUX_FFMPEG_CHECKED";
/// Environment variable allowing users or tests to opt out of system `libffmpeg.so` probing.
pub const ENV_DISABLE_SYSTEM_FFMPEG: &str = "VETRA_DISABLE_SYSTEM_FFMPEG";
/// Optional explicit path to a user-provided Chromium `libffmpeg.so`.
pub const ENV_CUSTOM_FFMPEG_PATH: &str = "VETRA_FFMPEG_PATH";
/// Diagnostic marker recording which external `libffmpeg.so` was activated on re-exec.
pub const ENV_ACTIVE_SYSTEM_FFMPEG: &str = "VETRA_ACTIVE_SYSTEM_FFMPEG";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FfmpegAbiProbe {
    pub avcodec_version: u32,
    pub avformat_version: u32,
    pub avutil_version: u32,
    pub has_chromium_first_dts_symbol: bool,
    pub has_h264_decoder: bool,
    pub has_aac_decoder: bool,
}

impl FfmpegAbiProbe {
    #[must_use]
    pub const fn avcodec_major(self) -> u32 {
        self.avcodec_version >> 16
    }

    #[must_use]
    pub const fn avformat_major(self) -> u32 {
        self.avformat_version >> 16
    }

    #[must_use]
    pub const fn avutil_major(self) -> u32 {
        self.avutil_version >> 16
    }

    /// Returns `true` when `candidate` is ABI-compatible with the `host` Chromium `libffmpeg.so`
    /// and supplies both H.264 and AAC decoders.
    #[must_use]
    pub const fn is_compatible_upgrade_for(self, host: Self) -> bool {
        self.has_chromium_first_dts_symbol
            && self.has_h264_decoder
            && self.has_aac_decoder
            && self.avcodec_major() > 0
            && self.avcodec_major() == host.avcodec_major()
            && (host.avformat_major() == 0 || self.avformat_major() == host.avformat_major())
            && (host.avutil_major() == 0 || self.avutil_major() == host.avutil_major())
    }
}

/// Returns `true` if command-line arguments indicate a CEF child process (`--type=...`).
pub fn is_cef_subprocess_args<I, S>(args: I) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    args.into_iter()
        .any(|arg| arg.as_ref().starts_with("--type="))
}

/// Builds the ordered list of candidate Chromium `libffmpeg.so` paths on Linux for `arch`
/// (`"x86_64"` or `"aarch64"`).
#[must_use]
pub fn candidate_system_ffmpeg_paths(
    custom_path: Option<&Path>,
    xdg_data_home: Option<&Path>,
    home_dir: Option<&Path>,
    arch: &str,
) -> Vec<PathBuf> {
    let mut paths = Vec::new();

    if let Some(explicit) = custom_path
        && !explicit.as_os_str().is_empty()
    {
        paths.push(explicit.to_path_buf());
    }

    if let Some(data_home) = xdg_data_home
        && !data_home.as_os_str().is_empty()
    {
        paths.push(data_home.join("vetra/codecs/libffmpeg.so"));
    } else if let Some(home) = home_dir
        && !home.as_os_str().is_empty()
    {
        paths.push(home.join(".local/share/vetra/codecs/libffmpeg.so"));
    }

    if let Some(home) = home_dir
        && !home.as_os_str().is_empty()
    {
        paths.push(home.join(".local/lib/vetra/libffmpeg.so"));
    }

    let gnu_triple = match arch {
        "aarch64" => "aarch64-linux-gnu",
        _ => "x86_64-linux-gnu",
    };

    for dir in [
        format!("/usr/lib/{gnu_triple}/chromium-browser"),
        format!("/usr/lib/{gnu_triple}/chromium"),
        "/usr/lib/chromium-browser".to_string(),
        "/usr/lib/chromium".to_string(),
        "/usr/lib64/chromium-browser".to_string(),
        "/usr/lib64/chromium".to_string(),
        "/var/lib/snapd/snap/chromium/current/usr/lib/chromium-browser".to_string(),
        format!("/usr/lib/{gnu_triple}/opera/lib_extra"),
        "/usr/lib/opera/lib_extra".to_string(),
        "/usr/lib64/opera/lib_extra".to_string(),
        "/opt/vivaldi/lib".to_string(),
    ] {
        paths.push(PathBuf::from(dir).join("libffmpeg.so"));
    }

    paths
}

/// Prepends `codec_dir` to an existing `LD_LIBRARY_PATH` value without duplicating entries.
#[must_use]
pub fn prepend_ld_library_path(codec_dir: &Path, existing: Option<&str>) -> String {
    let dir_str = codec_dir.to_string_lossy();
    match existing {
        Some(raw) if !raw.is_empty() => {
            if raw.split(':').any(|part| part == dir_str.as_ref()) {
                raw.to_string()
            } else {
                format!("{dir_str}:{raw}")
            }
        }
        _ => dir_str.into_owned(),
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::*;
    use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_void};
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::symlink;

    const RTLD_LAZY: c_int = 0x00001;
    const RTLD_LOCAL: c_int = 0;
    const RTLD_DEFAULT: *mut c_void = std::ptr::null_mut();

    unsafe extern "C" {
        fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        fn dlclose(handle: *mut c_void) -> c_int;
        fn execv(pathname: *const c_char, argv: *const *const c_char) -> c_int;
    }

    type VersionFn = unsafe extern "C" fn() -> c_uint;
    type FindDecoderByNameFn = unsafe extern "C" fn(*const c_char) -> *const c_void;

    unsafe fn probe_handle(handle: *mut c_void) -> Option<FfmpegAbiProbe> {
        unsafe {
            let avcodec_ver_sym = dlsym(handle, c"avcodec_version".as_ptr());
            let find_by_name_sym = dlsym(handle, c"avcodec_find_decoder_by_name".as_ptr());
            if avcodec_ver_sym.is_null() || find_by_name_sym.is_null() {
                return None;
            }
            let avcodec_ver_fn: VersionFn = std::mem::transmute(avcodec_ver_sym);
            let find_by_name_fn: FindDecoderByNameFn = std::mem::transmute(find_by_name_sym);

            let avformat_version = {
                let sym = dlsym(handle, c"avformat_version".as_ptr());
                if sym.is_null() {
                    0
                } else {
                    let f: VersionFn = std::mem::transmute(sym);
                    f()
                }
            };
            let avutil_version = {
                let sym = dlsym(handle, c"avutil_version".as_ptr());
                if sym.is_null() {
                    0
                } else {
                    let f: VersionFn = std::mem::transmute(sym);
                    f()
                }
            };
            let first_dts_sym = dlsym(handle, c"av_stream_get_first_dts".as_ptr());

            Some(FfmpegAbiProbe {
                avcodec_version: avcodec_ver_fn(),
                avformat_version,
                avutil_version,
                has_chromium_first_dts_symbol: !first_dts_sym.is_null(),
                has_h264_decoder: !find_by_name_fn(c"h264".as_ptr()).is_null(),
                has_aac_decoder: !find_by_name_fn(c"aac".as_ptr()).is_null(),
            })
        }
    }

    fn probe_candidate_file(path: &Path) -> Option<FfmpegAbiProbe> {
        let c_path = CString::new(path.as_os_str().as_bytes()).ok()?;
        unsafe {
            let handle = dlopen(c_path.as_ptr(), RTLD_LAZY | RTLD_LOCAL);
            if handle.is_null() {
                return None;
            }
            let result = probe_handle(handle);
            let _ = dlclose(handle);
            result
        }
    }

    fn runtime_codec_shim_dir() -> Option<PathBuf> {
        if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR")
            && !runtime.is_empty()
        {
            return Some(PathBuf::from(runtime).join("vetra/codecs"));
        }
        if let Some(cache) = std::env::var_os("XDG_CACHE_HOME")
            && !cache.is_empty()
        {
            return Some(PathBuf::from(cache).join("vetra/runtime-codecs"));
        }
        std::env::var_os("HOME")
            .filter(|h| !h.is_empty())
            .map(|h| PathBuf::from(h).join(".cache/vetra/runtime-codecs"))
    }

    pub fn ensure_linux_system_ffmpeg() {
        if std::env::var_os(ENV_FFMPEG_CHECKED).is_some()
            || std::env::var(ENV_DISABLE_SYSTEM_FFMPEG).as_deref() == Ok("1")
        {
            return;
        }
        if is_cef_subprocess_args(std::env::args()) {
            return;
        }

        let Some(host_probe) = (unsafe { probe_handle(RTLD_DEFAULT) }) else {
            // Static FFmpeg build or symbols hidden; nothing to hot-swap.
            return;
        };
        if host_probe.has_h264_decoder && host_probe.has_aac_decoder {
            // Active libffmpeg.so already provides H.264 and AAC decoders.
            return;
        }

        let bundled_canon = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|dir| dir.join("libffmpeg.so")))
            .and_then(|p| std::fs::canonicalize(p).ok());

        let custom = std::env::var_os(ENV_CUSTOM_FFMPEG_PATH).map(PathBuf::from);
        let xdg_data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let candidates = candidate_system_ffmpeg_paths(
            custom.as_deref(),
            xdg_data.as_deref(),
            home.as_deref(),
            std::env::consts::ARCH,
        );

        let mut verified_target: Option<PathBuf> = None;
        for candidate in candidates {
            if !candidate.is_file() {
                continue;
            }
            let Ok(canon) = std::fs::canonicalize(&candidate) else {
                continue;
            };
            if bundled_canon.as_ref() == Some(&canon) {
                continue;
            }
            if let Some(cand_probe) = probe_candidate_file(&canon)
                && cand_probe.is_compatible_upgrade_for(host_probe)
            {
                verified_target = Some(canon);
                break;
            }
        }

        let Some(verified) = verified_target else {
            return;
        };
        let Some(shim_dir) = runtime_codec_shim_dir() else {
            return;
        };
        if std::fs::create_dir_all(&shim_dir).is_err() {
            return;
        }

        let link_path = shim_dir.join("libffmpeg.so");
        let tmp_link = shim_dir.join(format!("libffmpeg.so.tmp.{}", std::process::id()));
        let _ = std::fs::remove_file(&tmp_link);
        if symlink(&verified, &tmp_link).is_err() {
            return;
        }
        if std::fs::rename(&tmp_link, &link_path).is_err() {
            let _ = std::fs::remove_file(&tmp_link);
            return;
        }

        let exe_c = match CString::new(b"/proc/self/exe".as_slice()) {
            Ok(c) => c,
            Err(_) => return,
        };
        let mut argv_c: Vec<CString> = Vec::new();
        for arg in std::env::args_os() {
            let Ok(c_arg) = CString::new(arg.as_bytes()) else {
                return;
            };
            argv_c.push(c_arg);
        }
        let mut argv_ptrs: Vec<*const c_char> = argv_c.iter().map(|s| s.as_ptr()).collect();
        argv_ptrs.push(std::ptr::null());

        let new_ld_path =
            prepend_ld_library_path(&shim_dir, std::env::var("LD_LIBRARY_PATH").ok().as_deref());
        // SAFETY: Runs on the initial single-threaded startup path before GPUI, Tokio, or CEF
        // spawn any background threads.
        unsafe {
            std::env::set_var(ENV_FFMPEG_CHECKED, "1");
            std::env::set_var(ENV_ACTIVE_SYSTEM_FFMPEG, &verified);
            std::env::set_var("LD_LIBRARY_PATH", new_ld_path);
            let _ = execv(exe_c.as_ptr(), argv_ptrs.as_ptr());
        }
        let _ = CStr::from_bytes_with_nul(b"\0");
    }
}

#[cfg(target_os = "linux")]
pub use imp::ensure_linux_system_ffmpeg;

#[cfg(not(target_os = "linux"))]
pub fn ensure_linux_system_ffmpeg() {}

#[cfg(test)]
mod tests {
    use super::*;

    const fn av_version(major: u32, minor: u32, micro: u32) -> u32 {
        (major << 16) | (minor << 8) | micro
    }

    #[test]
    fn abi_probe_accepts_only_matching_chromium_ffmpeg_with_h264_and_aac() {
        let host = FfmpegAbiProbe {
            avcodec_version: av_version(61, 19, 100),
            avformat_version: av_version(61, 7, 100),
            avutil_version: av_version(59, 39, 100),
            has_chromium_first_dts_symbol: true,
            has_h264_decoder: false,
            has_aac_decoder: false,
        };

        let valid_distro_extra = FfmpegAbiProbe {
            avcodec_version: av_version(61, 21, 101),
            avformat_version: av_version(61, 9, 100),
            avutil_version: av_version(59, 40, 100),
            has_chromium_first_dts_symbol: true,
            has_h264_decoder: true,
            has_aac_decoder: true,
        };
        assert!(valid_distro_extra.is_compatible_upgrade_for(host));

        // Reject older/newer incompatible FFmpeg major ABI (e.g. FFmpeg 60.x vs 61.x).
        let wrong_major = FfmpegAbiProbe {
            avcodec_version: av_version(60, 31, 102),
            ..valid_distro_extra
        };
        assert!(!wrong_major.is_compatible_upgrade_for(host));

        // Reject vanilla non-Chromium FFmpeg lacking av_stream_get_first_dts.
        let non_chromium = FfmpegAbiProbe {
            has_chromium_first_dts_symbol: false,
            ..valid_distro_extra
        };
        assert!(!non_chromium.is_compatible_upgrade_for(host));

        // Reject another patent-stripped libffmpeg.so missing AAC or H.264.
        let missing_aac = FfmpegAbiProbe {
            has_aac_decoder: false,
            ..valid_distro_extra
        };
        assert!(!missing_aac.is_compatible_upgrade_for(host));
    }

    #[test]
    fn candidate_paths_prioritize_custom_and_user_dirs_before_distro_locations() {
        let paths = candidate_system_ffmpeg_paths(
            Some(Path::new("/opt/custom/libffmpeg.so")),
            Some(Path::new("/home/alex/.local/share")),
            Some(Path::new("/home/alex")),
            "x86_64",
        );
        assert_eq!(paths[0], PathBuf::from("/opt/custom/libffmpeg.so"));
        assert_eq!(
            paths[1],
            PathBuf::from("/home/alex/.local/share/vetra/codecs/libffmpeg.so")
        );
        assert_eq!(
            paths[2],
            PathBuf::from("/home/alex/.local/lib/vetra/libffmpeg.so")
        );
        assert!(paths.contains(&PathBuf::from(
            "/usr/lib/x86_64-linux-gnu/chromium-browser/libffmpeg.so"
        )));
        assert!(paths.contains(&PathBuf::from("/usr/lib/chromium-browser/libffmpeg.so")));
    }

    #[test]
    fn subprocess_detection_and_ld_library_path_prepend_are_idempotent() {
        assert!(!is_cef_subprocess_args(["vetra", "https://twitch.tv"]));
        assert!(is_cef_subprocess_args([
            "vetra",
            "--type=renderer",
            "--lang=en-US"
        ]));

        let shim = Path::new("/run/user/1000/vetra/codecs");
        assert_eq!(
            prepend_ld_library_path(shim, None),
            "/run/user/1000/vetra/codecs"
        );
        assert_eq!(
            prepend_ld_library_path(shim, Some("/usr/local/lib")),
            "/run/user/1000/vetra/codecs:/usr/local/lib"
        );
        assert_eq!(
            prepend_ld_library_path(shim, Some("/run/user/1000/vetra/codecs:/usr/local/lib")),
            "/run/user/1000/vetra/codecs:/usr/local/lib"
        );
    }
}
