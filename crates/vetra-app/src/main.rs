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
    let _ = std::fs::create_dir_all(profile_dir);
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

fn main() {
    #[cfg(all(feature = "cef", target_os = "linux"))]
    vetra_engine_cef::ensure_linux_system_ffmpeg();

    #[cfg(feature = "cef")]
    if let Some(exit_code) = vetra_engine_cef::try_execute_subprocess() {
        std::process::exit(exit_code);
    }

    let profile_dir = default_profile_dir();
    let (theme_path, script_path, settings_path, session_path) = ensure_profile_files(&profile_dir);
    let log_path = profile_dir.join("vetra.log");
    init_logging(&log_path);

    #[cfg(all(feature = "cef", target_os = "linux"))]
    if let Ok(active_ffmpeg) =
        std::env::var(vetra_engine_cef::linux_ffmpeg::ENV_ACTIVE_SYSTEM_FFMPEG)
    {
        debug!(path = %active_ffmpeg, "Activated compatible system libffmpeg.so for H.264/AAC decoding");
    }

    let engine: Box<dyn WebEngine> = build_engine(&profile_dir);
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
            initial_urls: vec![
                "https://example.com".to_string(),
                "https://www.rust-lang.org".to_string(),
            ],
        },
    );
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
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(Mutex::new(file))
        });
    tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer())
        .with(file_layer)
        .init();
    if let Some(invalid) = resolved.invalid_vetra_log {
        tracing::warn!(
            vetra_log = %invalid,
            "Unrecognized VETRA_LOG value; expected trace, debug, info, warn, error, or off"
        );
    }
}

fn build_engine(profile_dir: &Path) -> Box<dyn WebEngine> {
    #[cfg(feature = "cef")]
    {
        if std::env::var("VETRA_ENGINE").as_deref() != Ok("stub") {
            let cache_dir = profile_dir.join("cef_cache");
            match vetra_engine_cef::CefEngine::new(Some(&cache_dir)) {
                Ok(cef) => return Box::new(cef),
                Err(err) => {
                    warn!(%err, "Falling back to StubEngine");
                }
            }
        }
    }
    let _ = profile_dir;
    Box::new(StubEngine::default())
}
