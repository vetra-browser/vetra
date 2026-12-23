use std::fs::File;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{
    Mutex as StdMutex, MutexGuard,
    atomic::{AtomicU64, Ordering},
};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static WORK_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

/// Serializes tests that spawn a live `vetra.exe` window + Chromium/DXGI instance so plain
/// `cargo test --workspace` (default multi-threaded harness) never stampedes 12x `libcef.dll`
/// processes or races fullscreen DXGI output duplication and Win32 window/focus state, while
/// keeping unit tests and static PE resource checks parallel.
static LIVE_SMOKE_LOCK: StdMutex<()> = StdMutex::new(());

fn lock_live_smoke() -> MutexGuard<'static, ()> {
    LIVE_SMOKE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn unique_work_dir(label: &str) -> PathBuf {
    let seq = WORK_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("vetra-smoke-{label}-{pid}-{seq}-{nonce}"));
    std::fs::create_dir_all(&dir).expect("create temp smoke dir");
    dir
}

#[cfg(target_os = "windows")]
fn find_live_gpui_window_hwnd(target_pid: u32) -> windows_sys::Win32::Foundation::HWND {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowThreadProcessId,
    };

    struct SearchCtx {
        target_pid: u32,
        found_hwnd: HWND,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = unsafe { &mut *(lparam as *mut SearchCtx) };
        let mut win_pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &mut win_pid) };
        if win_pid == ctx.target_pid {
            let mut buf = [0u16; 64];
            let len = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
            if len > 0 {
                let class_name = String::from_utf16_lossy(&buf[..len as usize]);
                if class_name == "Zed::Window" {
                    ctx.found_hwnd = hwnd;
                    return 0;
                }
            }
        }
        1
    }

    let mut ctx = SearchCtx {
        target_pid,
        found_hwnd: std::ptr::null_mut(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), &mut ctx as *mut SearchCtx as isize);
    }
    assert!(
        !ctx.found_hwnd.is_null(),
        "could not locate live GPUI Zed::Window HWND for pid {target_pid}"
    );
    ctx.found_hwnd
}

#[cfg(all(target_os = "windows", feature = "cef"))]
fn find_all_gpui_window_hwnds(target_pid: u32) -> Vec<windows_sys::Win32::Foundation::HWND> {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowThreadProcessId,
    };

    struct SearchCtx {
        target_pid: u32,
        found: Vec<HWND>,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = unsafe { &mut *(lparam as *mut SearchCtx) };
        let mut win_pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &mut win_pid) };
        if win_pid == ctx.target_pid {
            let mut buf = [0u16; 64];
            let len = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
            if len > 0 {
                let class_name = String::from_utf16_lossy(&buf[..len as usize]);
                if class_name == "Zed::Window" {
                    ctx.found.push(hwnd);
                }
            }
        }
        1
    }

    let mut ctx = SearchCtx {
        target_pid,
        found: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), &mut ctx as *mut SearchCtx as isize);
    }
    ctx.found
}

#[cfg(all(target_os = "windows", feature = "cef"))]
fn find_secondary_gpui_window_hwnd(
    target_pid: u32,
    primary_hwnd: windows_sys::Win32::Foundation::HWND,
) -> windows_sys::Win32::Foundation::HWND {
    find_all_gpui_window_hwnds(target_pid)
        .into_iter()
        .find(|&hwnd| hwnd != primary_hwnd)
        .unwrap_or(std::ptr::null_mut())
}

#[cfg(target_os = "windows")]
fn read_window_title(hwnd: windows_sys::Win32::Foundation::HWND) -> String {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowTextLengthW, GetWindowTextW};

    let len = unsafe { GetWindowTextLengthW(hwnd) };
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; (len as usize) + 1];
    let copied = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    if copied <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..copied as usize])
}

#[cfg(target_os = "windows")]
fn assert_live_gpui_window_has_icon_and_title(target_pid: u32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GCLP_HICON, GCLP_HICONSM, GetClassLongPtrW};

    let hwnd = find_live_gpui_window_hwnd(target_pid);
    let (hicon_large, hicon_small) = unsafe {
        (
            GetClassLongPtrW(hwnd, GCLP_HICON),
            GetClassLongPtrW(hwnd, GCLP_HICONSM),
        )
    };
    assert!(
        hicon_large != 0 && hicon_small != 0,
        "expected non-zero GCLP_HICON ({hicon_large}) and GCLP_HICONSM ({hicon_small}) on GPUI window"
    );

    let title = read_window_title(hwnd);
    assert!(
        title == "Vetra" || title.ends_with(" • Vetra"),
        "expected live GPUI window title to be 'Vetra' or end with ' • Vetra', got {title:?}"
    );
}

fn run_smoke_ext(
    engine: &str,
    max_wait: Duration,
    ready_markers: &[&str],
    check_window_icon: bool,
) -> (bool, String, String) {
    let _live_guard = lock_live_smoke();
    let bin = env!("CARGO_BIN_EXE_vetra");
    let work_dir = unique_work_dir(engine);

    let stdout_path = work_dir.join("stdout.log");
    let stderr_path = work_dir.join("stderr.log");
    let stdout_file = File::create(&stdout_path).expect("create stdout.log");
    let stderr_file = File::create(&stderr_path).expect("create stderr.log");

    let mut cmd = Command::new(bin);
    cmd.current_dir(&work_dir)
        .env("VETRA_ENGINE", engine)
        .env("VETRA_TEST_BACKGROUND", "1")
        .env("VETRA_LOG", "debug")
        .env("VETRA_PROFILE_DIR", work_dir.join("profile"))
        .stdout(Stdio::from(stdout_file))
        .stderr(Stdio::from(stderr_file));

    let mut child = cmd.spawn().expect("spawn vetra binary");
    let pid = child.id();
    let deadline = Instant::now() + max_wait;
    let mut exited_early = false;
    let mut icon_checked = !check_window_icon;
    let mut ready_at: Option<Instant> = None;
    let settle_hold = Duration::from_millis(500);

    while Instant::now() < deadline {
        if let Some(_status) = child.try_wait().expect("poll child status") {
            exited_early = true;
            break;
        }
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if !icon_checked && log.contains("GPUI window opened") {
            #[cfg(target_os = "windows")]
            assert_live_gpui_window_has_icon_and_title(pid);
            icon_checked = true;
        }
        if icon_checked && ready_markers.iter().all(|m| log.contains(m)) {
            let since = *ready_at.get_or_insert_with(Instant::now);
            if since.elapsed() >= settle_hold {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    if !exited_early {
        #[cfg(target_os = "windows")]
        {
            let _ = Command::new("taskkill")
                .args(["/T", "/F", "/PID", &pid.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        let _ = child.kill();
    }
    let _ = child.wait();

    let stdout = std::fs::read_to_string(&stdout_path).unwrap_or_default();
    let stderr = std::fs::read_to_string(&stderr_path).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&work_dir);

    if check_window_icon && !exited_early {
        assert!(
            icon_checked,
            "GPUI window did not open in time to verify live window icon\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
        );
    }

    (!exited_early, stdout, stderr)
}

#[test]
fn launches_with_stub_engine_without_panics() {
    let (stayed_alive, stdout, stderr) = run_smoke_ext(
        "stub",
        Duration::from_secs(10),
        &["GPUI window opened"],
        true,
    );
    assert!(
        stayed_alive,
        "vetra (stub) exited prematurely!\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        stdout.contains("GPUI window opened"),
        "expected GPUI window to open\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        !stdout.contains("RefCell") && !stderr.contains("panicked"),
        "unexpected panic or RefCell error\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
}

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

    let bin = env!("CARGO_BIN_EXE_vetra");
    let wide_bin: Vec<u16> = OsStr::new(bin)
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

    let bin = env!("CARGO_BIN_EXE_vetra");
    let wide_bin = wide_nul(bin);

    unsafe {
        let mut handle = 0u32;
        let size = GetFileVersionInfoSizeW(wide_bin.as_ptr(), &mut handle);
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
                &mut value_ptr,
                &mut value_len,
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

#[cfg(feature = "cef")]
#[test]
fn launches_with_cef_engine_without_panics_or_extension_errors() {
    let (stayed_alive, stdout, stderr) = run_smoke_ext(
        "cef",
        Duration::from_secs(12),
        &["CEF initialized", "GPUI window opened"],
        false,
    );
    assert!(
        stayed_alive,
        "vetra (cef) crashed or exited prematurely!\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        stdout.contains("CEF initialized"),
        "expected CEF to initialize\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        stdout.contains("GPUI window opened"),
        "expected GPUI window to open\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        !stdout.contains("RefCell") && !stderr.contains("panicked") && !stderr.contains("FATAL"),
        "unexpected panic/RefCell/FATAL\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        !stderr.contains("external_registry_loader"),
        "CEF should not load host Chrome extensions from registry\nSTDERR:\n{stderr}"
    );
}

#[cfg(feature = "cef")]
#[test]
fn closes_tab_with_cef_engine_without_crash_or_hang() {
    let _live_guard = lock_live_smoke();
    let bin = env!("CARGO_BIN_EXE_vetra");
    let work_dir = unique_work_dir("close");
    let profile_dir = work_dir.join("profile");
    std::fs::create_dir_all(&profile_dir).expect("create temp profile dir");
    std::fs::write(
        profile_dir.join("session.cfg"),
        "active_index = 0\ntab = 0\tabout:blank\tBlank\n",
    )
    .expect("seed initial web tab");

    let stdout_path = work_dir.join("stdout.log");
    let stderr_path = work_dir.join("stderr.log");
    let stdout_file = File::create(&stdout_path).expect("create stdout.log");
    let stderr_file = File::create(&stderr_path).expect("create stderr.log");

    let mut child = Command::new(bin)
        .current_dir(&work_dir)
        .env("VETRA_ENGINE", "cef")
        .env("VETRA_TEST_BACKGROUND", "1")
        .env("VETRA_LOG", "debug")
        .env("VETRA_PROFILE_DIR", work_dir.join("profile"))
        .stdout(Stdio::from(stdout_file))
        .stderr(Stdio::from(stderr_file))
        .spawn()
        .expect("spawn vetra binary");
    let pid = child.id();

    // Wait for GPUI window + initial CEF tab to come up, then trigger hot-reload of init.js
    // that closes the already-loaded active CEF tab and opens a new one.
    let ready_deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < ready_deadline {
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("GPUI window opened") && log.contains("TabId(1) loading=false") {
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    std::thread::sleep(Duration::from_millis(800));
    let script_path = work_dir.join("profile").join("init.js");
    std::fs::write(
        &script_path,
        r#"
vetra.tabs.open("https://example.com");
vetra.tabs.activate(0);
vetra.tabs.closeActive();
vetra.log("smoke-close-ok");
"#,
    )
    .expect("write hot-reload init.js");

    let deadline = Instant::now() + Duration::from_secs(6);
    let mut exited_early = false;
    let mut done_at: Option<Instant> = None;
    while Instant::now() < deadline {
        if child.try_wait().expect("poll child").is_some() {
            exited_early = true;
            break;
        }
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("smoke-close-ok") && log.contains("Unloading tab: closing CEF browser host")
        {
            let since = *done_at.get_or_insert_with(Instant::now);
            if since.elapsed() >= Duration::from_millis(400) {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    if !exited_early {
        #[cfg(target_os = "windows")]
        {
            let _ = Command::new("taskkill")
                .args(["/T", "/F", "/PID", &pid.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        let _ = child.kill();
    }
    let _ = child.wait();

    let stdout = std::fs::read_to_string(&stdout_path).unwrap_or_default();
    let stderr = std::fs::read_to_string(&stderr_path).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&work_dir);

    assert!(
        !exited_early,
        "vetra (cef) crashed or closed the main window when closing a tab!\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        stdout.contains("Hot-reloaded init.js"),
        "expected init.js hot-reload to fire\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        stdout.contains("Unloading tab: closing CEF browser host"),
        "expected real CEF browser close to execute\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        stdout.contains("smoke-close-ok"),
        "expected closeActiveTab script to finish\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        !stdout.contains("RefCell")
            && !stderr.contains("RefCell")
            && !stderr.contains("panicked")
            && !stderr.contains("FATAL"),
        "unexpected RefCell/panic/FATAL during tab close\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
}

#[cfg(feature = "cef")]
#[test]
fn full_tab_lifecycle_and_clean_exit_with_cef() {
    let _live_guard = lock_live_smoke();
    let bin = env!("CARGO_BIN_EXE_vetra");
    let work_dir = unique_work_dir("lifecycle");
    let profile_dir = work_dir.join("profile");
    std::fs::create_dir_all(&profile_dir).expect("create temp profile dir");
    std::fs::write(
        profile_dir.join("session.cfg"),
        "active_index = 0\ntab = 0\tabout:blank\tBlank\n",
    )
    .expect("seed initial web tab");

    let stdout_path = work_dir.join("stdout.log");
    let stderr_path = work_dir.join("stderr.log");
    let stdout_file = File::create(&stdout_path).expect("create stdout.log");
    let stderr_file = File::create(&stderr_path).expect("create stderr.log");

    let mut child = Command::new(bin)
        .current_dir(&work_dir)
        .env("VETRA_ENGINE", "cef")
        .env("VETRA_TEST_BACKGROUND", "1")
        .env("VETRA_LOG", "debug")
        .env("VETRA_PROFILE_DIR", work_dir.join("profile"))
        .stdout(Stdio::from(stdout_file))
        .stderr(Stdio::from(stderr_file))
        .spawn()
        .expect("spawn vetra binary");
    let pid = child.id();

    let ready_deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < ready_deadline {
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("GPUI window opened") && log.contains("TabId(1) loading=false") {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    std::thread::sleep(Duration::from_millis(800));

    // Exercise open -> switch -> navigate -> unload inactive -> close tabs (leaving 1 open).
    let script_path = work_dir.join("profile").join("init.js");
    std::fs::write(
        &script_path,
        r#"
vetra.tabs.open("https://example.org");
vetra.tabs.activate(0);
vetra.tabs.navigate("https://example.com/#smoke");
vetra.tabs.unloadInactive();
vetra.tabs.closeActive();
vetra.log("smoke-lifecycle-ok");
"#,
    )
    .expect("write lifecycle init.js");

    let lifecycle_deadline = Instant::now() + Duration::from_secs(4);
    let mut exited_early = false;
    while Instant::now() < lifecycle_deadline {
        if child.try_wait().expect("poll child").is_some() {
            exited_early = true;
            break;
        }
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("smoke-lifecycle-ok") {
            std::thread::sleep(Duration::from_millis(600));
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    assert!(
        !exited_early && child.try_wait().expect("poll child").is_none(),
        "vetra crashed or exited unexpectedly during tab lifecycle!\nSTDOUT:\n{}\nSTDERR:\n{}",
        std::fs::read_to_string(&stdout_path).unwrap_or_default(),
        std::fs::read_to_string(&stderr_path).unwrap_or_default()
    );

    #[cfg(target_os = "windows")]
    assert_live_gpui_window_has_icon_and_title(pid);

    // Now request a graceful window close (WM_CLOSE) and verify vetra exits cleanly without hanging.
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
        let gpui_hwnd = find_live_gpui_window_hwnd(pid);
        unsafe {
            let _ = PostMessageW(gpui_hwnd, WM_CLOSE, 0, 0);
        }
    }

    let exit_deadline = Instant::now() + Duration::from_secs(6);
    let mut exited_cleanly = false;
    while Instant::now() < exit_deadline {
        if child.try_wait().expect("poll exit").is_some() {
            exited_cleanly = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    if !exited_cleanly {
        #[cfg(target_os = "windows")]
        {
            let _ = Command::new("taskkill")
                .args(["/T", "/F", "/PID", &pid.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        let _ = child.kill();
    }
    let _ = child.wait();

    let stdout = std::fs::read_to_string(&stdout_path).unwrap_or_default();
    let stderr = std::fs::read_to_string(&stderr_path).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&work_dir);

    assert!(
        stdout.contains("smoke-lifecycle-ok"),
        "expected full lifecycle script to complete\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        stdout.contains("Unloading tab: closing CEF browser host"),
        "expected real CEF browser close during lifecycle\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        exited_cleanly,
        "vetra hung on graceful window close (WM_CLOSE)!\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        !stdout.contains("RefCell")
            && !stderr.contains("RefCell")
            && !stderr.contains("panicked")
            && !stderr.contains("FATAL"),
        "unexpected RefCell/panic/FATAL during lifecycle or exit\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn find_cef_widget_child_hwnd(
    parent_hwnd: windows_sys::Win32::Foundation::HWND,
) -> windows_sys::Win32::Foundation::HWND {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumChildWindows, GetClassNameW, IsWindowVisible,
    };

    struct ChildSearch {
        render_hwnd: HWND,
        widget_hwnd: HWND,
    }

    unsafe extern "system" fn enum_child(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if unsafe { IsWindowVisible(hwnd) } == 0 {
            return 1;
        }
        let ctx = unsafe { &mut *(lparam as *mut ChildSearch) };
        let mut buf = [0u16; 64];
        let len = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        if len > 0 {
            let class_name = String::from_utf16_lossy(&buf[..len as usize]);
            if class_name == "Chrome_RenderWidgetHostHWND" {
                ctx.render_hwnd = hwnd;
                return 0;
            }
            if class_name == "Chrome_WidgetWin_0" && ctx.widget_hwnd.is_null() {
                ctx.widget_hwnd = hwnd;
            }
        }
        1
    }

    let mut ctx = ChildSearch {
        render_hwnd: std::ptr::null_mut(),
        widget_hwnd: std::ptr::null_mut(),
    };
    unsafe {
        let _ = EnumChildWindows(
            parent_hwnd,
            Some(enum_child),
            &mut ctx as *mut ChildSearch as isize,
        );
    }
    if !ctx.render_hwnd.is_null() {
        ctx.render_hwnd
    } else {
        ctx.widget_hwnd
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn intercepts_hotkey_right_after_launch_when_cef_child_hwnd_receives_key_event() {
    let _live_guard = lock_live_smoke();
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, PostMessageW, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_KEYDOWN, WM_KEYUP,
        WM_LBUTTONDOWN, WM_LBUTTONUP, WM_NULL,
    };

    let bin = env!("CARGO_BIN_EXE_vetra");
    let work_dir = unique_work_dir("hotkey");
    let profile_dir = work_dir.join("profile");
    std::fs::create_dir_all(&profile_dir).expect("create temp profile dir");

    // Pre-seed init.js before launching vetra so we test initial startup registration
    // (without any Alt-Tab or hot-reload) when the CEF child HWND receives key events.
    std::fs::write(
        profile_dir.join("session.cfg"),
        "active_index = 0\ntab = 0\tabout:blank\tBlank\n",
    )
    .expect("seed initial web tab");
    std::fs::write(
        profile_dir.join("init.js"),
        r#"
let visible = true;
vetra.bind("Ctrl+B", () => {
    visible = !visible;
    vetra.ui.setPanelVisible("tab-bar", visible);
});
vetra.bind("F9", () => {
    visible = !visible;
    vetra.ui.setPanelVisible("tab-bar", visible);
    vetra.log(`smoke-cef-hotkey-visible:${visible}`);
});
"#,
    )
    .expect("write startup init.js");

    let stdout_path = work_dir.join("stdout.log");
    let stderr_path = work_dir.join("stderr.log");
    let stdout_file = File::create(&stdout_path).expect("create stdout.log");
    let stderr_file = File::create(&stderr_path).expect("create stderr.log");

    let mut child = Command::new(bin)
        .current_dir(&work_dir)
        .env("VETRA_ENGINE", "cef")
        .env("VETRA_TEST_BACKGROUND", "1")
        .env("VETRA_LOG", "debug")
        .env("VETRA_PROFILE_DIR", work_dir.join("profile"))
        .stdout(Stdio::from(stdout_file))
        .stderr(Stdio::from(stderr_file))
        .spawn()
        .expect("spawn vetra binary");
    let pid = child.id();

    let ready_deadline = Instant::now() + Duration::from_secs(12);
    let mut cef_hwnd = std::ptr::null_mut();
    while Instant::now() < ready_deadline {
        assert!(
            child.try_wait().expect("poll child").is_none(),
            "vetra exited prematurely before CEF child HWND appeared"
        );
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("GPUI window opened") && log.contains("TabId(1) loading=false") {
            let gpui_hwnd = find_live_gpui_window_hwnd(pid);
            let candidate = find_cef_widget_child_hwnd(gpui_hwnd);
            if !candidate.is_null() {
                let mut cls = [0u16; 64];
                let len = unsafe { GetClassNameW(candidate, cls.as_mut_ptr(), cls.len() as i32) };
                let class_name = String::from_utf16_lossy(&cls[..len.max(0) as usize]);
                if class_name == "Chrome_RenderWidgetHostHWND" {
                    cef_hwnd = candidate;
                    break;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    assert!(
        !cef_hwnd.is_null(),
        "expected visible Chrome_RenderWidgetHostHWND inside GPUI host window\nSTDOUT:\n{}\nSTDERR:\n{}",
        std::fs::read_to_string(&stdout_path).unwrap_or_default(),
        std::fs::read_to_string(&stderr_path).unwrap_or_default(),
    );

    // Post an inert (4, 4) click to focus `RenderWidgetHostViewAura` inside Aura's internal
    // `FocusController` (without stealing desktop focus, since `gpui_hwnd` has `WS_EX_NOACTIVATE`),
    // then post F9 directly to the live CEF render-widget HWND.
    std::thread::sleep(Duration::from_millis(120));
    const MK_LBUTTON_WPARAM: usize = 0x0001;
    const FOCUS_CLICK_LPARAM: isize = (4 << 16) | 4;
    const VK_F9: usize = 0x78;
    let focus_and_press_f9 = || {
        let click_hwnd = find_cef_widget_child_hwnd(find_live_gpui_window_hwnd(pid));
        assert!(
            !click_hwnd.is_null(),
            "expected live CEF child HWND at PostMessageW time"
        );
        unsafe {
            let _ = PostMessageW(
                click_hwnd,
                WM_LBUTTONDOWN,
                MK_LBUTTON_WPARAM,
                FOCUS_CLICK_LPARAM,
            );
            let _ = PostMessageW(click_hwnd, WM_LBUTTONUP, 0, FOCUS_CLICK_LPARAM);
            // Drain the target HWND's message queue so Aura actually processes the focus click
            // before we post F9 (prevents races under parallel CEF smoke-test load).
            let mut _sync_res = 0usize;
            let _ = SendMessageTimeoutW(
                click_hwnd,
                WM_NULL,
                0,
                0,
                SMTO_ABORTIFHUNG,
                2000,
                &mut _sync_res,
            );
        }
        std::thread::sleep(Duration::from_millis(120));
        let key_hwnd = find_cef_widget_child_hwnd(find_live_gpui_window_hwnd(pid));
        assert!(
            !key_hwnd.is_null(),
            "expected live CEF child HWND at key PostMessageW time"
        );
        unsafe {
            assert!(
                PostMessageW(key_hwnd, WM_KEYDOWN, VK_F9, 0x0043_0001) != 0,
                "PostMessageW(WM_KEYDOWN) failed"
            );
            assert!(
                PostMessageW(key_hwnd, WM_KEYUP, VK_F9, 0xC043_0001u32 as isize) != 0,
                "PostMessageW(WM_KEYUP) failed"
            );
        }
    };

    // Retry every 750ms ONLY while no F9 interception has occurred yet (under load, Aura's
    // hit-test surface may not be ready for the first 120ms focus click).
    focus_and_press_f9();
    let mut last_attempt = Instant::now();

    let hotkey_deadline = Instant::now() + Duration::from_secs(6);
    let mut intercepted = false;
    while Instant::now() < hotkey_deadline {
        if child.try_wait().expect("poll child").is_some() {
            break;
        }
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("smoke-cef-hotkey-visible:false") {
            intercepted = true;
            break;
        }
        if !log.contains("Intercepted browser shortcut in CEF")
            && last_attempt.elapsed() >= Duration::from_millis(750)
        {
            focus_and_press_f9();
            last_attempt = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    let _ = Command::new("taskkill")
        .args(["/T", "/F", "/PID", &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = child.kill();
    let _ = child.wait();

    let stdout = std::fs::read_to_string(&stdout_path).unwrap_or_default();
    let stderr = std::fs::read_to_string(&stderr_path).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&work_dir);

    assert!(
        intercepted,
        "expected CEF KeyboardHandler::on_pre_key_event to intercept F9 right after launch!\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_eq!(
        stdout.matches("smoke-cef-hotkey-visible:false").count(),
        1,
        "expected hotkey to fire exactly once (no double dispatch)!\nSTDOUT:\n{stdout}"
    );
    assert!(
        !stdout.contains("RefCell")
            && !stderr.contains("RefCell")
            && !stderr.contains("panicked")
            && !stderr.contains("FATAL"),
        "unexpected RefCell/panic/FATAL during CEF hotkey interception\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn starts_with_tab_bar_hidden_when_auto_hide_enabled_in_settings() {
    let _live_guard = lock_live_smoke();
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;

    fn cef_top_offset(
        gpui_hwnd: windows_sys::Win32::Foundation::HWND,
        cef_hwnd: windows_sys::Win32::Foundation::HWND,
    ) -> i32 {
        let mut parent_rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let mut child_rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe {
            assert!(GetWindowRect(gpui_hwnd, &mut parent_rc) != 0);
            assert!(GetWindowRect(cef_hwnd, &mut child_rc) != 0);
        }
        child_rc.top - parent_rc.top
    }

    let bin = env!("CARGO_BIN_EXE_vetra");
    let work_dir = unique_work_dir("autohide");
    let profile_dir = work_dir.join("profile");
    std::fs::create_dir_all(&profile_dir).expect("create temp profile dir");
    std::fs::write(profile_dir.join("settings.cfg"), "auto_hide_tabs = true\n")
        .expect("write startup settings.cfg");
    std::fs::write(
        profile_dir.join("session.cfg"),
        "active_index = 0\ntab = 0\tabout:blank\tBlank\n",
    )
    .expect("seed initial web tab");

    let stdout_path = work_dir.join("stdout.log");
    let stderr_path = work_dir.join("stderr.log");
    let stdout_file = File::create(&stdout_path).expect("create stdout.log");
    let stderr_file = File::create(&stderr_path).expect("create stderr.log");

    let mut child = Command::new(bin)
        .current_dir(&work_dir)
        .env("VETRA_ENGINE", "cef")
        .env("VETRA_TEST_BACKGROUND", "1")
        .env("VETRA_LOG", "debug")
        .env("VETRA_PROFILE_DIR", work_dir.join("profile"))
        .stdout(Stdio::from(stdout_file))
        .stderr(Stdio::from(stderr_file))
        .spawn()
        .expect("spawn vetra binary");
    let pid = child.id();

    let ready_deadline = Instant::now() + Duration::from_secs(12);
    let mut gpui_hwnd = std::ptr::null_mut();
    let mut cef_hwnd = std::ptr::null_mut();
    while Instant::now() < ready_deadline {
        assert!(
            child.try_wait().expect("poll child").is_none(),
            "vetra exited prematurely before CEF child HWND appeared"
        );
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("GPUI window opened") {
            let parent = find_live_gpui_window_hwnd(pid);
            let candidate = find_cef_widget_child_hwnd(parent);
            if !candidate.is_null() {
                gpui_hwnd = parent;
                cef_hwnd = candidate;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    assert!(
        !cef_hwnd.is_null(),
        "expected visible CEF child HWND inside GPUI host window"
    );
    std::thread::sleep(Duration::from_millis(300));
    let collapsed_offset = cef_top_offset(gpui_hwnd, cef_hwnd);

    // Reveal tab-bar via init.js hot-reload and verify CEF viewport shifts down by tab-bar height.
    std::fs::write(
        profile_dir.join("init.js"),
        r#"
vetra.ui.setPanelVisible("tab-bar", true);
vetra.log("smoke-autohide-expanded");
"#,
    )
    .expect("write reveal init.js");

    let expand_deadline = Instant::now() + Duration::from_secs(4);
    let mut expanded_logged = false;
    while Instant::now() < expand_deadline {
        if child.try_wait().expect("poll child").is_some() {
            break;
        }
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("smoke-autohide-expanded") {
            expanded_logged = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    std::thread::sleep(Duration::from_millis(250));
    let expanded_offset = cef_top_offset(gpui_hwnd, cef_hwnd);

    let _ = Command::new("taskkill")
        .args(["/T", "/F", "/PID", &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = child.kill();
    let _ = child.wait();

    let stdout = std::fs::read_to_string(&stdout_path).unwrap_or_default();
    let stderr = std::fs::read_to_string(&stderr_path).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&work_dir);

    assert!(
        expanded_logged,
        "expected init.js reveal log\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        expanded_offset >= collapsed_offset + 28,
        "expected startup auto_hide_tabs=true to hide tab-bar (collapsed_offset={collapsed_offset}, expanded_offset={expanded_offset})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        !stdout.contains("RefCell")
            && !stderr.contains("RefCell")
            && !stderr.contains("panicked")
            && !stderr.contains("FATAL"),
        "unexpected RefCell/panic/FATAL during auto-hide smoke test\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn opens_settings_and_about_as_tabs_and_hides_cef_child_hwnd() {
    let _live_guard = lock_live_smoke();
    let bin = env!("CARGO_BIN_EXE_vetra");
    let work_dir = unique_work_dir("internal-tabs");
    let profile_dir = work_dir.join("profile");
    std::fs::create_dir_all(&profile_dir).expect("create temp profile dir");
    std::fs::write(
        profile_dir.join("session.cfg"),
        "active_index = 0\ntab = 0\tabout:blank\tBlank\n",
    )
    .expect("seed initial web tab");

    let stdout_path = work_dir.join("stdout.log");
    let stderr_path = work_dir.join("stderr.log");
    let stdout_file = File::create(&stdout_path).expect("create stdout.log");
    let stderr_file = File::create(&stderr_path).expect("create stderr.log");

    let mut child = Command::new(bin)
        .current_dir(&work_dir)
        .env("VETRA_ENGINE", "cef")
        .env("VETRA_TEST_BACKGROUND", "1")
        .env("VETRA_LOG", "debug")
        .env("VETRA_PROFILE_DIR", work_dir.join("profile"))
        .stdout(Stdio::from(stdout_file))
        .stderr(Stdio::from(stderr_file))
        .spawn()
        .expect("spawn vetra binary");
    let pid = child.id();

    let ready_deadline = Instant::now() + Duration::from_secs(12);
    let mut gpui_hwnd = std::ptr::null_mut();
    let mut cef_visible_initial = false;
    while Instant::now() < ready_deadline {
        assert!(
            child.try_wait().expect("poll child").is_none(),
            "vetra exited prematurely before CEF child HWND appeared"
        );
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("GPUI window opened") {
            let parent = find_live_gpui_window_hwnd(pid);
            if !find_cef_widget_child_hwnd(parent).is_null() {
                gpui_hwnd = parent;
                cef_visible_initial = true;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(
        cef_visible_initial,
        "expected initial visible CEF child HWND"
    );
    let initial_settings_raw = std::fs::read_to_string(profile_dir.join("settings.cfg")).ok();
    let settings_file_created = initial_settings_raw
        .as_deref()
        .is_some_and(|raw| raw.contains("language = en"));

    // 1. Open vetra://settings tab -> CEF child HWND must be hidden and title becomes "Settings • Vetra".
    std::fs::write(
        profile_dir.join("init.js"),
        r#"
vetra.tabs.open("vetra://settings");
vetra.log("smoke-internal-settings");
"#,
    )
    .expect("write settings tab init.js");

    let mut settings_ok = false;
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("smoke-internal-settings")
            && find_cef_widget_child_hwnd(gpui_hwnd).is_null()
            && read_window_title(gpui_hwnd) == "Settings • Vetra"
        {
            settings_ok = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    // 2. Open vetra://about tab -> CEF child HWND stays hidden and title becomes "About • Vetra".
    std::fs::write(
        profile_dir.join("init.js"),
        r#"
vetra.tabs.open("vetra://about");
vetra.log("smoke-internal-about");
"#,
    )
    .expect("write about tab init.js");

    let mut about_ok = false;
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("smoke-internal-about")
            && find_cef_widget_child_hwnd(gpui_hwnd).is_null()
            && read_window_title(gpui_hwnd) == "About • Vetra"
        {
            about_ok = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    // 2b. Open vetra://credits tab -> CEF child HWND stays hidden and title becomes "Licenses • Vetra".
    std::fs::write(
        profile_dir.join("init.js"),
        r#"
vetra.tabs.open("vetra://credits");
vetra.log("smoke-internal-credits");
"#,
    )
    .expect("write credits tab init.js");

    let mut credits_ok = false;
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("smoke-internal-credits")
            && find_cef_widget_child_hwnd(gpui_hwnd).is_null()
            && read_window_title(gpui_hwnd) == "Licenses • Vetra"
        {
            credits_ok = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    // 3. Switch language to Russian in settings.cfg -> active Credits tab, About tab, and Settings tab retitle live.
    std::fs::write(
        profile_dir.join("settings.cfg"),
        "language = ru\nauto_hide_tabs = false\n",
    )
    .expect("write Russian settings.cfg");

    let mut credits_ru_ok = false;
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        if find_cef_widget_child_hwnd(gpui_hwnd).is_null()
            && read_window_title(gpui_hwnd) == "Лицензии • Vetra"
        {
            credits_ru_ok = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    std::fs::write(
        profile_dir.join("init.js"),
        r#"
vetra.tabs.activate(2);
vetra.log("smoke-internal-about-ru");
"#,
    )
    .expect("write activate about tab init.js");

    let mut about_ru_ok = false;
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("smoke-internal-about-ru")
            && find_cef_widget_child_hwnd(gpui_hwnd).is_null()
            && read_window_title(gpui_hwnd) == "О программе • Vetra"
        {
            about_ru_ok = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    std::fs::write(
        profile_dir.join("init.js"),
        r#"
vetra.tabs.activate(1);
vetra.log("smoke-internal-settings-ru");
"#,
    )
    .expect("write activate settings tab init.js");

    let mut settings_ru_ok = false;
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("smoke-internal-settings-ru")
            && find_cef_widget_child_hwnd(gpui_hwnd).is_null()
            && read_window_title(gpui_hwnd) == "Настройки • Vetra"
        {
            settings_ru_ok = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    // 4. Open built-in Chromium credits (`chrome://credits`) -> CEF child HWND must become visible and render Credits.
    std::fs::write(
        profile_dir.join("init.js"),
        r#"
vetra.tabs.open("chrome://credits");
vetra.log("smoke-internal-chrome-credits");
"#,
    )
    .expect("write chrome://credits init.js");

    let mut back_to_web_ok = false;
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("smoke-internal-chrome-credits")
            && !find_cef_widget_child_hwnd(gpui_hwnd).is_null()
            && read_window_title(gpui_hwnd) == "Credits • Vetra"
        {
            back_to_web_ok = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    let _ = Command::new("taskkill")
        .args(["/T", "/F", "/PID", &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = child.kill();
    let _ = child.wait();

    let stdout = std::fs::read_to_string(&stdout_path).unwrap_or_default();
    let stderr = std::fs::read_to_string(&stderr_path).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&work_dir);

    assert!(
        settings_file_created,
        "expected profile/settings.cfg to exist on initial startup with 'language = en', got {initial_settings_raw:?}"
    );
    assert!(
        settings_ok,
        "expected vetra://settings tab to hide CEF HWND and set title to 'Settings • Vetra'\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        about_ok,
        "expected vetra://about tab to keep CEF HWND hidden and set title to 'About • Vetra'\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        credits_ok,
        "expected vetra://credits tab to keep CEF HWND hidden and set title to 'Licenses • Vetra'\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        credits_ru_ok,
        "expected switching language = ru to retitle active Credits tab to 'Лицензии • Vetra'\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        about_ru_ok,
        "expected already-open About tab to retitle to 'О программе • Vetra' after language switch\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        settings_ru_ok,
        "expected already-open Settings tab to retitle to 'Настройки • Vetra' after language switch\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        back_to_web_ok,
        "expected opening chrome://credits to show CEF child HWND and render 'Credits • Vetra'\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        !stdout.contains("RefCell")
            && !stderr.contains("RefCell")
            && !stderr.contains("panicked")
            && !stderr.contains("FATAL"),
        "unexpected RefCell/panic/FATAL during internal tabs smoke test\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn downloads_and_renders_raster_and_svg_favicons_with_404_fallback_in_cef() {
    let _live_guard = lock_live_smoke();
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    const REAL_ICO_BYTES: &[u8] = include_bytes!("../../../assets/icon.ico");
    const SAMPLE_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect width="24" height="24" rx="5" fill="#3b82f6"/></svg>"##;

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind local test server");
    listener
        .set_nonblocking(true)
        .expect("set listener nonblocking");
    let port = listener.local_addr().expect("local_addr").port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_for_server = stop.clone();
    let late_iframe_served = Arc::new(AtomicBool::new(false));
    let late_iframe_served_for_server = late_iframe_served.clone();

    let server_thread = std::thread::spawn(move || {
        while !stop_for_server.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                    let mut buf = [0u8; 2048];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let path = req
                        .lines()
                        .next()
                        .and_then(|line| line.split_whitespace().nth(1))
                        .unwrap_or("/");

                    let (status, content_type, body): (&str, &str, Vec<u8>) = match path {
                        "/raster" => (
                            "200 OK",
                            "text/html; charset=utf-8",
                            br#"<!doctype html><html><head><title>Raster Favicon Page</title><link rel="icon" href="/broken-404.png"><link rel="icon" type="image/x-icon" href="/good.ico"></head><body>ok</body></html>"#.to_vec(),
                        ),
                        "/good.ico" => ("200 OK", "image/x-icon", REAL_ICO_BYTES.to_vec()),
                        "/svg" => {
                            // Hold response briefly so GPUI renders multiple live frames of the
                            // animated tab loading spinner before transitioning to the SVG favicon,
                            // then mount a post-onload dynamic `<iframe>` (like Twitch SPA) to verify
                            // subframe navigations do not flash the tab loading spinner again.
                            std::thread::sleep(Duration::from_millis(240));
                            (
                                "200 OK",
                                "text/html; charset=utf-8",
                                br#"<!doctype html><html><head><title>SVG Favicon Page</title><link rel="icon" type="image/svg+xml" href="/icon.svg"></head><body>svg<script>window.addEventListener("load",()=>{setTimeout(()=>{const f=document.createElement("iframe");f.src="/late-iframe";document.body.appendChild(f);},120);});</script></body></html>"#.to_vec(),
                            )
                        }
                        "/late-iframe" => {
                            std::thread::sleep(Duration::from_millis(140));
                            late_iframe_served_for_server.store(true, Ordering::Release);
                            (
                                "200 OK",
                                "text/html; charset=utf-8",
                                b"<!doctype html><html><body>subframe</body></html>".to_vec(),
                            )
                        }
                        "/icon.svg" => ("200 OK", "image/svg+xml", SAMPLE_SVG.to_vec()),
                        _ => ("404 Not Found", "text/plain", b"not found".to_vec()),
                    };

                    let header = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(header.as_bytes());
                    let _ = stream.write_all(&body);
                    let _ = stream.flush();
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(15));
                }
                Err(_) => break,
            }
        }
    });

    let bin = env!("CARGO_BIN_EXE_vetra");
    let work_dir = unique_work_dir("favicons");
    let profile_dir = work_dir.join("profile");
    std::fs::create_dir_all(&profile_dir).expect("create temp profile dir");

    let stdout_path = work_dir.join("stdout.log");
    let stderr_path = work_dir.join("stderr.log");
    let stdout_file = File::create(&stdout_path).expect("create stdout.log");
    let stderr_file = File::create(&stderr_path).expect("create stderr.log");

    let raster_url = format!("http://127.0.0.1:{port}/raster");
    let svg_url = format!("http://127.0.0.1:{port}/svg");

    let mut child = Command::new(bin)
        .current_dir(&work_dir)
        .env("VETRA_ENGINE", "cef")
        .env("VETRA_TEST_BACKGROUND", "1")
        .env("VETRA_LOG", "debug")
        .env("VETRA_PROFILE_DIR", work_dir.join("profile"))
        .stdout(Stdio::from(stdout_file))
        .stderr(Stdio::from(stderr_file))
        .spawn()
        .expect("spawn vetra binary");
    let pid = child.id();

    let ready_deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < ready_deadline {
        assert!(
            child.try_wait().expect("poll child").is_none(),
            "vetra exited prematurely before GPUI window opened"
        );
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("GPUI window opened") {
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    std::thread::sleep(Duration::from_millis(600));

    // 1. Navigate active tab to /raster (first <link> returns 404, second <link> serves /good.png).
    std::fs::write(
        profile_dir.join("init.js"),
        format!(
            r#"
vetra.tabs.navigate("{raster_url}");
vetra.log("smoke-favicon-raster-nav");
"#
        ),
    )
    .expect("write raster favicon init.js");

    let mut first_favicon_loaded = false;
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        assert!(
            child.try_wait().expect("poll child").is_none(),
            "vetra exited prematurely while loading first favicon"
        );
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("smoke-favicon-raster-nav") && log.contains("Updated tab favicon") {
            first_favicon_loaded = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    // Open second tab with SVG favicon and unload inactive tab 0 to exercise unloaded favicon rendering.
    std::fs::write(
        profile_dir.join("init.js"),
        format!(
            r#"
vetra.tabs.open("{svg_url}");
vetra.tabs.unloadInactive();
vetra.log("smoke-favicon-svg-opened");
"#
        ),
    )
    .expect("write svg favicon init.js");

    let mut second_favicon_loaded = false;
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        if child.try_wait().expect("poll child").is_some() {
            break;
        }
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("smoke-favicon-svg-opened")
            && log.matches("Updated tab favicon").count() >= 2
            && late_iframe_served.load(Ordering::Acquire)
        {
            std::thread::sleep(Duration::from_millis(250));
            second_favicon_loaded = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    stop.store(true, Ordering::Relaxed);
    let _ = server_thread.join();

    let _ = Command::new("taskkill")
        .args(["/T", "/F", "/PID", &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = child.kill();
    let _ = child.wait();

    let stdout = std::fs::read_to_string(&stdout_path).unwrap_or_default();
    let stderr = std::fs::read_to_string(&stderr_path).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&work_dir);

    assert!(
        first_favicon_loaded,
        "expected CEF to fall back past 404 icon and load /good.ico favicon\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        second_favicon_loaded,
        "expected CEF to rasterize and deliver /icon.svg favicon on second tab\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        late_iframe_served.load(Ordering::Acquire),
        "expected post-onload dynamic iframe to be fetched by CEF\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_eq!(
        stdout.matches("Tab TabId(2) loading=true").count(),
        1,
        "expected TabId(2) spinner to start once for main frame and NOT re-trigger on post-onload iframe\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_eq!(
        stdout.matches("Tab TabId(2) loading=false").count(),
        1,
        "expected TabId(2) spinner to finish once for main frame without iframe flicker\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        !stdout.contains("RefCell")
            && !stderr.contains("RefCell")
            && !stderr.contains("panicked")
            && !stderr.contains("FATAL"),
        "unexpected RefCell/panic/FATAL during CEF favicon smoke test\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn expands_window_and_cef_viewport_to_full_monitor_on_html5_fullscreen() {
    let _live_guard = lock_live_smoke();
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromWindow,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetClientRect, GetWindowLongPtrW, GetWindowRect, IsWindow, MA_NOACTIVATE,
        PostMessageW, SendMessageW, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP,
        WM_MOUSEACTIVATE, WM_PAINT, WS_EX_NOACTIVATE,
    };

    const FULLSCREEN_HTML: &[u8] = br#"<!doctype html>
<html><head><title>Fullscreen Probe</title>
<style>html,body{margin:0;padding:0;width:100%;height:100%;}</style>
</head><body>
<button id="toggle" style="position:fixed;inset:0;width:100vw;height:100vh;border:0;">FS</button>
<script>
window.addEventListener('load', () => {
  fetch('/ready');
});
document.getElementById('toggle').addEventListener('click', async () => {
  try {
    if (!document.fullscreenElement) {
      await document.documentElement.requestFullscreen();
    } else {
      await document.exitFullscreen();
    }
  } catch (err) {
    fetch('/fs-error?msg=' + encodeURIComponent(String(err)));
  }
});
document.addEventListener('fullscreenchange', () => {
  const active = Boolean(document.fullscreenElement);
  fetch('/fs-state?active=' + active);
});
</script>
</body></html>"#;

    fn window_rect(hwnd: windows_sys::Win32::Foundation::HWND) -> RECT {
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe {
            assert!(GetWindowRect(hwnd, &mut rc) != 0, "GetWindowRect failed");
        }
        rc
    }

    fn client_size(hwnd: windows_sys::Win32::Foundation::HWND) -> (i32, i32) {
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe {
            assert!(GetClientRect(hwnd, &mut rc) != 0, "GetClientRect failed");
        }
        (rc.right - rc.left, rc.bottom - rc.top)
    }

    fn primary_monitor_size(hwnd: windows_sys::Win32::Foundation::HWND) -> (i32, i32) {
        unsafe {
            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            assert!(
                GetMonitorInfoW(monitor, &mut info) != 0,
                "GetMonitorInfoW failed"
            );
            (
                info.rcMonitor.right - info.rcMonitor.left,
                info.rcMonitor.bottom - info.rcMonitor.top,
            )
        }
    }

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind local fullscreen probe server");
    listener
        .set_nonblocking(true)
        .expect("set listener nonblocking");
    let port = listener.local_addr().expect("local_addr").port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_for_server = stop.clone();
    let page_ready = Arc::new(AtomicBool::new(false));
    let page_ready_for_server = page_ready.clone();
    let fs_events: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let fs_events_for_server = fs_events.clone();

    let server_thread = std::thread::spawn(move || {
        while !stop_for_server.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                    let mut buf = [0u8; 2048];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let target = req
                        .lines()
                        .next()
                        .and_then(|line| line.split_whitespace().nth(1))
                        .unwrap_or("/");

                    let (status, content_type, body): (&str, &str, &[u8]) = if target == "/ready" {
                        page_ready_for_server.store(true, Ordering::Release);
                        ("200 OK", "text/plain", b"ok")
                    } else if let Some(rest) = target.strip_prefix("/fs-state?") {
                        fs_events_for_server
                            .lock()
                            .expect("fs_events lock")
                            .push(rest.to_string());
                        ("200 OK", "text/plain", b"ok")
                    } else if let Some(err) = target.strip_prefix("/fs-error?") {
                        fs_events_for_server
                            .lock()
                            .expect("fs_events lock")
                            .push(format!("error:{err}"));
                        ("200 OK", "text/plain", b"ok")
                    } else if target == "/fullscreen" {
                        ("200 OK", "text/html; charset=utf-8", FULLSCREEN_HTML)
                    } else {
                        ("404 Not Found", "text/plain", b"not found")
                    };

                    let header = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(header.as_bytes());
                    let _ = stream.write_all(body);
                    let _ = stream.flush();
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(15));
                }
                Err(_) => break,
            }
        }
    });

    let bin = env!("CARGO_BIN_EXE_vetra");
    let work_dir = unique_work_dir("fullscreen");
    let profile_dir = work_dir.join("profile");
    std::fs::create_dir_all(&profile_dir).expect("create temp profile dir");
    std::fs::write(
        profile_dir.join("session.cfg"),
        "active_index = 0\ntab = 0\tabout:blank\tBlank\n",
    )
    .expect("seed initial web tab");

    let stdout_path = work_dir.join("stdout.log");
    let stderr_path = work_dir.join("stderr.log");
    let stdout_file = File::create(&stdout_path).expect("create stdout.log");
    let stderr_file = File::create(&stderr_path).expect("create stderr.log");

    let mut child = Command::new(bin)
        .current_dir(&work_dir)
        .env("VETRA_ENGINE", "cef")
        .env("VETRA_TEST_BACKGROUND", "1")
        .env("VETRA_LOG", "debug")
        .env("VETRA_PROFILE_DIR", work_dir.join("profile"))
        .stdout(Stdio::from(stdout_file))
        .stderr(Stdio::from(stderr_file))
        .spawn()
        .expect("spawn vetra binary");
    let pid = child.id();

    let ready_deadline = Instant::now() + Duration::from_secs(12);
    let mut gpui_hwnd = std::ptr::null_mut();
    let mut cef_hwnd = std::ptr::null_mut();
    while Instant::now() < ready_deadline {
        assert!(
            child.try_wait().expect("poll child").is_none(),
            "vetra exited prematurely before GPUI window opened"
        );
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("GPUI window opened") {
            let parent = find_live_gpui_window_hwnd(pid);
            let candidate = find_cef_widget_child_hwnd(parent);
            if !candidate.is_null() {
                gpui_hwnd = parent;
                cef_hwnd = candidate;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    assert!(!cef_hwnd.is_null(), "expected visible CEF child HWND");
    std::thread::sleep(Duration::from_millis(300));

    let (monitor_w, monitor_h) = primary_monitor_size(gpui_hwnd);
    let initial_gpui_rc = window_rect(gpui_hwnd);
    let initial_cef_rc = window_rect(cef_hwnd);
    let initial_win_w = initial_gpui_rc.right - initial_gpui_rc.left;
    let initial_win_h = initial_gpui_rc.bottom - initial_gpui_rc.top;
    let initial_top_offset = initial_cef_rc.top - initial_gpui_rc.top;
    assert!(
        initial_top_offset >= 50,
        "expected initial CEF viewport below #chrome, got top offset {initial_top_offset}"
    );

    let probe_url = format!("http://127.0.0.1:{port}/fullscreen");
    std::fs::write(
        profile_dir.join("init.js"),
        format!("vetra.tabs.navigate(\"{probe_url}\");\n"),
    )
    .expect("write fullscreen probe init.js");

    let nav_deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < nav_deadline {
        if page_ready.load(Ordering::Acquire) {
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        page_ready.load(Ordering::Acquire),
        "fullscreen probe page did not finish loading"
    );
    std::thread::sleep(Duration::from_millis(200));

    let click_lparam: isize = (120 << 16) | 120;
    const MK_LBUTTON_WPARAM: usize = 0x0001;

    // 1. Click page button -> enters HTML5 fullscreen; window & CEF child HWND must fill full monitor.
    let target_hwnd = find_cef_widget_child_hwnd(gpui_hwnd);
    unsafe {
        let _ = PostMessageW(target_hwnd, WM_LBUTTONDOWN, MK_LBUTTON_WPARAM, click_lparam);
        let _ = PostMessageW(target_hwnd, WM_LBUTTONUP, 0, click_lparam);
    }

    let enter_deadline = Instant::now() + Duration::from_secs(5);
    let mut entered_js = false;
    let mut expanded_to_monitor = false;
    let mut toast_client_during_fs: Option<(i32, i32)> = None;
    let mut toast_hwnd_initial = std::ptr::null_mut();
    let mut toast_has_noactivate_exstyle = false;
    let mut toast_returns_ma_noactivate = false;
    while Instant::now() < enter_deadline {
        if child.try_wait().expect("poll child").is_some() {
            break;
        }
        entered_js = fs_events
            .lock()
            .expect("fs_events lock")
            .iter()
            .any(|e| e == "active=true");
        let gpui_rc = window_rect(gpui_hwnd);
        let (gpui_client_w, gpui_client_h) = client_size(gpui_hwnd);
        let live_cef = find_cef_widget_child_hwnd(gpui_hwnd);
        let toast_hwnd = find_secondary_gpui_window_hwnd(pid, gpui_hwnd);
        if !toast_hwnd.is_null() {
            let cs = client_size(toast_hwnd);
            toast_client_during_fs = Some(cs);
            let ex_style = unsafe { GetWindowLongPtrW(toast_hwnd, GWL_EXSTYLE) };
            let has_noact = (ex_style & (WS_EX_NOACTIVATE as isize)) != 0;
            if has_noact && (36..=120).contains(&cs.1) {
                toast_hwnd_initial = toast_hwnd;
                toast_has_noactivate_exstyle = true;
                let ma = unsafe {
                    SendMessageW(
                        toast_hwnd,
                        WM_MOUSEACTIVATE,
                        gpui_hwnd as usize,
                        ((WM_LBUTTONDOWN as isize) << 16) | 1,
                    )
                };
                toast_returns_ma_noactivate = ma == MA_NOACTIVATE as isize;
            }
        }
        if entered_js
            && !live_cef.is_null()
            && !toast_hwnd_initial.is_null()
            && toast_has_noactivate_exstyle
        {
            let cef_rc = window_rect(live_cef);
            let cef_w = cef_rc.right - cef_rc.left;
            let cef_h = cef_rc.bottom - cef_rc.top;
            let top_offset = cef_rc.top - gpui_rc.top;
            if gpui_client_w == monitor_w
                && gpui_client_h == monitor_h
                && cef_w == monitor_w
                && cef_h == monitor_h
                && top_offset == 0
            {
                expanded_to_monitor = true;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }

    // 1b. Clicking `×` on the fullscreen plaque must dismiss ONLY the plaque without leaving fullscreen.
    let mut dismissed_toast_without_exiting_fs = false;
    if expanded_to_monitor && !toast_hwnd_initial.is_null() {
        let (tw, th) = client_size(toast_hwnd_initial);
        let scale = (th as f32 / 40.0).max(0.5);
        let close_x = (tw - (21.0 * scale).round() as i32).max(1);
        let close_y = (th / 2).max(1);
        let close_lparam: isize = ((close_y as isize) << 16) | ((close_x as isize) & 0xFFFF);
        unsafe {
            let _ = SendMessageW(toast_hwnd_initial, WM_PAINT, 0, 0);
            let _ = PostMessageW(
                toast_hwnd_initial,
                WM_LBUTTONDOWN,
                MK_LBUTTON_WPARAM,
                close_lparam,
            );
            let _ = PostMessageW(toast_hwnd_initial, WM_LBUTTONUP, 0, close_lparam);
        }
        let dismiss_deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < dismiss_deadline {
            unsafe {
                if IsWindow(toast_hwnd_initial) != 0 {
                    let _ = PostMessageW(toast_hwnd_initial, WM_PAINT, 0, 0);
                }
            }
            if find_secondary_gpui_window_hwnd(pid, gpui_hwnd).is_null() {
                let (cw, ch) = client_size(gpui_hwnd);
                let any_exit = fs_events
                    .lock()
                    .expect("fs_events lock")
                    .iter()
                    .any(|e| e == "active=false");
                if cw == monitor_w && ch == monitor_h && !any_exit {
                    dismissed_toast_without_exiting_fs = true;
                }
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    let fs_gpui_rc = window_rect(gpui_hwnd);
    let fs_client = client_size(gpui_hwnd);
    let live_cef_during_fs = find_cef_widget_child_hwnd(gpui_hwnd);
    let fs_cef_rc = if !live_cef_during_fs.is_null() {
        window_rect(live_cef_during_fs)
    } else {
        RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        }
    };

    // 2. Click page button again -> exits HTML5 fullscreen; window & #chrome restore cleanly.
    if entered_js && !live_cef_during_fs.is_null() {
        unsafe {
            let _ = PostMessageW(
                live_cef_during_fs,
                WM_LBUTTONDOWN,
                MK_LBUTTON_WPARAM,
                click_lparam,
            );
            let _ = PostMessageW(live_cef_during_fs, WM_LBUTTONUP, 0, click_lparam);
        }
    }

    let exit_deadline = Instant::now() + Duration::from_secs(5);
    let mut restored_windowed = false;
    while Instant::now() < exit_deadline {
        if !expanded_to_monitor || child.try_wait().expect("poll child").is_some() {
            break;
        }
        let exited_js = fs_events
            .lock()
            .expect("fs_events lock")
            .iter()
            .any(|e| e == "active=false");
        let gpui_rc = window_rect(gpui_hwnd);
        let live_cef = find_cef_widget_child_hwnd(gpui_hwnd);
        if exited_js && !live_cef.is_null() {
            let cef_rc = window_rect(live_cef);
            let win_w = gpui_rc.right - gpui_rc.left;
            let win_h = gpui_rc.bottom - gpui_rc.top;
            let top_offset = cef_rc.top - gpui_rc.top;
            if win_w == initial_win_w && win_h == initial_win_h && top_offset == initial_top_offset
            {
                restored_windowed = true;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }

    // 3. Re-enter HTML5 fullscreen, then press Escape on CEF child HWND -> renderer exits DOM
    //    fullscreen and host window + #chrome restore cleanly.
    let mut restored_on_escape = false;
    if restored_windowed {
        let esc_enter_cef = find_cef_widget_child_hwnd(gpui_hwnd);
        unsafe {
            let _ = PostMessageW(
                esc_enter_cef,
                WM_LBUTTONDOWN,
                MK_LBUTTON_WPARAM,
                click_lparam,
            );
            let _ = PostMessageW(esc_enter_cef, WM_LBUTTONUP, 0, click_lparam);
        }
        let esc_enter_deadline = Instant::now() + Duration::from_secs(5);
        let mut entered_for_esc = false;
        let mut esc_toast_hwnd = std::ptr::null_mut();
        while Instant::now() < esc_enter_deadline {
            let enter_count = fs_events
                .lock()
                .expect("fs_events lock")
                .iter()
                .filter(|e| e.as_str() == "active=true")
                .count();
            let (cw, ch) = client_size(gpui_hwnd);
            let candidate_toast = find_secondary_gpui_window_hwnd(pid, gpui_hwnd);
            if enter_count >= 2 && cw == monitor_w && ch == monitor_h && !candidate_toast.is_null()
            {
                let (_, th) = client_size(candidate_toast);
                if (36..=120).contains(&th) {
                    esc_toast_hwnd = candidate_toast;
                    entered_for_esc = true;
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(40));
        }

        if entered_for_esc {
            // Click neutral prefix text on the plaque first, then press Escape (must still exit!).
            if !esc_toast_hwnd.is_null() {
                let (_, th) = client_size(esc_toast_hwnd);
                let scale = (th as f32 / 40.0).max(0.5);
                let bg_x = (24.0 * scale).round().max(2.0) as i32;
                let bg_y = (th / 2).max(1);
                let bg_lparam: isize = ((bg_y as isize) << 16) | ((bg_x as isize) & 0xFFFF);
                unsafe {
                    let _ = SendMessageW(esc_toast_hwnd, WM_PAINT, 0, 0);
                    let _ =
                        PostMessageW(esc_toast_hwnd, WM_LBUTTONDOWN, MK_LBUTTON_WPARAM, bg_lparam);
                    let _ = PostMessageW(esc_toast_hwnd, WM_LBUTTONUP, 0, bg_lparam);
                }
                std::thread::sleep(Duration::from_millis(60));
            }

            const VK_ESCAPE: usize = 0x1B;
            let esc_target = if !esc_toast_hwnd.is_null() {
                // Also exercises FullscreenToastView's own Escape fallback directly on the plaque!
                esc_toast_hwnd
            } else {
                find_cef_widget_child_hwnd(gpui_hwnd)
            };
            unsafe {
                let _ = PostMessageW(esc_target, WM_KEYDOWN, VK_ESCAPE, 0x0001_0001);
                let _ = PostMessageW(esc_target, WM_KEYUP, VK_ESCAPE, 0xC001_0001u32 as isize);
            }
            let esc_exit_deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < esc_exit_deadline {
                let gpui_rc = window_rect(gpui_hwnd);
                let win_w = gpui_rc.right - gpui_rc.left;
                let win_h = gpui_rc.bottom - gpui_rc.top;
                let exited_count = fs_events
                    .lock()
                    .expect("fs_events lock")
                    .iter()
                    .filter(|e| e.as_str() == "active=false")
                    .count();
                let live_cef = find_cef_widget_child_hwnd(gpui_hwnd);
                if exited_count >= 2 && !live_cef.is_null() {
                    let cef_rc = window_rect(live_cef);
                    let top_offset = cef_rc.top - gpui_rc.top;
                    if win_w == initial_win_w
                        && win_h == initial_win_h
                        && top_offset == initial_top_offset
                    {
                        restored_on_escape = true;
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(25));
            }
        }
    }

    // 3b. Re-enter HTML5 fullscreen, then click the inline "Exit" link on the plaque -> must exit
    //     renderer fullscreen and restore windowed size + #chrome purely via mouse click.
    let mut restored_on_toast_exit_link = false;
    if restored_on_escape {
        let link_enter_cef = find_cef_widget_child_hwnd(gpui_hwnd);
        unsafe {
            let _ = PostMessageW(
                link_enter_cef,
                WM_LBUTTONDOWN,
                MK_LBUTTON_WPARAM,
                click_lparam,
            );
            let _ = PostMessageW(link_enter_cef, WM_LBUTTONUP, 0, click_lparam);
        }
        let link_enter_deadline = Instant::now() + Duration::from_secs(5);
        let mut link_toast_hwnd = std::ptr::null_mut();
        while Instant::now() < link_enter_deadline {
            let enter_count = fs_events
                .lock()
                .expect("fs_events lock")
                .iter()
                .filter(|e| e.as_str() == "active=true")
                .count();
            let (cw, ch) = client_size(gpui_hwnd);
            let candidate_toast = find_secondary_gpui_window_hwnd(pid, gpui_hwnd);
            if enter_count >= 3 && cw == monitor_w && ch == monitor_h && !candidate_toast.is_null()
            {
                let (_, th) = client_size(candidate_toast);
                if (36..=120).contains(&th) {
                    link_toast_hwnd = candidate_toast;
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(40));
        }

        if !link_toast_hwnd.is_null() {
            let (tw, th) = client_size(link_toast_hwnd);
            let scale = (th as f32 / 40.0).max(0.5);
            let tw_logical = tw as f32 / scale;
            let text_w_logical = (tw_logical - 68.0).max(100.0);
            let exit_link_x = ((15.0 + 0.395 * text_w_logical) * scale).round() as i32;
            let exit_link_y = (th / 2).max(1);
            let exit_link_lparam: isize =
                ((exit_link_y as isize) << 16) | ((exit_link_x as isize) & 0xFFFF);
            unsafe {
                let _ = SendMessageW(link_toast_hwnd, WM_PAINT, 0, 0);
                let _ = PostMessageW(
                    link_toast_hwnd,
                    WM_LBUTTONDOWN,
                    MK_LBUTTON_WPARAM,
                    exit_link_lparam,
                );
                let _ = PostMessageW(link_toast_hwnd, WM_LBUTTONUP, 0, exit_link_lparam);
            }
            let link_exit_deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < link_exit_deadline {
                let gpui_rc = window_rect(gpui_hwnd);
                let win_w = gpui_rc.right - gpui_rc.left;
                let win_h = gpui_rc.bottom - gpui_rc.top;
                let exited_count = fs_events
                    .lock()
                    .expect("fs_events lock")
                    .iter()
                    .filter(|e| e.as_str() == "active=false")
                    .count();
                let live_cef = find_cef_widget_child_hwnd(gpui_hwnd);
                if exited_count >= 3 && !live_cef.is_null() {
                    let cef_rc = window_rect(live_cef);
                    let top_offset = cef_rc.top - gpui_rc.top;
                    if win_w == initial_win_w
                        && win_h == initial_win_h
                        && top_offset == initial_top_offset
                    {
                        restored_on_toast_exit_link = true;
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(25));
            }
        }
    }

    // 4. Re-enter HTML5 fullscreen, then open a new tab -> must exit fullscreen & restore chrome.
    let mut restored_on_tab_switch = false;
    if restored_on_toast_exit_link {
        let reenter_cef = find_cef_widget_child_hwnd(gpui_hwnd);
        unsafe {
            let _ = PostMessageW(reenter_cef, WM_LBUTTONDOWN, MK_LBUTTON_WPARAM, click_lparam);
            let _ = PostMessageW(reenter_cef, WM_LBUTTONUP, 0, click_lparam);
        }
        let reenter_deadline = Instant::now() + Duration::from_secs(5);
        let mut reentered = false;
        while Instant::now() < reenter_deadline {
            let (cw, ch) = client_size(gpui_hwnd);
            if cw == monitor_w && ch == monitor_h {
                reentered = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(60));
        }

        if reentered {
            std::fs::write(
                profile_dir.join("init.js"),
                "vetra.tabs.open(\"vetra://about\");\nvetra.log(\"smoke-fs-tab-switch\");\n",
            )
            .expect("write tab-switch init.js");

            let switch_deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < switch_deadline {
                let gpui_rc = window_rect(gpui_hwnd);
                let win_w = gpui_rc.right - gpui_rc.left;
                let win_h = gpui_rc.bottom - gpui_rc.top;
                let exited_count = fs_events
                    .lock()
                    .expect("fs_events lock")
                    .iter()
                    .filter(|e| e.as_str() == "active=false")
                    .count();
                if win_w == initial_win_w && win_h == initial_win_h && exited_count >= 4 {
                    restored_on_tab_switch = true;
                    break;
                }
                std::thread::sleep(Duration::from_millis(60));
            }
        }
    }

    stop.store(true, Ordering::Relaxed);
    let _ = server_thread.join();

    let _ = Command::new("taskkill")
        .args(["/T", "/F", "/PID", &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = child.kill();
    let _ = child.wait();

    let stdout = std::fs::read_to_string(&stdout_path).unwrap_or_default();
    let stderr = std::fs::read_to_string(&stderr_path).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&work_dir);
    let recorded_events = fs_events.lock().expect("fs_events lock").clone();

    assert!(
        entered_js,
        "expected click on page to enter HTML5 fullscreen in CEF, events={recorded_events:?}\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        expanded_to_monitor,
        "expected GPUI window & CEF viewport to expand to full monitor ({monitor_w}x{monitor_h}) with 0 top offset, got gpui_client={fs_client:?}, gpui_rc=({}, {}, {}, {}), cef_rc=({}, {}, {}, {}), events={recorded_events:?}\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}",
        fs_gpui_rc.left,
        fs_gpui_rc.top,
        fs_gpui_rc.right,
        fs_gpui_rc.bottom,
        fs_cef_rc.left,
        fs_cef_rc.top,
        fs_cef_rc.right,
        fs_cef_rc.bottom,
    );
    let (toast_w, toast_h) = toast_client_during_fs.unwrap_or((0, 0));
    assert!(
        (200..=1400).contains(&toast_w) && (36..=120).contains(&toast_h),
        "expected fullscreen exit toast popup HWND to size cleanly to compact card (~40px logical height), got client_size={toast_client_during_fs:?}\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        toast_has_noactivate_exstyle && toast_returns_ma_noactivate,
        "expected fullscreen toast popup HWND to carry WS_EX_NOACTIVATE ({toast_has_noactivate_exstyle}) and answer WM_MOUSEACTIVATE with MA_NOACTIVATE ({toast_returns_ma_noactivate})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        dismissed_toast_without_exiting_fs,
        "expected clicking × on fullscreen plaque to dismiss only the plaque while keeping HTML5 fullscreen active, events={recorded_events:?}\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        restored_windowed,
        "expected exiting HTML5 fullscreen to restore windowed size ({initial_win_w}x{initial_win_h}) and #chrome offset ({initial_top_offset}), events={recorded_events:?}\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        restored_on_escape,
        "expected pressing Escape after clicking fullscreen plaque to exit renderer fullscreen and restore windowed size + #chrome offset, events={recorded_events:?}\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        restored_on_toast_exit_link,
        "expected clicking inline 'Exit' link on fullscreen plaque to exit renderer fullscreen and restore windowed size + #chrome offset, events={recorded_events:?}\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        restored_on_tab_switch,
        "expected switching tabs while in HTML5 fullscreen to exit renderer fullscreen and restore windowed size, events={recorded_events:?}\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        !stdout.contains("RefCell")
            && !stderr.contains("RefCell")
            && !stderr.contains("panicked")
            && !stderr.contains("FATAL"),
        "unexpected RefCell/panic/FATAL during CEF fullscreen smoke test\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn restores_previous_tabs_on_startup_by_default_and_skips_when_disabled_in_cef() {
    let _live_guard = lock_live_smoke();
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize};
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind local session test server");
    listener
        .set_nonblocking(true)
        .expect("set listener nonblocking");
    let port = listener.local_addr().expect("local_addr").port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_for_server = stop.clone();
    let alpha_hits = Arc::new(AtomicUsize::new(0));
    let alpha_hits_srv = alpha_hits.clone();
    let alpha_icon_hits = Arc::new(AtomicUsize::new(0));
    let alpha_icon_hits_srv = alpha_icon_hits.clone();
    let beta_hits = Arc::new(AtomicUsize::new(0));
    let beta_hits_srv = beta_hits.clone();

    let server_thread = std::thread::spawn(move || {
        while !stop_for_server.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                    let mut buf = [0u8; 2048];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let path = req
                        .lines()
                        .next()
                        .and_then(|line| line.split_whitespace().nth(1))
                        .unwrap_or("/");

                    let (status, content_type, body): (&str, &str, &[u8]) = match path {
                        "/alpha" => {
                            alpha_hits_srv.fetch_add(1, Ordering::AcqRel);
                            (
                                "200 OK",
                                "text/html; charset=utf-8",
                                br#"<!doctype html><html><head><title>Session Alpha Title</title><link rel="icon" type="image/svg+xml" href="/alpha-icon.svg"></head><body>alpha</body></html>"#,
                            )
                        }
                        "/alpha-icon.svg" => {
                            alpha_icon_hits_srv.fetch_add(1, Ordering::AcqRel);
                            (
                                "200 OK",
                                "image/svg+xml",
                                br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><circle cx="8" cy="8" r="7" fill="#3b82f6"/></svg>"##,
                            )
                        }
                        "/beta" => {
                            beta_hits_srv.fetch_add(1, Ordering::AcqRel);
                            (
                                "200 OK",
                                "text/html; charset=utf-8",
                                b"<!doctype html><html><head><title>Session Beta Title</title></head><body>beta</body></html>",
                            )
                        }
                        _ => ("404 Not Found", "text/plain; charset=utf-8", b"not found"),
                    };

                    let header = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(header.as_bytes());
                    let _ = stream.write_all(body);
                    let _ = stream.flush();
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(15));
                }
                Err(_) => break,
            }
        }
    });

    let bin = env!("CARGO_BIN_EXE_vetra");
    let work_dir = unique_work_dir("restore-session");
    let profile_dir = work_dir.join("profile");

    let grace_close_or_kill =
        |child: &mut std::process::Child, hwnd: windows_sys::Win32::Foundation::HWND| -> bool {
            let pid = child.id();
            if !hwnd.is_null() {
                unsafe {
                    let _ = PostMessageW(hwnd, WM_CLOSE, 0, 0);
                }
            }
            let deadline = Instant::now() + Duration::from_secs(6);
            let mut clean = false;
            while Instant::now() < deadline {
                if child.try_wait().expect("poll exit").is_some() {
                    clean = true;
                    break;
                }
                std::thread::sleep(Duration::from_millis(80));
            }
            if !clean {
                let _ = Command::new("taskkill")
                    .args(["/T", "/F", "/PID", &pid.to_string()])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
                let _ = child.kill();
            }
            let _ = child.wait();
            clean
        };

    // --- Launch 1: default settings (`restore_previous_tabs = true`), seed custom tabs & close cleanly ---
    let stdout1_path = work_dir.join("stdout1.log");
    let stderr1_path = work_dir.join("stderr1.log");
    let mut child1 = Command::new(bin)
        .current_dir(&work_dir)
        .env("VETRA_ENGINE", "cef")
        .env("VETRA_TEST_BACKGROUND", "1")
        .env("VETRA_LOG", "debug")
        .env("VETRA_PROFILE_DIR", work_dir.join("profile"))
        .stdout(Stdio::from(File::create(&stdout1_path).expect("stdout1")))
        .stderr(Stdio::from(File::create(&stderr1_path).expect("stderr1")))
        .spawn()
        .expect("spawn launch 1");
    let pid1 = child1.id();

    let mut hwnd1 = std::ptr::null_mut();
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline {
        assert!(
            child1.try_wait().expect("poll 1").is_none(),
            "launch 1 exited early"
        );
        let log = std::fs::read_to_string(&stdout1_path).unwrap_or_default();
        if log.contains("GPUI window opened") {
            let candidate = find_live_gpui_window_hwnd(pid1);
            if !candidate.is_null() {
                hwnd1 = candidate;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    assert!(!hwnd1.is_null(), "expected GPUI HWND on launch 1");

    let initial_settings =
        std::fs::read_to_string(profile_dir.join("settings.cfg")).unwrap_or_default();
    let default_enabled = initial_settings.contains("restore_previous_tabs = true");

    std::fs::write(
        profile_dir.join("init.js"),
        format!(
            r#"
vetra.tabs.navigate("http://127.0.0.1:{port}/alpha");
vetra.tabs.open("http://127.0.0.1:{port}/beta");
vetra.tabs.open("vetra://about");
vetra.tabs.activate(1);
vetra.log("smoke-session-seeded");
"#
        ),
    )
    .expect("write seed init.js");

    let mut seeded_beta_title = false;
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        let log = std::fs::read_to_string(&stdout1_path).unwrap_or_default();
        if log.contains("smoke-session-seeded")
            && alpha_hits.load(Ordering::Acquire) >= 1
            && log.contains("Updated tab favicon")
            && read_window_title(hwnd1) == "Session Beta Title • Vetra"
        {
            seeded_beta_title = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    // Clear init.js before restarting so Launch 2 does not execute tab commands from init.js.
    std::fs::write(profile_dir.join("init.js"), "// clean startup\n").expect("reset init.js");
    std::thread::sleep(Duration::from_millis(150));
    let clean1 = grace_close_or_kill(&mut child1, hwnd1);
    let saved_session_raw =
        std::fs::read_to_string(profile_dir.join("session.cfg")).unwrap_or_default();
    let cached_alpha_favicon =
        vetra_core::FaviconCache::load_from_file(&profile_dir.join("favicons.cache"))
            .get(&format!("http://127.0.0.1:{port}/alpha"))
            .is_some();

    // --- Launch 2: verify previous active tab, lazy-unloaded background tab + cached favicon, and internal tab restore ---
    let alpha_before_2 = alpha_hits.load(Ordering::Acquire);
    let alpha_icon_before_2 = alpha_icon_hits.load(Ordering::Acquire);
    let beta_before_2 = beta_hits.load(Ordering::Acquire);

    let stdout2_path = work_dir.join("stdout2.log");
    let stderr2_path = work_dir.join("stderr2.log");
    let mut child2 = Command::new(bin)
        .current_dir(&work_dir)
        .env("VETRA_ENGINE", "cef")
        .env("VETRA_TEST_BACKGROUND", "1")
        .env("VETRA_LOG", "debug")
        .env("VETRA_PROFILE_DIR", work_dir.join("profile"))
        .stdout(Stdio::from(File::create(&stdout2_path).expect("stdout2")))
        .stderr(Stdio::from(File::create(&stderr2_path).expect("stderr2")))
        .spawn()
        .expect("spawn launch 2");
    let pid2 = child2.id();

    let mut hwnd2 = std::ptr::null_mut();
    let mut restored_active_beta = false;
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline {
        assert!(
            child2.try_wait().expect("poll 2").is_none(),
            "launch 2 exited early"
        );
        let log = std::fs::read_to_string(&stdout2_path).unwrap_or_default();
        if log.contains("GPUI window opened") {
            let candidate = find_live_gpui_window_hwnd(pid2);
            if !candidate.is_null() {
                hwnd2 = candidate;
                if beta_hits.load(Ordering::Acquire) > beta_before_2
                    && read_window_title(hwnd2) == "Session Beta Title • Vetra"
                {
                    restored_active_beta = true;
                    break;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    // Background tab 0 (/alpha) must stay unloaded (0 page or favicon network hits) until explicitly activated.
    let alpha_stayed_unloaded_on_boot = alpha_hits.load(Ordering::Acquire) == alpha_before_2
        && alpha_icon_hits.load(Ordering::Acquire) == alpha_icon_before_2;

    // Activate restored tab 0 (/alpha) and verify it loads on demand; then activate restored tab 3 (vetra://about).
    std::fs::write(
        profile_dir.join("init.js"),
        r#"
vetra.tabs.activate(0);
vetra.log("smoke-restored-tab0");
"#,
    )
    .expect("activate tab 0");

    let mut restored_tab0_alpha = false;
    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline {
        let log = std::fs::read_to_string(&stdout2_path).unwrap_or_default();
        if log.contains("smoke-restored-tab0")
            && alpha_hits.load(Ordering::Acquire) > alpha_before_2
            && read_window_title(hwnd2) == "Session Alpha Title • Vetra"
        {
            restored_tab0_alpha = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    std::fs::write(
        profile_dir.join("init.js"),
        r#"
vetra.tabs.activate(2);
vetra.log("smoke-restored-tab2");
"#,
    )
    .expect("activate tab 2");

    let mut restored_tab2_about = false;
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        let log = std::fs::read_to_string(&stdout2_path).unwrap_or_default();
        if log.contains("smoke-restored-tab2") && read_window_title(hwnd2) == "About • Vetra" {
            restored_tab2_about = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    std::fs::write(profile_dir.join("init.js"), "// clean startup\n").expect("reset init.js 2");
    let clean2 = grace_close_or_kill(&mut child2, hwnd2);

    // --- Launch 3: disable `restore_previous_tabs = false` and verify session.cfg is ignored ---
    std::fs::write(
        profile_dir.join("settings.cfg"),
        "language = en\nauto_hide_tabs = false\nrestore_previous_tabs = false\n",
    )
    .expect("write restore_previous_tabs = false");

    let alpha_before_3 = alpha_hits.load(Ordering::Acquire);
    let beta_before_3 = beta_hits.load(Ordering::Acquire);

    let stdout3_path = work_dir.join("stdout3.log");
    let stderr3_path = work_dir.join("stderr3.log");
    let mut child3 = Command::new(bin)
        .current_dir(&work_dir)
        .env("VETRA_ENGINE", "cef")
        .env("VETRA_TEST_BACKGROUND", "1")
        .env("VETRA_LOG", "debug")
        .env("VETRA_PROFILE_DIR", work_dir.join("profile"))
        .stdout(Stdio::from(File::create(&stdout3_path).expect("stdout3")))
        .stderr(Stdio::from(File::create(&stderr3_path).expect("stderr3")))
        .spawn()
        .expect("spawn launch 3");
    let pid3 = child3.id();

    let mut hwnd3 = std::ptr::null_mut();
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline {
        assert!(
            child3.try_wait().expect("poll 3").is_none(),
            "launch 3 exited early"
        );
        let log = std::fs::read_to_string(&stdout3_path).unwrap_or_default();
        if log.contains("GPUI window opened") {
            let candidate = find_live_gpui_window_hwnd(pid3);
            if !candidate.is_null() {
                hwnd3 = candidate;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    // Try activating index 2 (which existed only in the 3-tab saved session).
    std::fs::write(
        profile_dir.join("init.js"),
        r#"
vetra.tabs.activate(2);
vetra.log("smoke-disabled-restore-checked");
"#,
    )
    .expect("probe index 3");

    let mut disabled_probe_ran = false;
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        let log = std::fs::read_to_string(&stdout3_path).unwrap_or_default();
        if log.contains("smoke-disabled-restore-checked") {
            disabled_probe_ran = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    std::thread::sleep(Duration::from_millis(200));
    let title3 = if hwnd3.is_null() {
        String::new()
    } else {
        read_window_title(hwnd3)
    };
    let no_saved_hits_on_launch3 = alpha_hits.load(Ordering::Acquire) == alpha_before_3
        && beta_hits.load(Ordering::Acquire) == beta_before_3;
    let clean3 = grace_close_or_kill(&mut child3, hwnd3);

    stop.store(true, Ordering::Release);
    let _ = server_thread.join();

    let stdout1 = std::fs::read_to_string(&stdout1_path).unwrap_or_default();
    let stderr1 = std::fs::read_to_string(&stderr1_path).unwrap_or_default();
    let stdout2 = std::fs::read_to_string(&stdout2_path).unwrap_or_default();
    let stderr2 = std::fs::read_to_string(&stderr2_path).unwrap_or_default();
    let stdout3 = std::fs::read_to_string(&stdout3_path).unwrap_or_default();
    let stderr3 = std::fs::read_to_string(&stderr3_path).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&work_dir);

    assert!(
        default_enabled,
        "expected default settings.cfg to contain 'restore_previous_tabs = true', got:\n{initial_settings}"
    );
    assert!(
        seeded_beta_title && clean1,
        "launch 1 failed to seed session or close cleanly (seeded={seeded_beta_title}, clean1={clean1})\nSESSION:\n{saved_session_raw}\nSTDOUT1:\n{stdout1}\nSTDERR1:\n{stderr1}"
    );
    assert!(
        saved_session_raw.contains("active_index = 1")
            && saved_session_raw.contains("/alpha")
            && saved_session_raw.contains("/beta")
            && saved_session_raw.contains("vetra://about"),
        "expected session.cfg to persist all tabs and active_index = 1, got:\n{saved_session_raw}"
    );
    assert!(
        cached_alpha_favicon,
        "expected Launch 1 to persist /alpha favicon into profile/favicons.cache\nSTDOUT1:\n{stdout1}\nSTDERR1:\n{stderr1}"
    );
    assert!(
        restored_active_beta
            && alpha_stayed_unloaded_on_boot
            && restored_tab0_alpha
            && restored_tab2_about
            && clean2,
        "launch 2 restore checks failed (active_beta={restored_active_beta}, alpha_lazy={alpha_stayed_unloaded_on_boot}, tab0={restored_tab0_alpha}, tab2_about={restored_tab2_about}, clean2={clean2})\nSTDOUT2:\n{stdout2}\nSTDERR2:\n{stderr2}"
    );
    assert!(
        disabled_probe_ran
            && no_saved_hits_on_launch3
            && title3 != "About • Vetra"
            && title3 != "Session Alpha Title • Vetra"
            && title3 != "Session Beta Title • Vetra"
            && clean3,
        "launch 3 with restore_previous_tabs=false should ignore saved session (probe={disabled_probe_ran}, no_hits={no_saved_hits_on_launch3}, title3={title3:?}, clean3={clean3})\nSTDOUT3:\n{stdout3}\nSTDERR3:\n{stderr3}"
    );
    for (idx, (out, err)) in [
        (&stdout1, &stderr1),
        (&stdout2, &stderr2),
        (&stdout3, &stderr3),
    ]
    .into_iter()
    .enumerate()
    {
        assert!(
            !out.contains("RefCell")
                && !err.contains("RefCell")
                && !err.contains("panicked")
                && !err.contains("FATAL"),
            "unexpected RefCell/panic/FATAL on launch #{}\nSTDOUT:\n{out}\nSTDERR:\n{err}",
            idx + 1
        );
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn supports_proprietary_media_codecs_for_twitch_playback_in_cef() {
    let _live_guard = lock_live_smoke();
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};

    const CODEC_PROBE_HTML: &[u8] = br#"<!doctype html>
<html><head><title>Codec Probe</title></head><body>
<video id="v" muted playsinline></video>
<script>
(async () => {
  const result = {
    mse_h264_main_aac: MediaSource.isTypeSupported('video/mp4; codecs="avc1.4D401F, mp4a.40.2"'),
    mse_h264_high_aac: MediaSource.isTypeSupported('video/mp4; codecs="avc1.64002A, mp4a.40.2"'),
    mse_av1_aac: MediaSource.isTypeSupported('video/mp4; codecs="av01.0.08M.08, mp4a.40.2"'),
    mse_aac: MediaSource.isTypeSupported('audio/mp4; codecs="mp4a.40.2"'),
    mse_hevc_aac: MediaSource.isTypeSupported('video/mp4; codecs="hvc1.1.6.L123.B0, mp4a.40.2"'),
    video_h264_aac: document.getElementById('v').canPlayType('video/mp4; codecs="avc1.42E01E, mp4a.40.2"') || 'none',
    source_buffer_ok: false,
    aac_decode_ok: false,
  };
  try {
    const ms = new MediaSource();
    const video = document.getElementById('v');
    const opened = new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error('sourceopen timeout')), 2000);
      ms.addEventListener('sourceopen', () => {
        clearTimeout(timer);
        resolve();
      }, { once: true });
    });
    video.src = URL.createObjectURL(ms);
    await opened;
    ms.addSourceBuffer('video/mp4; codecs="avc1.4D401F, mp4a.40.2"');
    result.source_buffer_ok = true;
  } catch (_err) {
    result.source_buffer_ok = false;
  }
  try {
    let decodedFrames = 0;
    const decoder = new AudioDecoder({
      output: (audioData) => {
        decodedFrames += audioData.numberOfFrames;
        audioData.close();
      },
      error: () => {},
    });
    decoder.configure({
      codec: 'mp4a.40.2',
      sampleRate: 48000,
      numberOfChannels: 2,
      description: new Uint8Array([0x11, 0x90]),
    });
    const silentAac = new Uint8Array([0x21, 0x10, 0x04, 0x60, 0x8c, 0x1c]);
    for (let i = 0; i < 3; i++) {
      decoder.decode(new EncodedAudioChunk({
        type: 'key',
        timestamp: i * 21333,
        duration: 21333,
        data: silentAac,
      }));
    }
    await decoder.flush();
    decoder.close();
    result.aac_decode_ok = decodedFrames > 0;
  } catch (_err) {
    result.aac_decode_ok = false;
  }
  await fetch('/report?' + new URLSearchParams(result).toString());
})();
</script>
</body></html>"#;

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind local codec probe server");
    listener
        .set_nonblocking(true)
        .expect("set listener nonblocking");
    let port = listener.local_addr().expect("local_addr").port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_for_server = stop.clone();
    let captured_query: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let captured_for_server = captured_query.clone();

    let server_thread = std::thread::spawn(move || {
        while !stop_for_server.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                    let mut buf = [0u8; 2048];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let target = req
                        .lines()
                        .next()
                        .and_then(|line| line.split_whitespace().nth(1))
                        .unwrap_or("/");

                    let (status, content_type, body): (&str, &str, &[u8]) = if let Some(query) =
                        target.strip_prefix("/report?")
                    {
                        *captured_for_server.lock().expect("query lock") = Some(query.to_string());
                        ("200 OK", "text/plain", b"ok")
                    } else if target == "/codecs" {
                        ("200 OK", "text/html; charset=utf-8", CODEC_PROBE_HTML)
                    } else {
                        ("404 Not Found", "text/plain", b"not found")
                    };

                    let header = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(header.as_bytes());
                    let _ = stream.write_all(body);
                    let _ = stream.flush();
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(15));
                }
                Err(_) => break,
            }
        }
    });

    let bin = env!("CARGO_BIN_EXE_vetra");
    let work_dir = unique_work_dir("codecs");
    let profile_dir = work_dir.join("profile");
    std::fs::create_dir_all(&profile_dir).expect("create temp profile dir");

    let stdout_path = work_dir.join("stdout.log");
    let stderr_path = work_dir.join("stderr.log");
    let stdout_file = File::create(&stdout_path).expect("create stdout.log");
    let stderr_file = File::create(&stderr_path).expect("create stderr.log");

    let mut child = Command::new(bin)
        .current_dir(&work_dir)
        .env("VETRA_ENGINE", "cef")
        .env("VETRA_TEST_BACKGROUND", "1")
        .env("VETRA_LOG", "debug")
        .env("VETRA_PROFILE_DIR", work_dir.join("profile"))
        .stdout(Stdio::from(stdout_file))
        .stderr(Stdio::from(stderr_file))
        .spawn()
        .expect("spawn vetra binary");
    let pid = child.id();

    let ready_deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < ready_deadline {
        assert!(
            child.try_wait().expect("poll child").is_none(),
            "vetra exited prematurely before GPUI window opened"
        );
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("GPUI window opened") {
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    std::thread::sleep(Duration::from_millis(400));

    let probe_url = format!("http://127.0.0.1:{port}/codecs");
    std::fs::write(
        profile_dir.join("init.js"),
        format!("vetra.tabs.navigate(\"{probe_url}\");\n"),
    )
    .expect("write codec probe init.js");

    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if child.try_wait().expect("poll child").is_some() {
            break;
        }
        if captured_query.lock().expect("query lock").is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }

    stop.store(true, Ordering::Relaxed);
    let _ = server_thread.join();

    let _ = Command::new("taskkill")
        .args(["/T", "/F", "/PID", &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = child.kill();
    let _ = child.wait();

    let stdout = std::fs::read_to_string(&stdout_path).unwrap_or_default();
    let stderr = std::fs::read_to_string(&stderr_path).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&work_dir);

    let report = captured_query
        .lock()
        .expect("query lock")
        .clone()
        .unwrap_or_else(|| {
            panic!(
                "timed out waiting for CEF codec report from {probe_url}\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
            )
        });

    for expected in [
        "mse_h264_main_aac=true",
        "mse_h264_high_aac=true",
        "mse_av1_aac=true",
        "mse_aac=true",
        "video_h264_aac=probably",
        "source_buffer_ok=true",
        "aac_decode_ok=true",
    ] {
        assert!(
            report.split('&').any(|kv| kv == expected),
            "expected CEF proprietary codec capability `{expected}` for Twitch playback, got `{report}`\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
        );
    }

    assert!(
        !stdout.contains("RefCell")
            && !stderr.contains("RefCell")
            && !stderr.contains("panicked")
            && !stderr.contains("FATAL"),
        "unexpected RefCell/panic/FATAL during CEF codec smoke test\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
}

#[cfg(target_os = "windows")]
#[test]
fn persists_and_restores_window_position_size_and_maximized_state_on_close() {
    let _live_guard = lock_live_smoke();
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetClientRect, GetWindowLongPtrW, GetWindowPlacement, GetWindowRect,
        HWND_BOTTOM, PostMessageW, SW_HIDE, SW_SHOWMAXIMIZED, SWP_FRAMECHANGED, SWP_HIDEWINDOW,
        SWP_NOACTIVATE, SetWindowLongPtrW, SetWindowPos, WINDOWPLACEMENT, WM_CLOSE, WS_MAXIMIZE,
    };

    let bin = env!("CARGO_BIN_EXE_vetra");
    let work_dir = unique_work_dir("window-placement");
    let profile_dir = work_dir.join("profile");

    let grace_close_or_kill = |child: &mut std::process::Child, hwnd: HWND| -> bool {
        let pid = child.id();
        if !hwnd.is_null() {
            unsafe {
                let _ = PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
        }
        let deadline = Instant::now() + Duration::from_secs(6);
        let mut clean = false;
        while Instant::now() < deadline {
            if child.try_wait().expect("poll exit").is_some() {
                clean = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        if !clean {
            let _ = Command::new("taskkill")
                .args(["/T", "/F", "/PID", &pid.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            let _ = child.kill();
        }
        let _ = child.wait();
        clean
    };

    let wait_for_opened_hwnd = |child: &mut std::process::Child, stdout_path: &PathBuf| -> HWND {
        let pid = child.id();
        let deadline = Instant::now() + Duration::from_secs(12);
        while Instant::now() < deadline {
            assert!(
                child.try_wait().expect("poll child").is_none(),
                "vetra exited early while waiting for GPUI window"
            );
            let log = std::fs::read_to_string(stdout_path).unwrap_or_default();
            if log.contains("GPUI window opened") {
                let candidate = find_live_gpui_window_hwnd(pid);
                if !candidate.is_null() {
                    return candidate;
                }
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        panic!("timed out waiting for GPUI window to open");
    };

    let read_normal_frame_insets = |hwnd: HWND| -> (i32, i32, i32, i32) {
        unsafe {
            let mut win_rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            let mut client_rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            let _ = GetWindowRect(hwnd, &mut win_rc);
            let _ = GetClientRect(hwnd, &mut client_rc);
            let border_w =
                ((win_rc.right - win_rc.left) - (client_rc.right - client_rc.left)).max(0);
            let border_h =
                ((win_rc.bottom - win_rc.top) - (client_rc.bottom - client_rc.top)).max(0);
            let left_off = border_w / 2;
            let top_off = border_h / 2;
            let right_off = border_w - left_off;
            let bottom_off = border_h - top_off;
            (left_off, top_off, right_off, bottom_off)
        }
    };

    let read_normal_client_rect =
        |hwnd: HWND, frame_insets: (i32, i32, i32, i32)| -> ((i32, i32, i32, i32), u32) {
            unsafe {
                let (left_off, top_off, right_off, bottom_off) = frame_insets;
                let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
                wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
                let _ = GetWindowPlacement(hwnd, &mut wp);
                let nr = wp.rcNormalPosition;
                (
                    (
                        nr.left + left_off,
                        nr.top + top_off,
                        nr.right - right_off,
                        nr.bottom - bottom_off,
                    ),
                    wp.showCmd,
                )
            }
        };

    // --- Launch 1: move & resize window, then close via WM_CLOSE ---
    let stdout1_path = work_dir.join("stdout1.log");
    let stderr1_path = work_dir.join("stderr1.log");
    let mut child1 = Command::new(bin)
        .current_dir(&work_dir)
        .env("VETRA_ENGINE", "stub")
        .env("VETRA_TEST_BACKGROUND", "1")
        .env("VETRA_LOG", "debug")
        .env("VETRA_PROFILE_DIR", work_dir.join("profile"))
        .env("VETRA_TEST_PERSIST_WINDOW", "1")
        .stdout(Stdio::from(File::create(&stdout1_path).expect("stdout1")))
        .stderr(Stdio::from(File::create(&stderr1_path).expect("stderr1")))
        .spawn()
        .expect("spawn launch 1");
    let hwnd1 = wait_for_opened_hwnd(&mut child1, &stdout1_path);
    std::thread::sleep(Duration::from_millis(120));

    // Move & resize to a distinct outer rect while keeping window hidden (`SWP_HIDEWINDOW | SWP_NOACTIVATE`).
    let target_outer_x = 180;
    let target_outer_y = 140;
    let target_outer_w = 1040;
    let target_outer_h = 700;
    unsafe {
        let _ = SetWindowPos(
            hwnd1,
            HWND_BOTTOM,
            target_outer_x,
            target_outer_y,
            target_outer_w,
            target_outer_h,
            SWP_NOACTIVATE | SWP_HIDEWINDOW,
        );
    }
    std::thread::sleep(Duration::from_millis(120));
    let normal_insets_1 = read_normal_frame_insets(hwnd1);
    let (expected_client_1, _) = read_normal_client_rect(hwnd1, normal_insets_1);
    let expected_w_1 = expected_client_1.2 - expected_client_1.0;
    let expected_h_1 = expected_client_1.3 - expected_client_1.1;

    let clean1 = grace_close_or_kill(&mut child1, hwnd1);
    let session1_raw = std::fs::read_to_string(profile_dir.join("session.cfg")).unwrap_or_default();

    // --- Launch 2: verify restored bounds match Launch 1, then maximize and close ---
    let stdout2_path = work_dir.join("stdout2.log");
    let stderr2_path = work_dir.join("stderr2.log");
    let mut child2 = Command::new(bin)
        .current_dir(&work_dir)
        .env("VETRA_ENGINE", "stub")
        .env("VETRA_TEST_BACKGROUND", "1")
        .env("VETRA_LOG", "debug")
        .env("VETRA_PROFILE_DIR", work_dir.join("profile"))
        .env("VETRA_TEST_PERSIST_WINDOW", "1")
        .stdout(Stdio::from(File::create(&stdout2_path).expect("stdout2")))
        .stderr(Stdio::from(File::create(&stderr2_path).expect("stderr2")))
        .spawn()
        .expect("spawn launch 2");
    let hwnd2 = wait_for_opened_hwnd(&mut child2, &stdout2_path);
    std::thread::sleep(Duration::from_millis(120));

    let (restored_client_2, _) = read_normal_client_rect(hwnd2, read_normal_frame_insets(hwnd2));
    let restored_w_2 = restored_client_2.2 - restored_client_2.0;
    let restored_h_2 = restored_client_2.3 - restored_client_2.1;

    // Mark window maximized while staying hidden, then close immediately.
    unsafe {
        let style = GetWindowLongPtrW(hwnd2, GWL_STYLE);
        let _ = SetWindowLongPtrW(hwnd2, GWL_STYLE, style | (WS_MAXIMIZE as isize));
        let _ = SetWindowPos(
            hwnd2,
            HWND_BOTTOM,
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE
                | SWP_FRAMECHANGED
                | SWP_HIDEWINDOW
                | windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOMOVE
                | windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOSIZE,
        );
    }
    let clean2 = grace_close_or_kill(&mut child2, hwnd2);
    let session2_raw = std::fs::read_to_string(profile_dir.join("session.cfg")).unwrap_or_default();

    // --- Launch 3: disable `restore_previous_tabs = false` and verify window bounds + maximized state STILL restore ---
    std::fs::write(
        profile_dir.join("settings.cfg"),
        "language = en\nanimations = true\nauto_hide_tabs = false\nrestore_previous_tabs = false\n",
    )
    .expect("write restore_previous_tabs = false");

    let stdout3_path = work_dir.join("stdout3.log");
    let stderr3_path = work_dir.join("stderr3.log");
    let mut child3 = Command::new(bin)
        .current_dir(&work_dir)
        .env("VETRA_ENGINE", "stub")
        .env("VETRA_TEST_BACKGROUND", "1")
        .env("VETRA_LOG", "debug")
        .env("VETRA_PROFILE_DIR", work_dir.join("profile"))
        .env("VETRA_TEST_PERSIST_WINDOW", "1")
        .stdout(Stdio::from(File::create(&stdout3_path).expect("stdout3")))
        .stderr(Stdio::from(File::create(&stderr3_path).expect("stderr3")))
        .spawn()
        .expect("spawn launch 3");
    let hwnd3 = wait_for_opened_hwnd(&mut child3, &stdout3_path);
    std::thread::sleep(Duration::from_millis(120));

    // Reuse Launch 1's windowed frame insets: maximized frameless windows include an extra
    // top resize-frame adjustment in `WM_NCCALCSIZE` that does not apply to `rcNormalPosition`.
    let (restored_client_3, show_cmd_3) = read_normal_client_rect(hwnd3, normal_insets_1);
    let restored_w_3 = restored_client_3.2 - restored_client_3.0;
    let restored_h_3 = restored_client_3.3 - restored_client_3.1;
    let style_3 = unsafe { GetWindowLongPtrW(hwnd3, GWL_STYLE) };
    let is_maximized_3 =
        (style_3 & (WS_MAXIMIZE as isize)) != 0 || show_cmd_3 == SW_SHOWMAXIMIZED as u32;
    let _ = SW_HIDE;
    let clean3 = grace_close_or_kill(&mut child3, hwnd3);

    let stdout1 = std::fs::read_to_string(&stdout1_path).unwrap_or_default();
    let stderr1 = std::fs::read_to_string(&stderr1_path).unwrap_or_default();
    let stdout2 = std::fs::read_to_string(&stdout2_path).unwrap_or_default();
    let stderr2 = std::fs::read_to_string(&stderr2_path).unwrap_or_default();
    let stdout3 = std::fs::read_to_string(&stdout3_path).unwrap_or_default();
    let stderr3 = std::fs::read_to_string(&stderr3_path).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&work_dir);

    assert!(
        clean1 && clean2 && clean3,
        "expected clean close across all 3 launches ({clean1}, {clean2}, {clean3})\nSTDOUT1:\n{stdout1}\nSTDERR1:\n{stderr1}\nSTDOUT2:\n{stdout2}\nSTDERR2:\n{stderr2}\nSTDOUT3:\n{stdout3}\nSTDERR3:\n{stderr3}"
    );
    assert!(
        session1_raw.contains("window_width =")
            && session1_raw.contains("window_maximized = false"),
        "expected session.cfg after launch 1 close to contain saved window geometry, got:\n{session1_raw}"
    );
    assert!(
        (restored_client_2.0 - expected_client_1.0).abs() <= 2
            && (restored_client_2.1 - expected_client_1.1).abs() <= 2
            && (restored_w_2 - expected_w_1).abs() <= 2
            && (restored_h_2 - expected_h_1).abs() <= 2,
        "expected launch 2 to restore saved client rect {expected_client_1:?} ({expected_w_1}x{expected_h_1}), got {restored_client_2:?} ({restored_w_2}x{restored_h_2})\nSESSION1:\n{session1_raw}"
    );
    assert!(
        session2_raw.contains("window_maximized = true"),
        "expected session.cfg after launch 2 close to record window_maximized = true, got:\n{session2_raw}"
    );
    assert!(
        is_maximized_3
            && (restored_w_3 - expected_w_1).abs() <= 2
            && (restored_h_3 - expected_h_1).abs() <= 2,
        "expected launch 3 (with restore_previous_tabs=false) to still restore maximized state ({is_maximized_3}) and pre-maximize size ({restored_w_3}x{restored_h_3} vs {expected_w_1}x{expected_h_1})\nSESSION2:\n{session2_raw}"
    );
}

#[test]
#[cfg(all(target_os = "windows", feature = "cef"))]
fn cef_scrollbars_use_permanent_fluent_scrollbar_by_default() {
    let _live_guard = lock_live_smoke();
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};

    const SCROLLBAR_PROBE_HTML: &[u8] = br#"<!doctype html>
<html><head><title>Scrollbar Probe</title>
<style>html, body { margin: 0; padding: 0; height: 3200px; overflow-y: scroll; }</style>
</head><body>
<div style="height: 3200px;">Tall content</div>
<script>
window.addEventListener('load', () => {
  requestAnimationFrame(() => {
    const gutter = window.innerWidth - document.documentElement.clientWidth;
    fetch('/report?gutter=' + encodeURIComponent(String(gutter)));
  });
});
</script>
</body></html>"#;

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind local scrollbar probe server");
    listener
        .set_nonblocking(true)
        .expect("set listener nonblocking");
    let port = listener.local_addr().expect("local_addr").port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_for_server = stop.clone();
    let captured_query: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let captured_for_server = captured_query.clone();

    let server_thread = std::thread::spawn(move || {
        while !stop_for_server.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                    let mut buf = [0u8; 2048];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let target = req
                        .lines()
                        .next()
                        .and_then(|line| line.split_whitespace().nth(1))
                        .unwrap_or("/");

                    let (status, content_type, body): (&str, &str, &[u8]) = if let Some(query) =
                        target.strip_prefix("/report?")
                    {
                        *captured_for_server.lock().expect("query lock") = Some(query.to_string());
                        ("200 OK", "text/plain", b"ok")
                    } else if target == "/scrollbar" {
                        ("200 OK", "text/html; charset=utf-8", SCROLLBAR_PROBE_HTML)
                    } else {
                        ("404 Not Found", "text/plain", b"not found")
                    };

                    let header = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(header.as_bytes());
                    let _ = stream.write_all(body);
                    let _ = stream.flush();
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(15));
                }
                Err(_) => break,
            }
        }
    });

    let bin = env!("CARGO_BIN_EXE_vetra");
    let work_dir = unique_work_dir("cef-scrollbar");
    let profile_dir = work_dir.join("profile");
    std::fs::create_dir_all(&profile_dir).expect("create temp profile dir");

    let stdout_path = work_dir.join("stdout.log");
    let stderr_path = work_dir.join("stderr.log");
    let mut child = Command::new(bin)
        .current_dir(&work_dir)
        .env("VETRA_ENGINE", "cef")
        .env("VETRA_TEST_BACKGROUND", "1")
        .env("VETRA_LOG", "debug")
        .env("VETRA_PROFILE_DIR", work_dir.join("profile"))
        .stdout(Stdio::from(File::create(&stdout_path).expect("stdout.log")))
        .stderr(Stdio::from(File::create(&stderr_path).expect("stderr.log")))
        .spawn()
        .expect("spawn vetra binary");

    let ready_deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < ready_deadline {
        assert!(
            child.try_wait().expect("poll child").is_none(),
            "vetra exited prematurely before GPUI window opened"
        );
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("GPUI window opened") {
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    std::thread::sleep(Duration::from_millis(350));

    let probe_url = format!("http://127.0.0.1:{port}/scrollbar");
    std::fs::write(
        profile_dir.join("init.js"),
        format!("vetra.tabs.navigate(\"{probe_url}\");\n"),
    )
    .expect("write scrollbar probe init.js");

    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if child.try_wait().expect("poll child").is_some() {
            break;
        }
        if captured_query.lock().expect("query lock").is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }

    stop.store(true, Ordering::Relaxed);
    let _ = server_thread.join();

    let pid = child.id();
    let hwnd = find_live_gpui_window_hwnd(pid);
    // Also exercise `vetra://credits` smooth wheel + keyboard scrolling + overlay fade timer on the
    // live GPUI window before closing so any RefCell or animation-frame regression fails here.
    std::fs::write(
        profile_dir.join("init.js"),
        "vetra.tabs.navigate(\"vetra://credits\");\n",
    )
    .expect("navigate to vetra://credits");
    std::thread::sleep(Duration::from_millis(250));
    if !hwnd.is_null() {
        const WM_MOUSEWHEEL_MSG: u32 = 0x020A;
        const WM_KEYDOWN_MSG: u32 = 0x0100;
        const WM_KEYUP_MSG: u32 = 0x0101;
        const VK_NEXT_KEY: usize = 0x22;
        const VK_END_KEY: usize = 0x23;
        const VK_HOME_KEY: usize = 0x24;
        // Two wheel notches down (`-120` each in high word) at client `(300, 300)`, then PageDown/End/Home.
        let wheel_down_wparam = ((-120i16 as u16 as usize) << 16) & 0xFFFF_0000;
        let wheel_lparam: isize = (300 << 16) | 300;
        unsafe {
            let _ = windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                hwnd,
                WM_MOUSEWHEEL_MSG,
                wheel_down_wparam,
                wheel_lparam,
            );
            let _ = windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                hwnd,
                WM_MOUSEWHEEL_MSG,
                wheel_down_wparam,
                wheel_lparam,
            );
            for vk in [VK_NEXT_KEY, VK_END_KEY, VK_HOME_KEY] {
                let _ = windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                    hwnd,
                    WM_KEYDOWN_MSG,
                    vk,
                    0,
                );
                let _ = windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                    hwnd,
                    WM_KEYUP_MSG,
                    vk,
                    0,
                );
            }
        }
        // Wait past the 750ms overlay fade delay to exercise timer wakeup + fade-out completion.
        std::thread::sleep(Duration::from_millis(920));
    }

    if !hwnd.is_null() {
        unsafe {
            let _ = windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                hwnd,
                windows_sys::Win32::UI::WindowsAndMessaging::WM_CLOSE,
                0,
                0,
            );
        }
    }
    let close_deadline = Instant::now() + Duration::from_secs(6);
    let mut clean = false;
    while Instant::now() < close_deadline {
        if child.try_wait().expect("poll exit").is_some() {
            clean = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    if !clean {
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = child.kill();
    }
    let _ = child.wait();
    let stdout = std::fs::read_to_string(&stdout_path).unwrap_or_default();
    let stderr = std::fs::read_to_string(&stderr_path).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&work_dir);

    assert!(
        clean,
        "expected clean close after scrollbar probe\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    let query = captured_query
        .lock()
        .expect("query lock")
        .clone()
        .unwrap_or_else(|| {
            panic!("scrollbar probe did not report back\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}")
        });
    let gutter_px: i32 = query
        .strip_prefix("gutter=")
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| panic!("unexpected scrollbar probe query: {query:?}"));

    assert!(
        gutter_px >= 12,
        "expected permanent Fluent scrollbar gutter (~15px) by default on websites, got {gutter_px}px"
    );
}

#[test]
fn tab_bar_shrinks_scrolls_and_renders_width_sliders_with_many_tabs() {
    let _live_guard = lock_live_smoke();
    let bin = env!("CARGO_BIN_EXE_vetra");
    let work_dir = unique_work_dir("tab-overflow");
    let profile_dir = work_dir.join("profile");
    std::fs::create_dir_all(&profile_dir).expect("create temp profile dir");

    let stdout_path = work_dir.join("stdout.log");
    let stderr_path = work_dir.join("stderr.log");
    let stdout_file = File::create(&stdout_path).expect("create stdout.log");
    let stderr_file = File::create(&stderr_path).expect("create stderr.log");

    let mut child = Command::new(bin)
        .current_dir(&work_dir)
        .env("VETRA_ENGINE", "stub")
        .env("VETRA_TEST_BACKGROUND", "1")
        .env("VETRA_LOG", "debug")
        .env("VETRA_PROFILE_DIR", work_dir.join("profile"))
        .stdout(Stdio::from(stdout_file))
        .stderr(Stdio::from(stderr_file))
        .spawn()
        .expect("spawn vetra binary");
    let pid = child.id();

    struct CleanupGuard {
        pid: u32,
        work_dir: PathBuf,
    }
    impl Drop for CleanupGuard {
        fn drop(&mut self) {
            #[cfg(target_os = "windows")]
            {
                let _ = Command::new("taskkill")
                    .args(["/T", "/F", "/PID", &self.pid.to_string()])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
            let _ = std::fs::remove_dir_all(&self.work_dir);
        }
    }
    let _cleanup = CleanupGuard {
        pid,
        work_dir: work_dir.clone(),
    };

    // Freshly relinked 80+ MB debug `vetra.exe` can spend ~10.5s in cold Windows Defender PE scan
    // before `main()` starts (~0.4s after `main()` to open the GPUI window).
    let ready_deadline = Instant::now() + Duration::from_secs(20);
    let mut opened = false;
    while Instant::now() < ready_deadline {
        assert!(
            child.try_wait().expect("poll child").is_none(),
            "vetra exited prematurely before GPUI window opened"
        );
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("GPUI window opened") {
            opened = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(opened, "expected GPUI window to open");

    let seeded_settings = std::fs::read_to_string(profile_dir.join("settings.cfg"))
        .expect("read seeded settings.cfg");
    assert!(
        seeded_settings.contains("tab_min_width = 80")
            && seeded_settings.contains("tab_max_width = 240"),
        "expected seeded settings.cfg to contain default tab min/max widths, got:\n{seeded_settings}"
    );

    // Open 24 tabs + `vetra://settings`, jump to tab 0, jump back to settings, and close a tab
    // to exercise shrinking, overflow scroll buttons, auto-reveal scroll, and settings sliders.
    std::fs::write(
        profile_dir.join("init.js"),
        r#"
for (let i = 0; i < 22; i++) {
    vetra.tabs.open("https://example.com/page-" + i);
}
vetra.tabs.open("vetra://settings");
vetra.tabs.activate(0);
vetra.tabs.activate(23);
vetra.log("smoke-overflow-tabs-ready");
"#,
    )
    .expect("write overflow init.js");

    let script_deadline = Instant::now() + Duration::from_secs(5);
    let mut script_ok = false;
    while Instant::now() < script_deadline {
        assert!(
            child.try_wait().expect("poll child").is_none(),
            "vetra crashed while opening overflowing tabs"
        );
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("smoke-overflow-tabs-ready") {
            script_ok = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(script_ok, "expected init.js overflow burst to complete");

    // Hot-reload `settings.cfg` into `tab_min_width = auto`..160px mode and widen `.tab` padding in
    // `theme.css` while 24 tabs and `vetra://settings` are mounted to verify live adaptive floor
    // clamping + `Авто` slider readout without panics or borrow conflicts.
    std::fs::write(
        profile_dir.join("settings.cfg"),
        "language = ru\nanimations = true\nauto_hide_tabs = false\nrestore_previous_tabs = true\ntab_min_width = auto\ntab_max_width = 160\n",
    )
    .expect("write compact settings.cfg");
    let seeded_theme =
        std::fs::read_to_string(profile_dir.join("theme.css")).expect("read seeded theme.css");
    assert!(
        seeded_theme.starts_with("/* Vetra user theme overrides"),
        "expected overrides-only user theme template on startup"
    );
    std::fs::write(
        profile_dir.join("theme.css"),
        ".tab {\n    padding: 5px 16px 5px 16px;\n    gap: 8px;\n}\n",
    )
    .expect("write widened theme.css override");

    let reload_deadline = Instant::now() + Duration::from_secs(4);
    let mut reloaded = false;
    while Instant::now() < reload_deadline {
        assert!(
            child.try_wait().expect("poll child").is_none(),
            "vetra crashed on compact tab width hot-reload"
        );
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("Hot-reloaded settings.cfg") {
            reloaded = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    std::thread::sleep(Duration::from_millis(250));
    assert!(
        child.try_wait().expect("poll child").is_none(),
        "vetra exited unexpectedly after compact tab width settle"
    );

    // Close 19 tabs so the strip exits overflow and animates scroll buttons smoothly back to 0px.
    std::fs::write(
        profile_dir.join("init.js"),
        r#"
for (let i = 0; i < 19; i++) {
    vetra.tabs.closeActive();
}
vetra.log("smoke-overflow-collapsed-back");
"#,
    )
    .expect("write collapse init.js");

    let collapse_deadline = Instant::now() + Duration::from_secs(4);
    let mut collapsed_back = false;
    while Instant::now() < collapse_deadline {
        assert!(
            child.try_wait().expect("poll child").is_none(),
            "vetra crashed while collapsing overflow scroll buttons"
        );
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("smoke-overflow-collapsed-back") {
            collapsed_back = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    std::thread::sleep(Duration::from_millis(240));
    assert!(
        child.try_wait().expect("poll child").is_none(),
        "vetra exited unexpectedly after scroll-button exit animation"
    );

    #[cfg(target_os = "windows")]
    {
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();

    let stdout = std::fs::read_to_string(&stdout_path).unwrap_or_default();
    let stderr = std::fs::read_to_string(&stderr_path).unwrap_or_default();

    assert!(
        reloaded && collapsed_back,
        "expected settings.cfg hot-reload and overflow exit\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        !stdout.contains("RefCell") && !stderr.contains("panicked") && !stderr.contains("FATAL"),
        "unexpected panic or RefCell error\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn switches_live_cef_tabs_with_overlapped_z_order_and_unclipped_host() {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GW_CHILD, GW_HWNDNEXT, GWL_STYLE, GetClassNameW, GetWindow, GetWindowLongPtrW,
        PostMessageW, WM_CLOSE, WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_VISIBLE,
    };

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct DirectCefChild {
        hwnd: usize,
        self_visible: bool,
        clips_siblings: bool,
    }

    fn snapshot_direct_cef_children(parent_hwnd: HWND) -> Vec<DirectCefChild> {
        let mut out = Vec::new();
        let mut cur = unsafe { GetWindow(parent_hwnd, GW_CHILD) };
        while !cur.is_null() {
            let mut buf = [0u16; 64];
            let len = unsafe { GetClassNameW(cur, buf.as_mut_ptr(), buf.len() as i32) };
            if len > 0 {
                let class_name = String::from_utf16_lossy(&buf[..len as usize]);
                if class_name == "CefBrowserWindow" || class_name == "Chrome_WidgetWin_0" {
                    let style = unsafe { GetWindowLongPtrW(cur, GWL_STYLE) };
                    out.push(DirectCefChild {
                        hwnd: cur as usize,
                        self_visible: (style & (WS_VISIBLE as isize)) != 0,
                        clips_siblings: (style & (WS_CLIPSIBLINGS as isize)) != 0,
                    });
                }
            }
            cur = unsafe { GetWindow(cur, GW_HWNDNEXT) };
        }
        out
    }

    let _live_guard = lock_live_smoke();
    let bin = env!("CARGO_BIN_EXE_vetra");
    let work_dir = unique_work_dir("tab-switch-flicker");
    let profile_dir = work_dir.join("profile");
    std::fs::create_dir_all(&profile_dir).expect("create temp profile dir");
    std::fs::write(
        profile_dir.join("session.cfg"),
        "active_index = 0\ntab = 0\tabout:blank\tBlank\n",
    )
    .expect("seed initial web tab");

    let stdout_path = work_dir.join("stdout.log");
    let stderr_path = work_dir.join("stderr.log");
    let stdout_file = File::create(&stdout_path).expect("create stdout.log");
    let stderr_file = File::create(&stderr_path).expect("create stderr.log");

    let mut child = Command::new(bin)
        .current_dir(&work_dir)
        .env("VETRA_ENGINE", "cef")
        .env("VETRA_TEST_BACKGROUND", "1")
        .env("VETRA_LOG", "debug")
        .env("VETRA_PROFILE_DIR", &profile_dir)
        .stdout(Stdio::from(stdout_file))
        .stderr(Stdio::from(stderr_file))
        .spawn()
        .expect("spawn vetra binary");
    let pid = child.id();

    let mut gpui_hwnd: HWND = std::ptr::null_mut();
    let mut tab0_hwnd = 0usize;
    let ready_deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < ready_deadline {
        if child.try_wait().expect("poll child").is_some() {
            break;
        }
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("GPUI window opened") {
            let parent = find_live_gpui_window_hwnd(pid);
            if !parent.is_null() {
                let children = snapshot_direct_cef_children(parent);
                if let Some(first_vis) = children.iter().find(|c| c.self_visible) {
                    gpui_hwnd = parent;
                    tab0_hwnd = first_vis.hwnd;
                    break;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    let mut host_clips_children = true;
    let mut tab1_hwnd = 0usize;
    let mut settled_tab1_only = false;
    let mut saw_overlapped_handoff_to_tab0 = false;
    let mut tab0_top_during_handoff = false;
    let mut any_clips_siblings = false;
    let mut settled_tab0_only = false;
    let mut saw_overlapped_close_to_tab1 = false;
    let mut tab1_top_during_close = false;
    let mut settled_after_close = false;

    if !gpui_hwnd.is_null() && tab0_hwnd != 0 {
        // Give CEF at least a couple of ticks so any host style hook would have run.
        std::thread::sleep(Duration::from_millis(120));
        let host_style = unsafe { GetWindowLongPtrW(gpui_hwnd, GWL_STYLE) };
        host_clips_children = (host_style & (WS_CLIPCHILDREN as isize)) != 0;

        // Open a second live web tab (`chrome://version` loads locally with zero network dependency).
        std::fs::write(
            profile_dir.join("init.js"),
            r#"
vetra.tabs.open("chrome://version");
vetra.log("smoke-switch-opened-tab1");
"#,
        )
        .expect("write open tab1 init.js");

        let open_deadline = Instant::now() + Duration::from_secs(6);
        while Instant::now() < open_deadline {
            let children = snapshot_direct_cef_children(gpui_hwnd);
            if children.len() == 2 {
                any_clips_siblings |= children.iter().any(|c| c.clips_siblings);
                if let Some(other) = children.iter().find(|c| c.hwnd != tab0_hwnd) {
                    tab1_hwnd = other.hwnd;
                }
                let vis: Vec<usize> = children
                    .iter()
                    .filter(|c| c.self_visible)
                    .map(|c| c.hwnd)
                    .collect();
                if tab1_hwnd != 0 && vis == vec![tab1_hwnd] {
                    settled_tab1_only = true;
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(30));
        }

        // Let `chrome://version` finish initial rendering, then switch back to already-live Tab 0
        // and sample direct CEF child HWNDs at 2ms cadence across the handoff + settle phases.
        std::thread::sleep(Duration::from_millis(250));
        std::fs::write(
            profile_dir.join("init.js"),
            r#"
vetra.tabs.activate(0);
vetra.log("smoke-switch-activated-tab0");
"#,
        )
        .expect("write activate tab0 init.js");

        let switch_deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < switch_deadline {
            let children = snapshot_direct_cef_children(gpui_hwnd);
            any_clips_siblings |= children.iter().any(|c| c.clips_siblings);
            let vis: Vec<usize> = children
                .iter()
                .filter(|c| c.self_visible)
                .map(|c| c.hwnd)
                .collect();
            if vis.len() == 2 {
                saw_overlapped_handoff_to_tab0 = true;
                if vis.first().copied() == Some(tab0_hwnd) {
                    tab0_top_during_handoff = true;
                }
            } else if saw_overlapped_handoff_to_tab0 && vis == vec![tab0_hwnd] {
                settled_tab0_only = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }

        // Now close active Tab 0 while Tab 1 is alive and hidden; Tab 0 must stay visible
        // underneath Tab 1 during the grace window so closing an active tab never flashes
        // the bare theme backdrop before Tab 1 commits its DirectComposition frame.
        std::thread::sleep(Duration::from_millis(150));
        std::fs::write(
            profile_dir.join("init.js"),
            r#"
vetra.tabs.closeActive();
vetra.log("smoke-switch-closed-tab0");
"#,
        )
        .expect("write closeActive init.js");

        let close_deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < close_deadline {
            let children = snapshot_direct_cef_children(gpui_hwnd);
            any_clips_siblings |= children.iter().any(|c| c.clips_siblings);
            let vis: Vec<usize> = children
                .iter()
                .filter(|c| c.self_visible)
                .map(|c| c.hwnd)
                .collect();
            if vis.len() == 2 {
                saw_overlapped_close_to_tab1 = true;
                if vis.first().copied() == Some(tab1_hwnd) {
                    tab1_top_during_close = true;
                }
            } else if children.len() == 1 && vis == vec![tab1_hwnd] {
                settled_after_close = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    if !gpui_hwnd.is_null() {
        unsafe {
            let _ = PostMessageW(gpui_hwnd, WM_CLOSE, 0, 0);
        }
    }
    let exit_deadline = Instant::now() + Duration::from_secs(6);
    let mut exited_cleanly = false;
    while Instant::now() < exit_deadline {
        if child.try_wait().expect("poll exit").is_some() {
            exited_cleanly = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    if !exited_cleanly {
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = child.kill();
    }
    let _ = child.wait();

    let stdout = std::fs::read_to_string(&stdout_path).unwrap_or_default();
    let stderr = std::fs::read_to_string(&stderr_path).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&work_dir);

    assert!(
        !gpui_hwnd.is_null() && tab0_hwnd != 0,
        "expected initial GPUI window and live CEF child HWND\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        !host_clips_children,
        "GPUI WS_EX_NOREDIRECTIONBITMAP host HWND must NOT set WS_CLIPCHILDREN (which punches a see-through DWM hole during tab switches)\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        settled_tab1_only,
        "expected second live tab to settle as the sole visible CEF child HWND\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        !any_clips_siblings,
        "CEF child HWNDs must NOT set WS_CLIPSIBLINGS (which clips the outgoing tab before the incoming tab commits its DirectComposition frame)\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        saw_overlapped_handoff_to_tab0 && tab0_top_during_handoff,
        "expected incoming tab HWND at HWND_TOP while outgoing tab stays visible underneath during handoff (saw_overlap={saw_overlapped_handoff_to_tab0}, tab0_top={tab0_top_during_handoff})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        settled_tab0_only,
        "expected outgoing tab HWND to hide cleanly after handoff grace expires\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        saw_overlapped_close_to_tab1 && tab1_top_during_close,
        "expected closing active tab HWND to stay visible underneath incoming live tab at HWND_TOP during close handoff (saw_overlap={saw_overlapped_close_to_tab1}, tab1_top={tab1_top_during_close})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        settled_after_close,
        "expected closed tab HWND to be destroyed cleanly after close handoff grace expires\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        exited_cleanly,
        "vetra hung on graceful window close (WM_CLOSE)\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        !stdout.contains("RefCell")
            && !stderr.contains("RefCell")
            && !stderr.contains("panicked")
            && !stderr.contains("FATAL"),
        "unexpected RefCell/panic/FATAL during tab switch smoke test\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn tab_context_menu_unloads_active_tab_to_placeholder_reloads_and_respects_auto_load_setting() {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClientRect, IsWindow, IsWindowVisible, PostMessageW, SendMessageW, WM_CLOSE,
        WM_LBUTTONDOWN, WM_LBUTTONUP, WM_PAINT, WM_RBUTTONDOWN, WM_RBUTTONUP,
    };

    const MK_LBUTTON_WPARAM: usize = 0x0001;
    const MK_RBUTTON_WPARAM: usize = 0x0002;

    fn client_dims(hwnd: windows_sys::Win32::Foundation::HWND) -> (i32, i32) {
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe {
            let _ = GetClientRect(hwnd, &mut rc);
        }
        ((rc.right - rc.left).max(0), (rc.bottom - rc.top).max(0))
    }

    fn pack_lparam(x: i32, y: i32) -> isize {
        ((y as isize) << 16) | ((x as isize) & 0xFFFF)
    }

    let _live_guard = lock_live_smoke();
    let bin = env!("CARGO_BIN_EXE_vetra");
    let work_dir = unique_work_dir("tab-context-menu");
    let profile_dir = work_dir.join("profile");
    std::fs::create_dir_all(&profile_dir).expect("create temp profile dir");
    std::fs::write(
        profile_dir.join("session.cfg"),
        "active_index = 0\ntab = 0\tabout:blank\tBlank\n",
    )
    .expect("seed initial web tab");

    let stdout_path = work_dir.join("stdout.log");
    let stderr_path = work_dir.join("stderr.log");
    let stdout_file = File::create(&stdout_path).expect("create stdout.log");
    let stderr_file = File::create(&stderr_path).expect("create stderr.log");

    let mut child = Command::new(bin)
        .current_dir(&work_dir)
        .arg("about:blank")
        .env("VETRA_ENGINE", "cef")
        .env("VETRA_TEST_BACKGROUND", "1")
        .env("VETRA_LOG", "debug")
        .env("VETRA_PROFILE_DIR", &profile_dir)
        .stdout(Stdio::from(stdout_file))
        .stderr(Stdio::from(stderr_file))
        .spawn()
        .expect("spawn vetra binary");
    let pid = child.id();

    let ready_deadline = Instant::now() + Duration::from_secs(12);
    let mut gpui_hwnd = std::ptr::null_mut();
    while Instant::now() < ready_deadline {
        assert!(
            child.try_wait().expect("poll child").is_none(),
            "vetra exited prematurely before CEF child HWND appeared"
        );
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("GPUI window opened") {
            let parent = find_live_gpui_window_hwnd(pid);
            if !find_cef_widget_child_hwnd(parent).is_null() {
                gpui_hwnd = parent;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    assert!(
        !gpui_hwnd.is_null(),
        "expected initial GPUI window and live CEF child HWND"
    );

    // Paint the hidden main window so `#tab-bar` hitboxes are populated, then right-click Tab 0.
    unsafe {
        let _ = InvalidateRect(gpui_hwnd, std::ptr::null(), 0);
        let _ = SendMessageW(gpui_hwnd, WM_PAINT, 0, 0);
    }
    let mut menu_hwnd = std::ptr::null_mut();
    let open_deadline = Instant::now() + Duration::from_secs(4);
    let tab0_lparam = pack_lparam(48, 16);
    unsafe {
        let _ = PostMessageW(gpui_hwnd, WM_RBUTTONDOWN, MK_RBUTTON_WPARAM, tab0_lparam);
        let _ = PostMessageW(gpui_hwnd, WM_RBUTTONUP, 0, tab0_lparam);
    }
    while Instant::now() < open_deadline {
        let candidate = find_secondary_gpui_window_hwnd(pid, gpui_hwnd);
        if !candidate.is_null() && unsafe { IsWindowVisible(candidate) } != 0 {
            let (mw, mh) = client_dims(candidate);
            if (200..=550).contains(&mw) && (280..=720).contains(&mh) {
                menu_hwnd = candidate;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let opened_menu_1 = !menu_hwnd.is_null();

    // Click "Unload tab" (item 5: center at logical y = 156 out of 351 total height).
    let mut unloaded_active_to_placeholder = false;
    if opened_menu_1 {
        let (mw, mh) = client_dims(menu_hwnd);
        let scale = (mh as f32 / 351.0).max(0.5);
        let item_x = (mw / 2).max(16);
        let unload_y = (156.0 * scale).round() as i32;
        let unload_lparam = pack_lparam(item_x, unload_y);
        unsafe {
            let _ = InvalidateRect(menu_hwnd, std::ptr::null(), 0);
            let _ = SendMessageW(menu_hwnd, WM_PAINT, 0, 0);
            let _ = PostMessageW(menu_hwnd, WM_LBUTTONDOWN, MK_LBUTTON_WPARAM, unload_lparam);
            let _ = PostMessageW(menu_hwnd, WM_LBUTTONUP, 0, unload_lparam);
        }
        let unload_deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < unload_deadline {
            unsafe {
                if IsWindow(menu_hwnd) != 0 {
                    let _ = PostMessageW(menu_hwnd, WM_PAINT, 0, 0);
                }
                let _ = PostMessageW(gpui_hwnd, WM_PAINT, 0, 0);
            }
            if find_secondary_gpui_window_hwnd(pid, gpui_hwnd).is_null()
                && find_cef_widget_child_hwnd(gpui_hwnd).is_null()
            {
                unloaded_active_to_placeholder = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    }

    // Right-click the unloaded active Tab 0 again -> click "Reload" (item 2: logical y = 53) to wake it.
    let mut reloaded_from_context_menu = false;
    let mut wake_diag = String::new();
    if unloaded_active_to_placeholder {
        unsafe {
            let _ = InvalidateRect(gpui_hwnd, std::ptr::null(), 0);
            let _ = SendMessageW(gpui_hwnd, WM_PAINT, 0, 0);
            let _ = PostMessageW(gpui_hwnd, WM_RBUTTONDOWN, MK_RBUTTON_WPARAM, tab0_lparam);
            let _ = PostMessageW(gpui_hwnd, WM_RBUTTONUP, 0, tab0_lparam);
        }
        let mut menu2 = std::ptr::null_mut();
        let menu2_deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < menu2_deadline {
            let candidate = find_secondary_gpui_window_hwnd(pid, gpui_hwnd);
            if !candidate.is_null() && unsafe { IsWindowVisible(candidate) } != 0 {
                let (mw, mh) = client_dims(candidate);
                if (200..=550).contains(&mw) && (280..=720).contains(&mh) {
                    menu2 = candidate;
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        if !menu2.is_null() {
            let (mw, mh) = client_dims(menu2);
            let scale = (mh as f32 / 351.0).max(0.5);
            let reload_lparam = pack_lparam((mw / 2).max(16), (53.0 * scale).round() as i32);
            unsafe {
                let _ = InvalidateRect(menu2, std::ptr::null(), 0);
                let _ = SendMessageW(menu2, WM_PAINT, 0, 0);
                let _ = PostMessageW(menu2, WM_LBUTTONDOWN, MK_LBUTTON_WPARAM, reload_lparam);
                let _ = PostMessageW(menu2, WM_LBUTTONUP, 0, reload_lparam);
            }
            let wake_deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < wake_deadline {
                unsafe {
                    if IsWindow(menu2) != 0 {
                        let _ = PostMessageW(menu2, WM_PAINT, 0, 0);
                    }
                    let _ = PostMessageW(gpui_hwnd, WM_PAINT, 0, 0);
                }
                if find_secondary_gpui_window_hwnd(pid, gpui_hwnd).is_null()
                    && !find_cef_widget_child_hwnd(gpui_hwnd).is_null()
                {
                    reloaded_from_context_menu = true;
                    break;
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            if !reloaded_from_context_menu {
                let sec = find_secondary_gpui_window_hwnd(pid, gpui_hwnd);
                let cef = find_cef_widget_child_hwnd(gpui_hwnd);
                wake_diag = format!(
                    "menu2={menu2:?} dims=({mw},{mh}) sec_after={sec:?} cef_after={cef:?} gpui_vis={}",
                    unsafe { IsWindowVisible(gpui_hwnd) }
                );
            }
        } else {
            wake_diag = "menu2 was null".to_string();
        }
    }

    // Turn `auto_load_unloaded_tabs = false` via live settings.cfg hot-reload, open Tab 1,
    // unload inactive Tab 0, and switch back to Tab 0 -> must stay on placeholder (no live CEF HWND)!
    std::fs::write(
        profile_dir.join("settings.cfg"),
        "language = en\nanimations = true\nauto_hide_tabs = false\nrestore_previous_tabs = true\nauto_load_unloaded_tabs = false\n",
    )
    .expect("write settings.cfg with auto_load_unloaded_tabs = false");

    let settings_deadline = Instant::now() + Duration::from_secs(4);
    let mut saw_settings_reload = false;
    while Instant::now() < settings_deadline {
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("Hot-reloaded settings.cfg") {
            saw_settings_reload = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    std::fs::write(
        profile_dir.join("init.js"),
        r#"
vetra.tabs.open("about:blank");
vetra.tabs.unloadInactive();
vetra.tabs.activate(0);
vetra.log("smoke-switched-to-unloaded-tab0");
"#,
    )
    .expect("write init.js switching to unloaded tab 0");

    let mut stayed_on_placeholder = false;
    let placeholder_deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < placeholder_deadline {
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("smoke-switched-to-unloaded-tab0")
            && find_cef_widget_child_hwnd(gpui_hwnd).is_null()
        {
            stayed_on_placeholder = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    unsafe {
        let _ = PostMessageW(gpui_hwnd, WM_CLOSE, 0, 0);
    }
    let exit_deadline = Instant::now() + Duration::from_secs(8);
    let mut exited_cleanly = false;
    while Instant::now() < exit_deadline {
        if let Some(status) = child.try_wait().expect("poll exit") {
            exited_cleanly = status.success();
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    if !exited_cleanly {
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = child.kill();
        let _ = child.wait();
    }

    let stdout = std::fs::read_to_string(&stdout_path).unwrap_or_default();
    let stderr = std::fs::read_to_string(&stderr_path).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&work_dir);

    assert!(
        opened_menu_1,
        "expected right-click on tab to open TabContextMenuView popup window\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        unloaded_active_to_placeholder,
        "expected clicking 'Unload tab' on active tab to close menu and tear down visible CEF HWND into placeholder\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        reloaded_from_context_menu,
        "expected clicking 'Reload' in context menu on unloaded active tab to recreate live CEF HWND ({wake_diag})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        saw_settings_reload && stayed_on_placeholder,
        "expected switching to unloaded tab with auto_load_unloaded_tabs=false to keep CEF HWND hidden on placeholder (reloaded_cfg={saw_settings_reload}, placeholder={stayed_on_placeholder})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        exited_cleanly,
        "vetra hung or failed on clean WM_CLOSE exit\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        !stdout.contains("RefCell")
            && !stderr.contains("RefCell")
            && !stderr.contains("panicked")
            && !stderr.contains("FATAL"),
        "unexpected RefCell/panic/FATAL during tab context menu smoke test\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn custom_shortcut_settings_intercept_in_cef_and_hot_reload_live() {
    let _live_guard = lock_live_smoke();
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, PostMessageW, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_CLOSE, WM_KEYDOWN,
        WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_NULL,
    };

    let bin = env!("CARGO_BIN_EXE_vetra");
    let work_dir = unique_work_dir("custom-shortcuts");
    let profile_dir = work_dir.join("profile");
    std::fs::create_dir_all(&profile_dir).expect("create temp profile dir");

    let settings_path = profile_dir.join("settings.cfg");
    std::fs::write(
        &settings_path,
        "auto_load_unloaded_tabs = false\nshortcut.new_tab = F9\n",
    )
    .expect("write initial settings.cfg");
    std::fs::write(
        profile_dir.join("session.cfg"),
        "active_index = 0\ntab = 0\tabout:blank\tBlank\n",
    )
    .expect("seed initial web tab");

    let stdout_path = work_dir.join("stdout.log");
    let stderr_path = work_dir.join("stderr.log");
    let stdout_file = File::create(&stdout_path).expect("create stdout.log");
    let stderr_file = File::create(&stderr_path).expect("create stderr.log");

    let mut child = Command::new(bin)
        .current_dir(&work_dir)
        .env("VETRA_ENGINE", "cef")
        .env("VETRA_TEST_BACKGROUND", "1")
        .env("VETRA_LOG", "debug")
        .env("VETRA_PROFILE_DIR", &profile_dir)
        .stdout(Stdio::from(stdout_file))
        .stderr(Stdio::from(stderr_file))
        .spawn()
        .expect("spawn vetra binary");
    let pid = child.id();

    let ready_deadline = Instant::now() + Duration::from_secs(12);
    let mut cef_hwnd = std::ptr::null_mut();
    let mut exited_early = false;
    while Instant::now() < ready_deadline {
        if child.try_wait().expect("poll child").is_some() {
            exited_early = true;
            break;
        }
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("GPUI window opened") && log.contains("TabId(1) loading=false") {
            let gpui_hwnd = find_live_gpui_window_hwnd(pid);
            let candidate = find_cef_widget_child_hwnd(gpui_hwnd);
            if !candidate.is_null() {
                let mut cls = [0u16; 64];
                let len = unsafe { GetClassNameW(candidate, cls.as_mut_ptr(), cls.len() as i32) };
                let class_name = String::from_utf16_lossy(&cls[..len.max(0) as usize]);
                if class_name == "Chrome_RenderWidgetHostHWND" {
                    cef_hwnd = candidate;
                    break;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    if exited_early || cef_hwnd.is_null() {
        let _ = child.kill();
        let _ = child.wait();
    }
    assert!(
        !exited_early && !cef_hwnd.is_null(),
        "expected visible Chrome_RenderWidgetHostHWND for TabId(1)\nSTDOUT:\n{}\nSTDERR:\n{}",
        std::fs::read_to_string(&stdout_path).unwrap_or_default(),
        std::fs::read_to_string(&stderr_path).unwrap_or_default(),
    );

    const MK_LBUTTON_WPARAM: usize = 0x0001;
    const FOCUS_CLICK_LPARAM: isize = (4 << 16) | 4;
    const VK_F8: usize = 0x77;
    const VK_F9: usize = 0x78;

    let focus_and_press = |vk: usize, scan_lparam: usize| -> bool {
        unsafe {
            let click_hwnd = find_cef_widget_child_hwnd(find_live_gpui_window_hwnd(pid));
            if click_hwnd.is_null() {
                return false;
            }
            let _ = PostMessageW(
                click_hwnd,
                WM_LBUTTONDOWN,
                MK_LBUTTON_WPARAM,
                FOCUS_CLICK_LPARAM,
            );
            let _ = PostMessageW(click_hwnd, WM_LBUTTONUP, 0, FOCUS_CLICK_LPARAM);
            let mut _sync_res = 0usize;
            let _ = SendMessageTimeoutW(
                click_hwnd,
                WM_NULL,
                0,
                0,
                SMTO_ABORTIFHUNG,
                2000,
                &mut _sync_res,
            );
            std::thread::sleep(Duration::from_millis(120));
            let key_hwnd = find_cef_widget_child_hwnd(find_live_gpui_window_hwnd(pid));
            if key_hwnd.is_null() {
                return false;
            }
            PostMessageW(key_hwnd, WM_KEYDOWN, vk, scan_lparam as isize) != 0
                && PostMessageW(
                    key_hwnd,
                    WM_KEYUP,
                    vk,
                    (0xC000_0000usize | scan_lparam) as u32 as isize,
                ) != 0
        }
    };

    // 1. Press custom `shortcut.new_tab = F9` inside focused CEF child HWND -> opens TabId(2)
    //    (`vetra://newtab`, hiding TabId(1)'s CEF child HWND).
    //    Retry every 750ms ONLY while no F9 interception has occurred yet (under heavy parallel
    //    load Aura's hit-test surface or desktop modifier state may miss the first 120ms tick).
    std::thread::sleep(Duration::from_millis(120));
    let _ = focus_and_press(VK_F9, 0x0043_0001);
    let mut last_f9_attempt = Instant::now();

    let tab2_deadline = Instant::now() + Duration::from_secs(8);
    let mut tab2_ready = false;
    while Instant::now() < tab2_deadline {
        if child.try_wait().expect("poll child").is_some() {
            break;
        }
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        let f9_intercepted =
            log.contains("Intercepted browser shortcut in CEF") && log.contains("f9");
        if f9_intercepted && log.contains("Activated tab") && log.contains("TabId(2)") {
            tab2_ready = true;
            break;
        }
        if !f9_intercepted && last_f9_attempt.elapsed() >= Duration::from_millis(750) {
            let _ = focus_and_press(VK_F9, 0x0043_0001);
            last_f9_attempt = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    if !tab2_ready {
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = child.kill();
        let _ = child.wait();
    }
    assert!(
        tab2_ready,
        "expected custom shortcut.new_tab = F9 intercepted in CEF to open TabId(2) (vetra://newtab)!\nSTDOUT:\n{}\nSTDERR:\n{}",
        std::fs::read_to_string(&stdout_path).unwrap_or_default(),
        std::fs::read_to_string(&stderr_path).unwrap_or_default(),
    );

    // 2. Hot-reload `settings.cfg` adding `shortcut.unload_tab = F8`, switch back to live TabId(1),
    //    then press F8 inside TabId(1)'s CEF child HWND -> unloads TabId(1) into placeholder.
    std::fs::write(
        &settings_path,
        "auto_load_unloaded_tabs = false\nshortcut.new_tab = F9\nshortcut.unload_tab = F8\n",
    )
    .expect("update settings.cfg with F8 unload shortcut");

    let reload_deadline = Instant::now() + Duration::from_secs(5);
    let mut reloaded_cfg = false;
    while Instant::now() < reload_deadline {
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("Hot-reloaded settings.cfg") {
            reloaded_cfg = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    if !reloaded_cfg {
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = child.kill();
        let _ = child.wait();
    }
    assert!(
        reloaded_cfg,
        "expected settings.cfg hot-reload after updating shortcuts"
    );

    std::fs::write(
        profile_dir.join("init.js"),
        "vetra.tabs.activate(0);\nvetra.log(\"smoke-reactivated-tab0\");\n",
    )
    .expect("reactivate live tab 0");
    let reactivate_deadline = Instant::now() + Duration::from_secs(5);
    let mut tab0_visible_again = false;
    while Instant::now() < reactivate_deadline {
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("smoke-reactivated-tab0") {
            let candidate = find_cef_widget_child_hwnd(find_live_gpui_window_hwnd(pid));
            if !candidate.is_null() {
                let mut cls = [0u16; 64];
                let len = unsafe { GetClassNameW(candidate, cls.as_mut_ptr(), cls.len() as i32) };
                let class_name = String::from_utf16_lossy(&cls[..len.max(0) as usize]);
                if class_name == "Chrome_RenderWidgetHostHWND" {
                    tab0_visible_again = true;
                    break;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        tab0_visible_again,
        "expected TabId(1) Chrome_RenderWidgetHostHWND to reappear after reactivating tab 0"
    );

    std::thread::sleep(Duration::from_millis(200));
    let _ = focus_and_press(VK_F8, 0x0042_0001);
    let mut last_f8_attempt = Instant::now();

    let unload_deadline = Instant::now() + Duration::from_secs(6);
    let mut unloaded_via_f8 = false;
    while Instant::now() < unload_deadline {
        if child.try_wait().expect("poll child").is_some() {
            break;
        }
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        let f8_intercepted =
            log.contains("Intercepted browser shortcut in CEF") && log.contains("f8");
        if log.contains("Manually unloaded tab")
            && find_cef_widget_child_hwnd(find_live_gpui_window_hwnd(pid)).is_null()
        {
            unloaded_via_f8 = true;
            break;
        }
        if !f8_intercepted && last_f8_attempt.elapsed() >= Duration::from_millis(750) {
            let _ = focus_and_press(VK_F8, 0x0042_0001);
            last_f8_attempt = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(60));
    }

    let gpui_hwnd = find_live_gpui_window_hwnd(pid);
    unsafe {
        let _ = PostMessageW(gpui_hwnd, WM_CLOSE, 0, 0);
    }
    let exit_deadline = Instant::now() + Duration::from_secs(8);
    let mut exited_cleanly = false;
    while Instant::now() < exit_deadline {
        if let Some(status) = child.try_wait().expect("poll exit") {
            exited_cleanly = status.success();
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    if !exited_cleanly {
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = child.kill();
        let _ = child.wait();
    }

    let stdout = std::fs::read_to_string(&stdout_path).unwrap_or_default();
    let stderr = std::fs::read_to_string(&stderr_path).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&work_dir);

    assert!(
        unloaded_via_f8,
        "expected hot-reloaded shortcut.unload_tab = F8 to unload active TabId(3) and hide CEF HWND!\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        exited_cleanly,
        "vetra hung or failed on clean WM_CLOSE exit\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        !stdout.contains("RefCell")
            && !stderr.contains("RefCell")
            && !stderr.contains("panicked")
            && !stderr.contains("FATAL"),
        "unexpected RefCell/panic/FATAL during custom shortcut smoke test\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn main_menu_exit_item_saves_session_and_closes_browser_cleanly() {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::{InvalidateRect, ScreenToClient};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClientRect, GetWindowRect, IsWindow, PostMessageW, SendMessageW, WM_LBUTTONDOWN,
        WM_LBUTTONUP, WM_PAINT,
    };

    const MK_LBUTTON_WPARAM: usize = 0x0001;

    fn client_dims(hwnd: windows_sys::Win32::Foundation::HWND) -> (i32, i32) {
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe {
            let _ = GetClientRect(hwnd, &mut rc);
        }
        ((rc.right - rc.left).max(0), (rc.bottom - rc.top).max(0))
    }

    fn child_top_in_parent(
        parent: windows_sys::Win32::Foundation::HWND,
        child: windows_sys::Win32::Foundation::HWND,
    ) -> Option<i32> {
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe {
            if GetWindowRect(child, &mut rc) == 0 {
                return None;
            }
            let mut pt = POINT {
                x: rc.left,
                y: rc.top,
            };
            if ScreenToClient(parent, &mut pt) == 0 {
                return None;
            }
            Some(pt.y)
        }
    }

    fn pack_lparam(x: i32, y: i32) -> isize {
        ((y as isize) << 16) | ((x as isize) & 0xFFFF)
    }

    let _live_guard = lock_live_smoke();
    let bin = env!("CARGO_BIN_EXE_vetra");
    let work_dir = unique_work_dir("main-menu-exit");
    let profile_dir = work_dir.join("profile");
    std::fs::create_dir_all(&profile_dir).expect("create temp profile dir");
    std::fs::write(
        profile_dir.join("settings.cfg"),
        "language = ru\nrestore_previous_tabs = true\nurl_bar_items = menu, address_bar, back, forward, reload\n",
    )
    .expect("seed Russian settings.cfg");
    std::fs::write(
        profile_dir.join("session.cfg"),
        "active_index = 0\ntab = 0\tabout:blank\tBlank\n",
    )
    .expect("seed initial web tab");

    let stdout_path = work_dir.join("stdout.log");
    let stderr_path = work_dir.join("stderr.log");
    let stdout_file = File::create(&stdout_path).expect("create stdout.log");
    let stderr_file = File::create(&stderr_path).expect("create stderr.log");

    let mut child = Command::new(bin)
        .current_dir(&work_dir)
        .arg("about:blank")
        .env("VETRA_ENGINE", "cef")
        .env("VETRA_TEST_BACKGROUND", "1")
        .env("VETRA_LOG", "debug")
        .env("VETRA_PROFILE_DIR", &profile_dir)
        .stdout(Stdio::from(stdout_file))
        .stderr(Stdio::from(stderr_file))
        .spawn()
        .expect("spawn vetra binary");
    let pid = child.id();

    let ready_deadline = Instant::now() + Duration::from_secs(12);
    let mut gpui_hwnd = std::ptr::null_mut();
    let mut cef_hwnd = std::ptr::null_mut();
    while Instant::now() < ready_deadline {
        assert!(
            child.try_wait().expect("poll child").is_none(),
            "vetra exited prematurely before CEF child HWND appeared"
        );
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("GPUI window opened") {
            let parent = find_live_gpui_window_hwnd(pid);
            let cef_child = find_cef_widget_child_hwnd(parent);
            if !cef_child.is_null() {
                gpui_hwnd = parent;
                cef_hwnd = cef_child;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    assert!(
        !gpui_hwnd.is_null() && !cef_hwnd.is_null(),
        "expected initial GPUI window and live CEF child HWND"
    );

    // Invalidate + paint the hidden main window at its current client size so right-anchored `#nav-menu` hitboxes match `cw`.
    unsafe {
        let _ = InvalidateRect(gpui_hwnd, std::ptr::null(), 0);
        let _ = SendMessageW(gpui_hwnd, WM_PAINT, 0, 0);
    }
    let cef_top = child_top_in_parent(gpui_hwnd, cef_hwnd)
        .filter(|&y| y > 30)
        .unwrap_or(77);
    // `#nav-menu` is first in `#url-bar` (`padding-left: 8px`, button ~34x26 logical px).
    let menu_btn_x = 26;
    let menu_btn_y = (cef_top - 22).max(40);
    let menu_btn_lparam = pack_lparam(menu_btn_x, menu_btn_y);

    // 1. Open main menu -> click "Настройки" (item 2, logical y = 60) so session becomes dirty with 2 tabs.
    unsafe {
        let _ = PostMessageW(
            gpui_hwnd,
            WM_LBUTTONDOWN,
            MK_LBUTTON_WPARAM,
            menu_btn_lparam,
        );
        let _ = PostMessageW(gpui_hwnd, WM_LBUTTONUP, 0, menu_btn_lparam);
    }
    let mut menu1_hwnd = std::ptr::null_mut();
    let open1_deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < open1_deadline {
        let candidate = find_secondary_gpui_window_hwnd(pid, gpui_hwnd);
        if !candidate.is_null() {
            let (mw, _mh) = client_dims(candidate);
            if (150..=450).contains(&mw) {
                menu1_hwnd = candidate;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let mut menu1_dims = (0, 0);
    let mut expected_menu_height_px = 0;
    let mut opened_settings_tab = false;
    if !menu1_hwnd.is_null() {
        menu1_dims = client_dims(menu1_hwnd);
        let popup_scale = (menu1_dims.0 as f32 / 176.0).max(0.5);
        // 6 items (6 * 32 = 192) + 3 dividers (3 * 7 = 21) + padding/border (10) = 223 logical px.
        expected_menu_height_px = (223.0 * popup_scale).round() as i32;
        let settings_lparam = pack_lparam(
            (menu1_dims.0 / 2).max(16),
            (124.0 * popup_scale).round() as i32,
        );
        unsafe {
            let _ = InvalidateRect(menu1_hwnd, std::ptr::null(), 0);
            let _ = SendMessageW(menu1_hwnd, WM_PAINT, 0, 0);
            let _ = PostMessageW(
                menu1_hwnd,
                WM_LBUTTONDOWN,
                MK_LBUTTON_WPARAM,
                settings_lparam,
            );
            let _ = PostMessageW(menu1_hwnd, WM_LBUTTONUP, 0, settings_lparam);
        }
        let settings_deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < settings_deadline {
            unsafe {
                if IsWindow(menu1_hwnd) != 0 {
                    let _ = PostMessageW(menu1_hwnd, WM_PAINT, 0, 0);
                }
                let _ = PostMessageW(gpui_hwnd, WM_PAINT, 0, 0);
            }
            if find_secondary_gpui_window_hwnd(pid, gpui_hwnd).is_null()
                && find_cef_widget_child_hwnd(gpui_hwnd).is_null()
            {
                opened_settings_tab = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    }

    // 2. Wait briefly past menu close-reopen debounce, reopen main menu, and click "Выйти" (item 6, logical y = 202).
    let mut has_six_item_height = false;
    let mut clicked_exit = false;
    if !menu1_hwnd.is_null() {
        has_six_item_height = (menu1_dims.1 - expected_menu_height_px).abs() <= 2;
    }
    if opened_settings_tab && has_six_item_height {
        std::thread::sleep(Duration::from_millis(280));
        unsafe {
            let _ = InvalidateRect(gpui_hwnd, std::ptr::null(), 0);
            let _ = SendMessageW(gpui_hwnd, WM_PAINT, 0, 0);
            let _ = PostMessageW(
                gpui_hwnd,
                WM_LBUTTONDOWN,
                MK_LBUTTON_WPARAM,
                menu_btn_lparam,
            );
            let _ = PostMessageW(gpui_hwnd, WM_LBUTTONUP, 0, menu_btn_lparam);
        }
        let mut menu2_hwnd = std::ptr::null_mut();
        let open2_deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < open2_deadline {
            let candidate = find_secondary_gpui_window_hwnd(pid, gpui_hwnd);
            if !candidate.is_null() {
                let (mw, _mh) = client_dims(candidate);
                if (150..=450).contains(&mw) {
                    menu2_hwnd = candidate;
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        if !menu2_hwnd.is_null() {
            let (mw, _mh) = client_dims(menu2_hwnd);
            let popup_scale = (mw as f32 / 176.0).max(0.5);
            let exit_lparam = pack_lparam((mw / 2).max(16), (202.0 * popup_scale).round() as i32);
            unsafe {
                let _ = InvalidateRect(menu2_hwnd, std::ptr::null(), 0);
                let _ = SendMessageW(menu2_hwnd, WM_PAINT, 0, 0);
                let _ = PostMessageW(menu2_hwnd, WM_LBUTTONDOWN, MK_LBUTTON_WPARAM, exit_lparam);
                let _ = PostMessageW(menu2_hwnd, WM_LBUTTONUP, 0, exit_lparam);
            }
            clicked_exit = true;
            for _ in 0..10 {
                unsafe {
                    if IsWindow(menu2_hwnd) != 0 {
                        let _ = PostMessageW(menu2_hwnd, WM_PAINT, 0, 0);
                    }
                    if IsWindow(gpui_hwnd) != 0 {
                        let _ = PostMessageW(gpui_hwnd, WM_PAINT, 0, 0);
                    }
                }
                if child.try_wait().expect("poll exit").is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(30));
            }
        }
    }

    let mut exited_via_menu = false;
    if clicked_exit {
        let exit_deadline = Instant::now() + Duration::from_secs(8);
        while Instant::now() < exit_deadline {
            if let Some(status) = child.try_wait().expect("poll exit") {
                exited_via_menu = status.success();
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    if child.try_wait().expect("poll exit").is_none() {
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = child.kill();
        let _ = child.wait();
    }

    let saved_session =
        std::fs::read_to_string(profile_dir.join("session.cfg")).unwrap_or_default();
    let stdout = std::fs::read_to_string(&stdout_path).unwrap_or_default();
    let stderr = std::fs::read_to_string(&stderr_path).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&work_dir);

    assert!(
        !menu1_hwnd.is_null(),
        "expected clicking #nav-menu to open MenuPopupView HWND\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        has_six_item_height,
        "expected MenuPopupView to include 6 items + 3 dividers (~{expected_menu_height_px}px), got {:?}\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}",
        menu1_dims
    );
    assert!(
        opened_settings_tab,
        "expected clicking 'Настройки' in main menu to open vetra://settings tab\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        clicked_exit && exited_via_menu,
        "expected clicking 'Выйти' in main menu to exit Vetra cleanly without WM_CLOSE\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        saved_session.contains("about:blank") && saved_session.contains("vetra://settings"),
        "expected exiting via main menu 'Выйти' to flush unsaved session tabs to session.cfg, got:\n{saved_session}"
    );
    assert!(
        !stdout.contains("RefCell")
            && !stderr.contains("RefCell")
            && !stderr.contains("panicked")
            && !stderr.contains("FATAL"),
        "unexpected RefCell/panic/FATAL during main menu exit smoke test\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn toolbar_customize_mode_keeps_cef_viewport_stationary() {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::{InvalidateRect, ScreenToClient};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClientRect, GetWindowRect, IsWindow, PostMessageW, SendMessageW, WM_LBUTTONDOWN,
        WM_LBUTTONUP, WM_PAINT, WM_RBUTTONDOWN, WM_RBUTTONUP,
    };

    const MK_LBUTTON_WPARAM: usize = 0x0001;
    const MK_RBUTTON_WPARAM: usize = 0x0002;

    fn client_dims(hwnd: windows_sys::Win32::Foundation::HWND) -> (i32, i32) {
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe {
            let _ = GetClientRect(hwnd, &mut rc);
        }
        ((rc.right - rc.left).max(0), (rc.bottom - rc.top).max(0))
    }

    fn child_rect_in_parent(
        parent: windows_sys::Win32::Foundation::HWND,
        child: windows_sys::Win32::Foundation::HWND,
    ) -> Option<(i32, i32, i32, i32)> {
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe {
            if GetWindowRect(child, &mut rc) == 0 {
                return None;
            }
            let mut pt = POINT {
                x: rc.left,
                y: rc.top,
            };
            if ScreenToClient(parent, &mut pt) == 0 {
                return None;
            }
            Some((pt.x, pt.y, rc.right - rc.left, rc.bottom - rc.top))
        }
    }

    fn pack_lparam(x: i32, y: i32) -> isize {
        ((y as isize) << 16) | ((x as isize) & 0xFFFF)
    }

    let _live_guard = lock_live_smoke();
    let bin = env!("CARGO_BIN_EXE_vetra");
    let work_dir = unique_work_dir("customize-viewport-steady");
    let profile_dir = work_dir.join("profile");
    std::fs::create_dir_all(&profile_dir).expect("create temp profile dir");
    std::fs::write(
        profile_dir.join("settings.cfg"),
        "language = en\nrestore_previous_tabs = true\nurl_bar_items = menu, reload, back, forward, address_bar\n",
    )
    .expect("seed settings.cfg");
    std::fs::write(
        profile_dir.join("session.cfg"),
        "active_index = 0\ntab = 0\tabout:blank\tBlank\n",
    )
    .expect("seed initial web tab");

    let stdout_path = work_dir.join("stdout.log");
    let stderr_path = work_dir.join("stderr.log");
    let stdout_file = File::create(&stdout_path).expect("create stdout.log");
    let stderr_file = File::create(&stderr_path).expect("create stderr.log");

    let mut child = Command::new(bin)
        .current_dir(&work_dir)
        .arg("about:blank")
        .env("VETRA_ENGINE", "cef")
        .env("VETRA_TEST_BACKGROUND", "1")
        .env("VETRA_LOG", "debug")
        .env("VETRA_PROFILE_DIR", &profile_dir)
        .stdout(Stdio::from(stdout_file))
        .stderr(Stdio::from(stderr_file))
        .spawn()
        .expect("spawn vetra binary");
    let pid = child.id();

    let ready_deadline = Instant::now() + Duration::from_secs(12);
    let mut gpui_hwnd = std::ptr::null_mut();
    let mut cef_hwnd = std::ptr::null_mut();
    while Instant::now() < ready_deadline {
        assert!(
            child.try_wait().expect("poll child").is_none(),
            "vetra exited prematurely before CEF child HWND appeared"
        );
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("GPUI window opened") {
            let parent = find_live_gpui_window_hwnd(pid);
            let cef_child = find_cef_widget_child_hwnd(parent);
            if !cef_child.is_null() {
                gpui_hwnd = parent;
                cef_hwnd = cef_child;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    assert!(
        !gpui_hwnd.is_null() && !cef_hwnd.is_null(),
        "expected initial GPUI window and live CEF child HWND"
    );

    for _ in 0..4 {
        unsafe {
            let _ = InvalidateRect(gpui_hwnd, std::ptr::null(), 0);
            let _ = SendMessageW(gpui_hwnd, WM_PAINT, 0, 0);
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    let rect_before = child_rect_in_parent(gpui_hwnd, cef_hwnd).expect("initial CEF rect");
    let menu_btn_lparam = pack_lparam(24, (rect_before.1 - 20).max(40));

    // 1. Right-click `#nav-menu` to open `ToolbarContextMenuView` and click item 1 ("Customize toolbar").
    unsafe {
        let _ = PostMessageW(
            gpui_hwnd,
            WM_RBUTTONDOWN,
            MK_RBUTTON_WPARAM,
            menu_btn_lparam,
        );
        let _ = PostMessageW(gpui_hwnd, WM_RBUTTONUP, 0, menu_btn_lparam);
    }
    let mut ctx_menu_hwnd = std::ptr::null_mut();
    let menu_deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < menu_deadline {
        for cand in find_all_gpui_window_hwnds(pid) {
            if cand != gpui_hwnd {
                let (mw, _mh) = client_dims(cand);
                if (180..=360).contains(&mw) {
                    ctx_menu_hwnd = cand;
                    break;
                }
            }
        }
        if !ctx_menu_hwnd.is_null() {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }

    let mut palette_hwnd = std::ptr::null_mut();
    let mut rect_during = rect_before;
    if !ctx_menu_hwnd.is_null() {
        let (mw, _mh) = client_dims(ctx_menu_hwnd);
        let popup_scale = (mw as f32 / 220.0).max(0.5);
        let item1_lparam = pack_lparam((mw / 2).max(16), (21.0 * popup_scale).round() as i32);
        unsafe {
            let _ = InvalidateRect(ctx_menu_hwnd, std::ptr::null(), 0);
            let _ = SendMessageW(ctx_menu_hwnd, WM_PAINT, 0, 0);
            let _ = PostMessageW(
                ctx_menu_hwnd,
                WM_LBUTTONDOWN,
                MK_LBUTTON_WPARAM,
                item1_lparam,
            );
            let _ = PostMessageW(ctx_menu_hwnd, WM_LBUTTONUP, 0, item1_lparam);
        }
        let palette_deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < palette_deadline {
            unsafe {
                if IsWindow(ctx_menu_hwnd) != 0 {
                    let _ = PostMessageW(ctx_menu_hwnd, WM_PAINT, 0, 0);
                }
                let _ = InvalidateRect(gpui_hwnd, std::ptr::null(), 0);
                let _ = SendMessageW(gpui_hwnd, WM_PAINT, 0, 0);
            }
            for cand in find_all_gpui_window_hwnds(pid) {
                if cand != gpui_hwnd {
                    let (mw, _mh) = client_dims(cand);
                    if mw >= 420 {
                        palette_hwnd = cand;
                        break;
                    }
                }
            }
            if !palette_hwnd.is_null() {
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        for _ in 0..5 {
            unsafe {
                let _ = InvalidateRect(gpui_hwnd, std::ptr::null(), 0);
                let _ = SendMessageW(gpui_hwnd, WM_PAINT, 0, 0);
            }
            std::thread::sleep(Duration::from_millis(35));
        }
        rect_during = child_rect_in_parent(gpui_hwnd, cef_hwnd).expect("customize CEF rect");
    }

    // 2. Click "Done" at the bottom-right of `CustomizeToolbarBarView` to exit customize mode.
    let entered_customize = !palette_hwnd.is_null();
    let mut exited_customize = false;
    let mut rect_after = rect_during;
    if entered_customize {
        let (pw, ph) = client_dims(palette_hwnd);
        let pal_scale = (pw as f32 / 468.0).max(0.5);
        let done_lparam = pack_lparam(
            (pw - (34.0 * pal_scale).round() as i32).max(16),
            (ph - (28.0 * pal_scale).round() as i32).max(16),
        );
        unsafe {
            let _ = InvalidateRect(palette_hwnd, std::ptr::null(), 0);
            let _ = SendMessageW(palette_hwnd, WM_PAINT, 0, 0);
            let _ = PostMessageW(palette_hwnd, WM_LBUTTONDOWN, MK_LBUTTON_WPARAM, done_lparam);
            let _ = PostMessageW(palette_hwnd, WM_LBUTTONUP, 0, done_lparam);
        }
        let close_deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < close_deadline {
            unsafe {
                if IsWindow(palette_hwnd) != 0 {
                    let _ = PostMessageW(palette_hwnd, WM_PAINT, 0, 0);
                }
                let _ = InvalidateRect(gpui_hwnd, std::ptr::null(), 0);
                let _ = SendMessageW(gpui_hwnd, WM_PAINT, 0, 0);
            }
            if unsafe { IsWindow(palette_hwnd) == 0 } {
                exited_customize = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        for _ in 0..5 {
            unsafe {
                let _ = InvalidateRect(gpui_hwnd, std::ptr::null(), 0);
                let _ = SendMessageW(gpui_hwnd, WM_PAINT, 0, 0);
            }
            std::thread::sleep(Duration::from_millis(35));
        }
        rect_after = child_rect_in_parent(gpui_hwnd, cef_hwnd).expect("post-customize CEF rect");
    }

    let _ = Command::new("taskkill")
        .args(["/T", "/F", "/PID", &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = child.kill();
    let _ = child.wait();

    let stdout = std::fs::read_to_string(&stdout_path).unwrap_or_default();
    let stderr = std::fs::read_to_string(&stderr_path).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&work_dir);

    assert!(
        !ctx_menu_hwnd.is_null() && entered_customize,
        "expected right-click toolbar menu to enter customize mode\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        exited_customize,
        "expected 'Done customizing' to exit customize mode\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_eq!(
        rect_during, rect_before,
        "entering toolbar customize mode shifted/resized CEF viewport (before={rect_before:?}, during={rect_during:?})"
    );
    assert_eq!(
        rect_after, rect_before,
        "exiting toolbar customize mode shifted/resized CEF viewport (before={rect_before:?}, after={rect_after:?})"
    );
}

#[cfg(all(target_os = "windows", feature = "cef"))]
#[test]
fn persistent_history_and_cross_restart_tab_back_forward_work_end_to_end() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::{ClientToScreen, InvalidateRect, ScreenToClient};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClientRect, PostMessageW, SendMessageW, WM_CLOSE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_PAINT,
    };

    const MK_LBUTTON_WPARAM: usize = 0x0001;

    fn child_rect_in_parent(
        parent: windows_sys::Win32::Foundation::HWND,
        child: windows_sys::Win32::Foundation::HWND,
    ) -> Option<(i32, i32, i32, i32)> {
        unsafe {
            let mut rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            if GetClientRect(child, &mut rc) == 0 {
                return None;
            }
            let mut pt = POINT { x: 0, y: 0 };
            if ClientToScreen(child, &mut pt) == 0 {
                return None;
            }
            if ScreenToClient(parent, &mut pt) == 0 {
                return None;
            }
            Some((pt.x, pt.y, rc.right - rc.left, rc.bottom - rc.top))
        }
    }

    fn pack_lparam(x: i32, y: i32) -> isize {
        ((y as isize) << 16) | ((x as isize) & 0xFFFF)
    }

    let _live_guard = lock_live_smoke();

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind local history test server");
    listener
        .set_nonblocking(true)
        .expect("set listener nonblocking");
    let port = listener.local_addr().expect("local_addr").port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_for_server = stop.clone();

    let server_thread = std::thread::spawn(move || {
        while !stop_for_server.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                    let mut buf = [0u8; 2048];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let path = req
                        .lines()
                        .next()
                        .and_then(|line| line.split_whitespace().nth(1))
                        .unwrap_or("/");

                    let (status, body): (&str, &[u8]) = match path {
                        "/step1" => (
                            "200 OK",
                            b"<!doctype html><html><head><title>History Step One</title></head><body>step 1</body></html>",
                        ),
                        "/step2" => (
                            "200 OK",
                            b"<!doctype html><html><head><title>History Step Two</title></head><body>step 2</body></html>",
                        ),
                        "/step3" => (
                            "200 OK",
                            b"<!doctype html><html><head><title>History Step Three</title></head><body>step 3</body></html>",
                        ),
                        "/untouched" => (
                            "200 OK",
                            b"<!doctype html><html><head><title>Untouched Background</title></head><body>untouched</body></html>",
                        ),
                        _ => ("404 Not Found", b"not found"),
                    };

                    let header = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(header.as_bytes());
                    let _ = stream.write_all(body);
                    let _ = stream.flush();
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(15));
                }
                Err(_) => break,
            }
        }
    });

    let bin = env!("CARGO_BIN_EXE_vetra");
    let work_dir = unique_work_dir("persistent-history-nav");
    let profile_dir = work_dir.join("profile");
    std::fs::create_dir_all(&profile_dir).expect("create temp profile dir");

    let url1 = format!("http://127.0.0.1:{port}/step1");
    let url2 = format!("http://127.0.0.1:{port}/step2");
    let url3 = format!("http://127.0.0.1:{port}/step3");
    let url_untouched = format!("http://127.0.0.1:{port}/untouched");

    std::fs::write(
        profile_dir.join("settings.cfg"),
        "language = en\nauto_hide_tabs = false\nrestore_previous_tabs = true\nurl_bar_items = back, forward, history, reload, address_bar, menu\n",
    )
    .expect("seed settings.cfg");
    std::fs::write(
        profile_dir.join("session.cfg"),
        format!("active_index = 0\ntab = 0\t{url1}\tSeeded One\ntab = 0\t{url_untouched}\tSeeded Untouched\n"),
    )
    .expect("seed initial session.cfg");

    let grace_close_or_kill =
        |child: &mut std::process::Child, hwnd: windows_sys::Win32::Foundation::HWND| -> bool {
            let pid = child.id();
            if !hwnd.is_null() {
                unsafe {
                    let _ = PostMessageW(hwnd, WM_CLOSE, 0, 0);
                }
            }
            let deadline = Instant::now() + Duration::from_secs(6);
            let mut clean = false;
            while Instant::now() < deadline {
                if child.try_wait().expect("poll exit").is_some() {
                    clean = true;
                    break;
                }
                std::thread::sleep(Duration::from_millis(60));
            }
            if !clean {
                let _ = Command::new("taskkill")
                    .args(["/T", "/F", "/PID", &pid.to_string()])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
                let _ = child.kill();
            }
            let _ = child.wait();
            clean
        };

    // --- Launch 1: build navigation stack [step1, step2, step3, *step2] and record history.cfg ---
    let stdout1_path = work_dir.join("stdout1.log");
    let stderr1_path = work_dir.join("stderr1.log");
    let mut child1 = Command::new(bin)
        .current_dir(&work_dir)
        .env("VETRA_ENGINE", "cef")
        .env("VETRA_TEST_BACKGROUND", "1")
        .env("VETRA_LOG", "debug")
        .env("VETRA_PROFILE_DIR", &profile_dir)
        .stdout(Stdio::from(File::create(&stdout1_path).expect("stdout1")))
        .stderr(Stdio::from(File::create(&stderr1_path).expect("stderr1")))
        .spawn()
        .expect("spawn launch 1");
    let pid1 = child1.id();

    let mut hwnd1 = std::ptr::null_mut();
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline {
        assert!(
            child1.try_wait().expect("poll 1").is_none(),
            "launch 1 exited early"
        );
        let log = std::fs::read_to_string(&stdout1_path).unwrap_or_default();
        if log.contains("GPUI window opened") {
            let candidate = find_live_gpui_window_hwnd(pid1);
            if !candidate.is_null() && read_window_title(candidate) == "History Step One • Vetra"
            {
                hwnd1 = candidate;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        !hwnd1.is_null(),
        "expected Launch 1 to restore and load initial /step1 tab"
    );

    let nav_and_wait = |target_url: &str, marker: &str, expected_title: &str| -> bool {
        std::fs::write(
            profile_dir.join("init.js"),
            format!("vetra.tabs.navigate(\"{target_url}\");\nvetra.log(\"{marker}\");\n"),
        )
        .expect("write nav init.js");
        let step_deadline = Instant::now() + Duration::from_secs(6);
        while Instant::now() < step_deadline {
            let log = std::fs::read_to_string(&stdout1_path).unwrap_or_default();
            if log.contains(marker) && read_window_title(hwnd1) == expected_title {
                // Allow HistoryEntriesReceived tick to settle before next navigation.
                std::thread::sleep(Duration::from_millis(120));
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    };

    let ok_step2_first = nav_and_wait(&url2, "hist-nav-step2-a", "History Step Two • Vetra");
    // Consecutive same-URL visit must collapse in-place (rule 1-b).
    let ok_step2_dup = nav_and_wait(&url2, "hist-nav-step2-dup", "History Step Two • Vetra");
    let ok_step3 = nav_and_wait(&url3, "hist-nav-step3", "History Step Three • Vetra");
    // Non-consecutive revisit (step2 -> step3 -> step2) must record a new top visit while keeping earlier step2.
    let ok_step2_revisit = nav_and_wait(&url2, "hist-nav-step2-b", "History Step Two • Vetra");

    std::fs::write(profile_dir.join("init.js"), "// clean startup\n").expect("reset init.js");
    std::thread::sleep(Duration::from_millis(120));
    let clean1 = grace_close_or_kill(&mut child1, hwnd1);

    let saved_history_1 =
        vetra_core::BrowsingHistory::load_from_file(&profile_dir.join("history.cfg"));
    let saved_session_1 =
        vetra_core::SavedSession::load_from_file(&profile_dir.join("session.cfg"))
            .expect("expected session.cfg after launch 1");

    // --- Launch 2: verify Back/Forward across browser restart + `#nav-history` opening `vetra://history` ---
    let stdout2_path = work_dir.join("stdout2.log");
    let stderr2_path = work_dir.join("stderr2.log");
    let mut child2 = Command::new(bin)
        .current_dir(&work_dir)
        .env("VETRA_ENGINE", "cef")
        .env("VETRA_TEST_BACKGROUND", "1")
        .env("VETRA_LOG", "debug")
        .env("VETRA_PROFILE_DIR", &profile_dir)
        .stdout(Stdio::from(File::create(&stdout2_path).expect("stdout2")))
        .stderr(Stdio::from(File::create(&stderr2_path).expect("stderr2")))
        .spawn()
        .expect("spawn launch 2");
    let pid2 = child2.id();

    let mut hwnd2 = std::ptr::null_mut();
    let mut cef_hwnd2 = std::ptr::null_mut();
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline {
        assert!(
            child2.try_wait().expect("poll 2").is_none(),
            "launch 2 exited early"
        );
        let log = std::fs::read_to_string(&stdout2_path).unwrap_or_default();
        if log.contains("GPUI window opened") {
            let parent = find_live_gpui_window_hwnd(pid2);
            let cef_child = find_cef_widget_child_hwnd(parent);
            if !parent.is_null()
                && !cef_child.is_null()
                && read_window_title(parent) == "History Step Two • Vetra"
            {
                hwnd2 = parent;
                cef_hwnd2 = cef_child;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        !hwnd2.is_null() && !cef_hwnd2.is_null(),
        "expected Launch 2 to restore active /step2 tab with live CEF child HWND"
    );

    for _ in 0..4 {
        unsafe {
            let _ = InvalidateRect(hwnd2, std::ptr::null(), 0);
            let _ = SendMessageW(hwnd2, WM_PAINT, 0, 0);
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    let cef_rect = child_rect_in_parent(hwnd2, cef_hwnd2).expect("Launch 2 CEF rect");
    let scale = (cef_rect.1 as f32 / 87.0).clamp(0.75, 4.0);
    let url_bar_y = (cef_rect.1 - (23.0 * scale).round() as i32).max(20);
    let back_lparam = pack_lparam((25.0 * scale).round() as i32, url_bar_y);
    let forward_lparam = pack_lparam((65.0 * scale).round() as i32, url_bar_y);
    let history_btn_lparam = pack_lparam((105.0 * scale).round() as i32, url_bar_y);
    let reload_lparam = pack_lparam((145.0 * scale).round() as i32, url_bar_y);

    let click_toolbar_and_wait = |lparam: isize, expected_title: &str| -> bool {
        unsafe {
            let _ = InvalidateRect(hwnd2, std::ptr::null(), 0);
            let _ = SendMessageW(hwnd2, WM_PAINT, 0, 0);
            let _ = PostMessageW(hwnd2, WM_LBUTTONDOWN, MK_LBUTTON_WPARAM, lparam);
            let _ = PostMessageW(hwnd2, WM_LBUTTONUP, 0, lparam);
        }
        let step_deadline = Instant::now() + Duration::from_secs(6);
        while Instant::now() < step_deadline {
            unsafe {
                let _ = InvalidateRect(hwnd2, std::ptr::null(), 0);
                let _ = SendMessageW(hwnd2, WM_PAINT, 0, 0);
            }
            if read_window_title(hwnd2) == expected_title {
                std::thread::sleep(Duration::from_millis(100));
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    };

    // 0. Wait for Launch 2 active tab restore flush: restoring /step2 must update timestamp in
    //    place without duplicating (still 4 entries, /untouched still absent).
    let mut history_after_launch2_restore = vetra_core::BrowsingHistory::new();
    let restore_flush_deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < restore_flush_deadline {
        unsafe {
            let _ = InvalidateRect(hwnd2, std::ptr::null(), 0);
            let _ = SendMessageW(hwnd2, WM_PAINT, 0, 0);
        }
        history_after_launch2_restore =
            vetra_core::BrowsingHistory::load_from_file(&profile_dir.join("history.cfg"));
        if history_after_launch2_restore.len() == 4
            && history_after_launch2_restore.entries()[0].visited_at_ms
                > saved_history_1.entries()[0].visited_at_ms
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    // Activate unloaded background Tab 1 (/untouched) -> now it loads and enters history at top!
    std::fs::write(
        profile_dir.join("init.js"),
        "vetra.tabs.activate(1);\nvetra.log(\"hist-activate-untouched-tab1\");\n",
    )
    .expect("write init.js activating unloaded tab 1");
    let mut loaded_untouched_tab = false;
    let untouched_deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < untouched_deadline {
        let log = std::fs::read_to_string(&stdout2_path).unwrap_or_default();
        if log.contains("hist-activate-untouched-tab1")
            && read_window_title(hwnd2) == "Untouched Background • Vetra"
        {
            loaded_untouched_tab = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let mut history_after_untouched_load = vetra_core::BrowsingHistory::new();
    let untouched_flush_deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < untouched_flush_deadline {
        unsafe {
            let _ = InvalidateRect(hwnd2, std::ptr::null(), 0);
            let _ = SendMessageW(hwnd2, WM_PAINT, 0, 0);
        }
        history_after_untouched_load =
            vetra_core::BrowsingHistory::load_from_file(&profile_dir.join("history.cfg"));
        if history_after_untouched_load
            .entries()
            .first()
            .is_some_and(|e| e.url == url_untouched && e.title == "Untouched Background")
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    // Switch back to already-loaded Tab 0 (/step2) and click Reload (#nav-reload): because
    // /untouched is now at the top of history, reloading /step2 must append a NEW /step2 entry
    // at the top (6 entries) while leaving the older /step2 entries below /untouched intact!
    std::fs::write(
        profile_dir.join("init.js"),
        "vetra.tabs.activate(0);\nvetra.log(\"hist-back-to-tab0-for-reload\");\n",
    )
    .expect("write init.js switching back to tab 0");
    let mut switched_back_tab0 = false;
    let tab0_deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < tab0_deadline {
        let log = std::fs::read_to_string(&stdout2_path).unwrap_or_default();
        if log.contains("hist-back-to-tab0-for-reload")
            && read_window_title(hwnd2) == "History Step Two • Vetra"
        {
            switched_back_tab0 = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    unsafe {
        let _ = InvalidateRect(hwnd2, std::ptr::null(), 0);
        let _ = SendMessageW(hwnd2, WM_PAINT, 0, 0);
        let _ = PostMessageW(hwnd2, WM_LBUTTONDOWN, MK_LBUTTON_WPARAM, reload_lparam);
        let _ = PostMessageW(hwnd2, WM_LBUTTONUP, 0, reload_lparam);
    }
    let mut history_after_live_reload = vetra_core::BrowsingHistory::new();
    let reload_flush_deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < reload_flush_deadline {
        unsafe {
            let _ = InvalidateRect(hwnd2, std::ptr::null(), 0);
            let _ = SendMessageW(hwnd2, WM_PAINT, 0, 0);
        }
        history_after_live_reload =
            vetra_core::BrowsingHistory::load_from_file(&profile_dir.join("history.cfg"));
        if history_after_live_reload.len() == 6
            && history_after_live_reload
                .entries()
                .first()
                .is_some_and(|e| e.url == url2)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let first_reload_top_ts = history_after_live_reload
        .entries()
        .first()
        .map(|e| e.visited_at_ms)
        .unwrap_or(0);

    // Clicking Reload (#nav-reload) a second consecutive time while /step2 is already at the top
    // must update the top entry's timestamp in place WITHOUT adding a 7th row!
    std::thread::sleep(Duration::from_millis(20));
    unsafe {
        let _ = InvalidateRect(hwnd2, std::ptr::null(), 0);
        let _ = SendMessageW(hwnd2, WM_PAINT, 0, 0);
        let _ = PostMessageW(hwnd2, WM_LBUTTONDOWN, MK_LBUTTON_WPARAM, reload_lparam);
        let _ = PostMessageW(hwnd2, WM_LBUTTONUP, 0, reload_lparam);
    }
    let mut history_after_consecutive_reload = vetra_core::BrowsingHistory::new();
    let reload2_flush_deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < reload2_flush_deadline {
        unsafe {
            let _ = InvalidateRect(hwnd2, std::ptr::null(), 0);
            let _ = SendMessageW(hwnd2, WM_PAINT, 0, 0);
        }
        history_after_consecutive_reload =
            vetra_core::BrowsingHistory::load_from_file(&profile_dir.join("history.cfg"));
        if history_after_consecutive_reload.len() == 6
            && history_after_consecutive_reload
                .entries()
                .first()
                .is_some_and(|e| e.url == url2 && e.visited_at_ms > first_reload_top_ts)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    // 1. Click Back (#nav-back): /step2 (idx 3) -> /step3 (idx 2) across restart!
    let back_to_step3 = click_toolbar_and_wait(back_lparam, "History Step Three • Vetra");
    // 2. Click Back (#nav-back) again: /step3 (idx 2) -> /step2 (idx 1) across restart!
    let back_to_step2 = click_toolbar_and_wait(back_lparam, "History Step Two • Vetra");
    // 3. Click Forward (#nav-forward): /step2 (idx 1) -> /step3 (idx 2) without CEF stack inversion!
    let forward_to_step3 = click_toolbar_and_wait(forward_lparam, "History Step Three • Vetra");
    // 4. Click optional History toolbar button (#nav-history): opens `vetra://history` tab!
    let opened_history_page = click_toolbar_and_wait(history_btn_lparam, "History • Vetra");
    let cef_hidden_on_history = find_cef_widget_child_hwnd(hwnd2).is_null();
    let saved_history_before_never =
        vetra_core::BrowsingHistory::load_from_file(&profile_dir.join("history.cfg"));

    // 5. Switch `history_retention = never`: global `history.cfg` is wiped and `session.cfg`
    //    omits `tab_nav` trails on disk, while live open Tab 0 STILL steps Back in memory!
    std::fs::write(
        profile_dir.join("settings.cfg"),
        "language = en\nauto_hide_tabs = false\nrestore_previous_tabs = true\nhistory_retention = never\nurl_bar_items = back, forward, history, reload, address_bar, menu\n",
    )
    .expect("write settings.cfg with history_retention = never");
    let never_reload_deadline = Instant::now() + Duration::from_secs(4);
    let mut reloaded_never_setting = false;
    while Instant::now() < never_reload_deadline {
        let log = std::fs::read_to_string(&stdout2_path).unwrap_or_default();
        if log.contains("Hot-reloaded settings.cfg") {
            reloaded_never_setting = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    std::fs::write(
        profile_dir.join("init.js"),
        "vetra.tabs.activate(0);\nvetra.log(\"hist-activated-tab0-under-never\");\n",
    )
    .expect("write init.js activating tab 0");
    let activate_deadline = Instant::now() + Duration::from_secs(5);
    let mut reactivated_tab0 = false;
    while Instant::now() < activate_deadline {
        let log = std::fs::read_to_string(&stdout2_path).unwrap_or_default();
        if log.contains("hist-activated-tab0-under-never")
            && read_window_title(hwnd2) == "History Step Three • Vetra"
        {
            reactivated_tab0 = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let back_in_ram_under_never =
        reactivated_tab0 && click_toolbar_and_wait(back_lparam, "History Step Two • Vetra");
    std::fs::write(profile_dir.join("init.js"), "// clean exit\n").expect("reset init.js");

    let clean2 = grace_close_or_kill(&mut child2, hwnd2);
    stop.store(true, Ordering::Relaxed);
    let _ = server_thread.join();

    let saved_history_2 =
        vetra_core::BrowsingHistory::load_from_file(&profile_dir.join("history.cfg"));
    let raw_session_2 =
        std::fs::read_to_string(profile_dir.join("session.cfg")).unwrap_or_default();
    let saved_session_2 =
        vetra_core::SavedSession::load_from_file(&profile_dir.join("session.cfg"))
            .expect("expected session.cfg after launch 2");

    let stdout1 = std::fs::read_to_string(&stdout1_path).unwrap_or_default();
    let stderr1 = std::fs::read_to_string(&stderr1_path).unwrap_or_default();
    let stdout2 = std::fs::read_to_string(&stdout2_path).unwrap_or_default();
    let stderr2 = std::fs::read_to_string(&stderr2_path).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&work_dir);

    assert!(
        ok_step2_first && ok_step2_dup && ok_step3 && ok_step2_revisit && clean1,
        "Launch 1 navigation steps or clean close failed\nSTDOUT1:\n{stdout1}\nSTDERR1:\n{stderr1}"
    );
    let hist1_urls: Vec<(&str, &str)> = saved_history_1
        .entries()
        .iter()
        .map(|e| (e.url.as_str(), e.title.as_str()))
        .collect();
    assert_eq!(
        hist1_urls,
        vec![
            (url2.as_str(), "History Step Two"),
            (url3.as_str(), "History Step Three"),
            (url2.as_str(), "History Step Two"),
            (url1.as_str(), "History Step One"),
        ],
        "expected history.cfg to record loaded restored active tab (/step1), skip unloaded background tab (/untouched), collapse consecutive /step2, and keep /step2 -> /step3 -> /step2"
    );
    assert_eq!(saved_session_1.tabs.len(), 2);
    let saved_tab0 = &saved_session_1.tabs[0];
    let saved_nav_urls: Vec<&str> = saved_tab0.history.iter().map(|h| h.url.as_str()).collect();
    assert_eq!(
        saved_nav_urls,
        vec![url1.as_str(), url2.as_str(), url3.as_str(), url2.as_str()],
        "expected session.cfg to persist full 4-step per-tab navigation stack"
    );
    assert_eq!(saved_tab0.history_index, 3);

    assert_eq!(
        history_after_launch2_restore.len(),
        4,
        "expected restoring active /step2 on Launch 2 to update timestamp without duplicating"
    );
    assert!(
        loaded_untouched_tab
            && history_after_untouched_load
                .entries()
                .iter()
                .map(|e| e.url.as_str())
                .collect::<Vec<_>>()
                == vec![
                    url_untouched.as_str(),
                    url2.as_str(),
                    url3.as_str(),
                    url2.as_str(),
                    url1.as_str(),
                ],
        "expected activating unloaded background tab (/untouched) to load and record it in history (loaded={loaded_untouched_tab}, entries={:?})",
        history_after_untouched_load.entries()
    );
    assert!(
        switched_back_tab0
            && history_after_live_reload
                .entries()
                .iter()
                .map(|e| e.url.as_str())
                .collect::<Vec<_>>()
                == vec![
                    url2.as_str(),
                    url_untouched.as_str(),
                    url2.as_str(),
                    url3.as_str(),
                    url2.as_str(),
                    url1.as_str(),
                ],
        "expected clicking #nav-reload on live Tab 0 (/step2) after /untouched to append a new top /step2 entry while keeping older /step2 entries below /untouched (switched={switched_back_tab0}, entries={:?})",
        history_after_live_reload.entries()
    );
    assert!(
        history_after_consecutive_reload.len() == 6
            && history_after_consecutive_reload
                .entries()
                .first()
                .is_some_and(|e| e.url == url2 && e.visited_at_ms > first_reload_top_ts),
        "expected consecutive #nav-reload while /step2 is already on top to update timestamp in place without adding a 7th row (first_ts={first_reload_top_ts}, entries={:?})",
        history_after_consecutive_reload.entries()
    );

    assert!(
        back_to_step3 && back_to_step2 && forward_to_step3,
        "expected #nav-back x2 and #nav-forward after browser restart to step through restored stack (back3={back_to_step3}, back2={back_to_step2}, fwd3={forward_to_step3})\nSTDOUT2:\n{stdout2}\nSTDERR2:\n{stderr2}"
    );
    assert!(
        opened_history_page && cef_hidden_on_history,
        "expected #nav-history toolbar button to open vetra://history and hide CEF child HWND (opened={opened_history_page}, hidden={cef_hidden_on_history})\nSTDOUT2:\n{stdout2}\nSTDERR2:\n{stderr2}"
    );
    assert!(
        !saved_history_before_never
            .entries()
            .iter()
            .any(|e| e.url.starts_with("vetra://")),
        "internal vetra://history page must never be recorded into history.cfg"
    );
    assert!(
        reloaded_never_setting && back_in_ram_under_never,
        "expected switching to history_retention=never to keep live in-memory Back working in open Tab 0 (reloaded={reloaded_never_setting}, reactivated={reactivated_tab0}, back_in_ram={back_in_ram_under_never})\nSTDOUT2:\n{stdout2}\nSTDERR2:\n{stderr2}"
    );
    assert!(
        saved_history_2.is_empty(),
        "expected history_retention=never to clear history.cfg on disk"
    );
    let saved2_urls: Vec<&str> = saved_session_2
        .tabs
        .iter()
        .map(|t| t.url.as_str())
        .collect();
    assert_eq!(
        saved2_urls,
        vec![url2.as_str(), url_untouched.as_str(), "vetra://history"],
        "expected session.cfg under history_retention=never to preserve open tabs' current URLs"
    );
    assert!(
        !saved_session_2.has_tab_history() && !raw_session_2.contains("tab_nav"),
        "expected session.cfg under history_retention=never to strip all per-tab Back/Forward chains:\n{raw_session_2}"
    );
    assert!(
        clean2,
        "Launch 2 hung or failed on clean WM_CLOSE exit\nSTDOUT2:\n{stdout2}\nSTDERR2:\n{stderr2}"
    );
    for (label, out, err) in [
        ("launch1", &stdout1, &stderr1),
        ("launch2", &stdout2, &stderr2),
    ] {
        assert!(
            !out.contains("RefCell")
                && !err.contains("RefCell")
                && !err.contains("panicked")
                && !err.contains("FATAL"),
            "{label} emitted unexpected panic/RefCell/FATAL:\nSTDOUT:\n{out}\nSTDERR:\n{err}"
        );
    }
}
