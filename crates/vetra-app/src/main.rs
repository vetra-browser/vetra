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
use vetra_core::AppSettings;
use vetra_engine::{StubEngine, WebEngine};
use vetra_ui::{AppConfig, run_app};

const DEFAULT_THEME_CSS: &str = include_str!("../../../assets/default_theme.css");
const DEFAULT_INIT_JS: &str = include_str!("../../../assets/default_init.js");

fn ensure_profile_files(profile_dir: &Path) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
    let _ = std::fs::create_dir_all(profile_dir);
    let theme_path = profile_dir.join("theme.css");
    let script_path = profile_dir.join("init.js");
    let settings_path = profile_dir.join("settings.cfg");
    let session_path = profile_dir.join("session.cfg");

    if !theme_path.exists() {
        let _ = std::fs::write(&theme_path, DEFAULT_THEME_CSS);
    }
    if !script_path.exists() {
        let _ = std::fs::write(&script_path, DEFAULT_INIT_JS);
    }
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

    let profile_dir = std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("profile");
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
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| "vetra=info,warn".into());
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
