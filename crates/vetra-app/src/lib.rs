use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
#[cfg(all(feature = "cef", target_os = "linux"))]
use tracing::debug;
use tracing::info;
#[cfg(feature = "cef")]
use tracing::warn;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use vetra_core::{
    AppSettings, DEFAULT_LOG_FILTER, default_profile_dir, ensure_user_script_file,
    ensure_user_theme_file, resolve_log_filter,
};
use vetra_engine::{StubEngine, WebEngine};
use vetra_ui::{AppConfig, run_app};

fn ensure_profile_files(profile_dir: &Path) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
    let _ = vetra_core::ensure_private_dir(profile_dir);
    let theme_path = profile_dir.join("theme.css");
    let script_path = profile_dir.join("init.js");
    let settings_path = profile_dir.join("settings.cfg");
    let session_path = profile_dir.join("session.cfg");

    let _ = ensure_user_theme_file(&theme_path);
    let _ = ensure_user_script_file(&script_path);
    if !settings_path.exists() {
        let _ = AppSettings::default().save_to_file(&settings_path);
    }
    (theme_path, script_path, settings_path, session_path)
}

pub fn run_vetra(sandbox_info: *mut u8) -> i32 {
    #[cfg(all(feature = "cef", target_os = "linux"))]
    vetra_engine_cef::ensure_linux_system_ffmpeg();

    #[cfg(feature = "cef")]
    if let Some(exit_code) = vetra_engine_cef::try_execute_subprocess_with_sandbox(sandbox_info) {
        return exit_code;
    }

    let profile_dir = default_profile_dir();
    let waited_for_previous_shutdown =
        vetra_core::wait_for_profile_shutdown(&profile_dir, std::time::Duration::from_secs(6));
    let (theme_path, script_path, settings_path, session_path) = ensure_profile_files(&profile_dir);
    let log_path = profile_dir.join("vetra.log");
    init_logging(&log_path);
    if waited_for_previous_shutdown {
        tracing::debug!(
            profile = %profile_dir.display(),
            "Waited for exiting Vetra instance to finish background profile shutdown"
        );
    }

    #[cfg(all(feature = "cef", target_os = "linux"))]
    if let Ok(active_ffmpeg) =
        std::env::var(vetra_engine_cef::linux_ffmpeg::ENV_ACTIVE_SYSTEM_FFMPEG)
    {
        debug!(path = %active_ffmpeg, "Activated compatible system libffmpeg.so for H.264/AAC decoding");
    }

    let Some(engine) = build_engine(&profile_dir, sandbox_info) else {
        info!("Another Vetra instance is already running for this profile; exiting");
        return 0;
    };
    info!(
        backend = engine.backend_name(),
        theme = %theme_path.display(),
        script = %script_path.display(),
        settings = %settings_path.display(),
        session = %session_path.display(),
        log = %log_path.display(),
        "Starting Vetra MVP v0.1"
    );

    run_app(
        engine,
        AppConfig {
            theme_path,
            script_path,
            settings_path,
            session_path,
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            initial_urls: vec![vetra_core::InternalPage::NewTab.url().to_string()],
        },
    );
    0
}

/// Entry point invoked by the Windows Chromium sandbox bootstrap launcher (`vetra.exe`).
///
/// # Safety
/// `sandbox_info` must be either null or a valid Chromium `CefSandboxInfo` pointer provided by the
/// CEF bootstrap launcher for the duration of the process.
#[cfg(target_os = "windows")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RunWinMain(
    _h_instance: *mut std::ffi::c_void,
    _lp_cmd_line: *mut u16,
    _n_cmd_show: std::ffi::c_int,
    sandbox_info: *mut std::ffi::c_void,
    _version_info: *mut std::ffi::c_void,
) -> std::ffi::c_int {
    run_vetra(sandbox_info.cast::<u8>())
}

/// Console entry point invoked by the Windows Chromium sandbox bootstrap launcher.
///
/// # Safety
/// `sandbox_info` must be either null or a valid Chromium `CefSandboxInfo` pointer provided by the
/// CEF bootstrap launcher for the duration of the process.
#[cfg(target_os = "windows")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RunConsoleMain(
    _argc: std::ffi::c_int,
    _argv: *mut *mut std::ffi::c_char,
    sandbox_info: *mut std::ffi::c_void,
    _version_info: *mut std::ffi::c_void,
) -> std::ffi::c_int {
    run_vetra(sandbox_info.cast::<u8>())
}

fn init_logging(log_path: &Path) {
    let vetra_log = std::env::var("VETRA_LOG").ok();
    let rust_log = std::env::var("RUST_LOG").ok();
    let resolved = resolve_log_filter(vetra_log.as_deref(), rust_log.as_deref());
    let filter = tracing_subscriber::EnvFilter::try_new(&resolved.directive)
        .unwrap_or_else(|_| DEFAULT_LOG_FILTER.into());
    let file_layer = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(log_path)
        .ok()
        .map(|file| {
            let _ = vetra_core::restrict_file_permissions(log_path);
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(Mutex::new(file))
        });
    tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer())
        .with(file_layer)
        .init();
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info.location().map_or_else(
            || "<unknown>".to_string(),
            |l| format!("{}:{}:{}", l.file(), l.line(), l.column()),
        );
        let payload = info
            .payload()
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| info.payload().downcast_ref::<String>().map(String::as_str))
            .unwrap_or("<non-string panic payload>");
        let backtrace = std::backtrace::Backtrace::capture();
        tracing::error!(
            location = %location,
            panic = %payload,
            backtrace = %backtrace,
            "Unhandled panic"
        );
        prev_hook(info);
    }));
    if let Some(invalid) = resolved.invalid_vetra_log {
        tracing::warn!(
            vetra_log = %invalid,
            "Unrecognized VETRA_LOG value; expected trace, debug, info, warn, error, or off"
        );
    }
}

#[cfg_attr(
    not(feature = "cef"),
    expect(
        clippy::unnecessary_wraps,
        reason = "CEF feature path returns None when another instance already owns the profile"
    )
)]
fn build_engine(profile_dir: &Path, sandbox_info: *mut u8) -> Option<Box<dyn WebEngine>> {
    #[cfg(feature = "cef")]
    {
        if std::env::var("VETRA_ENGINE").as_deref() != Ok("stub") {
            let cache_dir = profile_dir.join("cef_cache");
            match vetra_engine_cef::CefEngine::new_with_sandbox(Some(&cache_dir), sandbox_info) {
                Ok(cef) => return Some(Box::new(cef)),
                Err(vetra_engine::EngineError::AlreadyRunning) => return None,
                Err(err) => {
                    warn!(%err, "Falling back to StubEngine");
                }
            }
        }
    }
    let _ = (profile_dir, sandbox_info);
    Some(Box::new(StubEngine::default()))
}
