//! Workspace `[patch.crates-io]` replacement for `download-cef` (`3.0.1`).
//!
//! Official Spotify CDN CEF builds (`cef-builds.spotifycdn.com`) compile Chromium with
//! `proprietary_codecs=false`, stripping H.264 (`avc1`), AAC (`mp4a`), and HEVC (`hvc1`/`hev1`)
//! support at compile time and breaking MSE playback on sites like Twitch (`Error #4000`).
//!
//! By default, this crate resolves audited patent-clean minimal CEF distributions built with
//! `proprietary_codecs=true` and `ffmpeg_branding="Chromium"` (OS media decoders on Windows/macOS
//! and swappable component `libffmpeg.so` on Linux) against git-pinned SHA-256 checksums
//! (`PINNED_CEF_RELEASES`), refusing unpinned CEF upgrades until audited per `AGENTS.md`, and
//! caches verified `.tar.bz2` archives in the user's local OS cache directory
//! (`%LOCALAPPDATA%\Vetra\cef-cache` on Windows).

#![allow(clippy::result_large_err)]

use bzip2::bufread::BzDecoder;
use clap::ValueEnum;
use fs_err::File;
use regex::Regex;
use semver::Version;
use serde::{Deserialize, Serialize};
use sha1_smol::Sha1;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    env,
    fmt::{self, Display, Write as _},
    io::{self, BufReader, IsTerminal, Read, Write},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    thread,
    time::Duration,
};
use thiserror::Error;

const USER_AGENT: &str = "vetra-download-cef/3.0.1";
const MAX_INDEX_BYTES: u64 = 32 * 1024 * 1024;
const CACHED_GITHUB_INDEX_FILE: &str = "cef-builds-index.json";

/// Default first-party GitHub `<owner>/<repo>` hosting Vetra's official patent-clean minimal CEF
/// distributions built from upstream `chromiumembedded/cef` with `proprietary_codecs=true`,
/// `ffmpeg_branding="Chromium"`, and GitHub SLSA build provenance attestations.
///
/// Can be overridden via `VETRA_CEF_GITHUB_REPO=<owner>/<repo>` at build time for testing.
pub const DEFAULT_CEF_GITHUB_REPO: &str = "vetra-browser/cef-builds";

/// Default GitHub Releases API endpoint corresponding to [`DEFAULT_CEF_GITHUB_REPO`].
pub const DEFAULT_CDN_URL: &str =
    "https://api.github.com/repos/vetra-browser/cef-builds/releases?per_page=30";

/// Upstream patent-free Spotify CDN URL (retained for explicit `CEF_DOWNLOAD_URL` overrides).
pub const SPOTIFY_CDN_URL: &str = "https://cef-builds.spotifycdn.com";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PinnedCefAsset {
    pub platform: &'static str,
    pub sha256: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PinnedCefRelease {
    /// Short CEF version prefix matched against `cef-dll-sys` build metadata (e.g. `"158.0.7"`).
    pub short_version: &'static str,
    /// Full upstream CEF version stem used in archive filenames (e.g. `"158.0.7+g8900448+chromium-158.0.8127.108"`).
    pub full_version: &'static str,
    /// GitHub Release tag hosting the assets (equals `full_version` for revision 1, or `<full_version>-r<N>` for patch rebuilds).
    pub release_tag: &'static str,
    /// Public CI build provenance audited before pinning this release.
    pub audited_ci_run: &'static str,
    pub assets: &'static [PinnedCefAsset],
}

/// Git-pinned cryptographic checksums for audited patent-clean CEF releases.
///
/// Whenever `cef` / `cef-dll-sys` is bumped in `Cargo.toml`, builds fail closed with
/// [`Error::UnpinnedCefVersion`] until the new upstream CI build is audited and added here
/// following the "CEF Upgrade, Checksum Pinning & Self-Hosting Procedure" in `AGENTS.md`.
pub const PINNED_CEF_RELEASES: &[PinnedCefRelease] = &[PinnedCefRelease {
    short_version: "158.0.7",
    full_version: "158.0.7+g8900448+chromium-158.0.8127.108",
    release_tag: "158.0.7+g8900448+chromium-158.0.8127.108-r2",
    audited_ci_run: "https://github.com/vetra-browser/cef-builds/actions/runs/50740697793 (commit 787db34), https://github.com/vetra-browser/cef-builds/actions/runs/50902257917 (commit 97fa87c)",
    assets: &[
        PinnedCefAsset {
            platform: "windows64",
            sha256: "5c3465bce753e882a1aa8f79066d2b85043c5c488b189e6f0f4ae119f077c3d8",
        },
        PinnedCefAsset {
            platform: "windowsarm64",
            sha256: "7bb071a3a0408a18d54634191992d9dbfd32a8a3f35b256cff49def8ec29db25",
        },
        PinnedCefAsset {
            platform: "linux64",
            sha256: "2408fcb9bb4f31721406c2c6ac0e52a0784e31345cac88f07d84f090d3d4c556",
        },
        PinnedCefAsset {
            platform: "linuxarm64",
            sha256: "99967aa139def90a079c92cf450ea0ccdd9fc5eb2bd3573a731837bf07cdbea5",
        },
        PinnedCefAsset {
            platform: "macosarm64",
            sha256: "81f3c6a7bd5bfd7bcb421b52cf119d1c0f216715e60b459e35d5ba33b9146dca",
        },
        PinnedCefAsset {
            platform: "macosx64",
            sha256: "3057ce47d3fa17bc2407df3b73aeeff8373701c96ac5d0e31461693336a80f40",
        },
    ],
}];

#[derive(Debug, Error)]
pub enum Error {
    #[error("Unsupported target triplet: {0}")]
    UnsupportedTarget(String),
    #[error("HTTP request error: {0}")]
    Request(#[from] ureq::Error),
    #[error("Invalid version: {0}")]
    InvalidVersion(#[from] semver::Error),
    #[error("Version not found: {0}")]
    VersionNotFound(String),
    #[error("Missing Content-Length header")]
    MissingContentLength,
    #[error("Opaque Content-Length header: {0}")]
    OpaqueContentLength(#[from] ureq::http::header::ToStrError),
    #[error("Invalid Content-Length header: {0}")]
    InvalidContentLength(String),
    #[error("File I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Unexpected file size: downloaded {downloaded} expected {expected}")]
    UnexpectedFileSize { downloaded: u64, expected: u64 },
    #[error("Bad archive hash: {0}")]
    CorruptedFile(String),
    #[error("Missing cryptographic checksum for archive: {0}")]
    MissingChecksum(String),
    #[error("Stock CEF archive at {0} was built without proprietary codecs (H.264/AAC/HEVC)")]
    MissingProprietaryCodecs(String),
    #[error(
        "CEF version {0} is not pinned in crates/download-cef/src/lib.rs (PINNED_CEF_RELEASES). \
         Follow the 'CEF Upgrade, Checksum Pinning & Self-Hosting Procedure' in AGENTS.md to \
         audit the upstream CI build and pin its SHA-256 hashes (or set \
         VETRA_ALLOW_UNPINNED_CEF=1 only for temporary local testing)"
    )]
    UnpinnedCefVersion(String),
    #[error(
        "Pinned SHA-256 mismatch at {location}: archive has {actual}, expected git-pinned {expected}"
    )]
    PinnedHashMismatch {
        location: String,
        expected: String,
        actual: String,
    },
    #[error("Invalid VETRA_CEF_GITHUB_REPO slug '{0}' (expected '<owner>/<repo>')")]
    InvalidGithubRepo(String),
    #[error("Invalid archive file path: {0}")]
    InvalidArchiveFile(String),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error(
        "Unexpected archive version: location: {location} archive {archive} expected {expected}"
    )]
    VersionMismatch {
        location: String,
        archive: String,
        expected: String,
    },
    #[error("Invalid regex pattern: {0}")]
    InvalidRegexPattern(#[from] regex::Error),
    #[error("Failed to install CEF via Nix: {0}")]
    NixFailed(std::process::ExitStatus),
}

pub type Result<T> = std::result::Result<T, Error>;

pub const LINUX_TARGETS: &[&str] = &[
    "x86_64-unknown-linux-gnu",
    "arm-unknown-linux-gnueabi",
    "aarch64-unknown-linux-gnu",
];

pub const MACOS_TARGETS: &[&str] = &["aarch64-apple-darwin", "x86_64-apple-darwin"];

pub const WINDOWS_TARGETS: &[&str] = &[
    "x86_64-pc-windows-msvc",
    "aarch64-pc-windows-msvc",
    "i686-pc-windows-msvc",
];

fn requires_proprietary_codecs() -> bool {
    env::var("CEF_DOWNLOAD_URL").is_err() && env::var("VETRA_ALLOW_STOCK_CEF").as_deref() != Ok("1")
}

fn requires_pinned_sha256() -> bool {
    requires_proprietary_codecs() && env::var("VETRA_ALLOW_UNPINNED_CEF").as_deref() != Ok("1")
}

pub fn configured_github_repo() -> Result<String> {
    let raw = match env::var("VETRA_CEF_GITHUB_REPO") {
        Ok(val) if !val.trim().is_empty() => val,
        _ => return Ok(DEFAULT_CEF_GITHUB_REPO.to_string()),
    };
    let slug = raw.trim();
    let valid_part = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    match slug.split_once('/') {
        Some((owner, repo)) if !repo.contains('/') && valid_part(owner) && valid_part(repo) => {
            Ok(slug.to_string())
        }
        _ => Err(Error::InvalidGithubRepo(slug.to_string())),
    }
}

pub fn lookup_pinned_release(cef_version: &str) -> Option<&'static PinnedCefRelease> {
    PINNED_CEF_RELEASES.iter().find(|rel| {
        rel.short_version == cef_version
            || rel.full_version == cef_version
            || cef_version
                .strip_prefix(rel.short_version)
                .is_some_and(|rest| rest.starts_with('+'))
    })
}

pub fn lookup_pinned_sha256(cef_version: &str, platform_name: &str) -> Option<&'static str> {
    let rel = lookup_pinned_release(cef_version)?;
    rel.assets
        .iter()
        .find(|asset| asset.platform == platform_name)
        .map(|asset| asset.sha256)
}

fn parse_minimal_archive_name(file_name: &str) -> Option<(&str, &str)> {
    let without_prefix = file_name.strip_prefix("cef_binary_")?;
    let stem = without_prefix.strip_suffix("_minimal.tar.bz2")?;
    stem.rsplit_once('_')
}

fn github_release_asset_download_url(repo: &str, tag: &str, file_name: &str) -> String {
    let encoded_tag = tag.replace('+', "%2B");
    let encoded_file = file_name.replace('+', "%2B");
    format!("https://github.com/{repo}/releases/download/{encoded_tag}/{encoded_file}")
}

/// Persistent local SSD cache directory for downloaded CEF `.tar.bz2` archives so `debug`/`release`
/// builds and `cargo clean` reuse verified archives without re-downloading ~180 MB.
pub fn default_archive_cache_dir() -> Option<PathBuf> {
    if let Some(custom) = env::var_os("VETRA_CEF_CACHE_DIR")
        && !custom.is_empty()
    {
        return Some(PathBuf::from(custom));
    }

    #[cfg(target_os = "windows")]
    {
        env::var_os("LOCALAPPDATA").map(|dir| PathBuf::from(dir).join("Vetra").join("cef-cache"))
    }
    #[cfg(target_os = "macos")]
    {
        env::var_os("HOME").map(|home| {
            PathBuf::from(home)
                .join("Library")
                .join("Caches")
                .join("Vetra")
                .join("cef-cache")
        })
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))
            .map(|dir| dir.join("vetra").join("cef-cache"))
    }
}

fn evict_stale_extraction_if_needed(cef_dir: &Path, require_pinned: bool) {
    let archive_meta = cef_dir.join("archive.json");
    if !cef_dir.is_dir() || !archive_meta.is_file() {
        return;
    }
    let Ok(file) = File::open(&archive_meta) else {
        return;
    };
    let Ok(meta) = serde_json::from_reader::<_, CefFile>(file) else {
        return;
    };
    if meta.proprietary_codecs != Some(true) {
        let _ = fs_err::remove_dir_all(cef_dir);
        return;
    }
    if require_pinned
        && let Some((full_ver, platform_name)) = parse_minimal_archive_name(&meta.name)
        && let Some(expected_sha) = lookup_pinned_sha256(full_ver, platform_name)
    {
        let actual_sha = meta.sha256.as_deref().and_then(normalize_sha256_hex);
        if actual_sha.as_deref() != Some(expected_sha) {
            let _ = fs_err::remove_dir_all(cef_dir);
        }
    }
}

fn evict_stale_stock_cef_in_build_env(cef_version: &str) {
    if env::var("CARGO_PKG_NAME").as_deref() == Ok("cef-dll-sys") {
        println!("cargo::rerun-if-env-changed=CEF_DOWNLOAD_URL");
        println!("cargo::rerun-if-env-changed=VETRA_CEF_GITHUB_REPO");
        println!("cargo::rerun-if-env-changed=VETRA_CEF_CACHE_DIR");
        println!("cargo::rerun-if-env-changed=VETRA_ALLOW_UNPINNED_CEF");
        println!("cargo::rerun-if-env-changed=VETRA_ALLOW_STOCK_CEF");
    }
    if !requires_proprietary_codecs() {
        return;
    }
    if env::var("CARGO_PKG_NAME").as_deref() != Ok("cef-dll-sys") {
        return;
    }
    let Ok(target) = env::var("TARGET") else {
        return;
    };
    let Ok(os_arch) = OsAndArch::try_from(target.as_str()) else {
        return;
    };
    let dir_name = os_arch.to_string();
    let require_pinned = requires_pinned_sha256();

    if let Some(out_dir) = env::var_os("OUT_DIR") {
        evict_stale_extraction_if_needed(&PathBuf::from(out_dir).join(&dir_name), require_pinned);
    }
    if let Some(cef_path) = env::var_os("CEF_PATH") {
        let root = PathBuf::from(cef_path);
        evict_stale_extraction_if_needed(&root.join(cef_version).join(&dir_name), require_pinned);
    }
}

pub fn default_version(version: &str) -> String {
    let resolved = unwrap_cef_version(version).unwrap_or_else(|_| version.to_string());
    evict_stale_stock_cef_in_build_env(&resolved);
    resolved
}

fn unwrap_cef_version(version: &str) -> Result<String> {
    static VERSIONS: OnceLock<Mutex<HashMap<Version, String>>> = OnceLock::new();
    let mut versions = VERSIONS
        .get_or_init(Default::default)
        .lock()
        .expect("Lock error");
    Ok(versions
        .entry(Version::parse(version)?)
        .or_insert_with_key(|v| {
            if v.build.is_empty() {
                version.to_string()
            } else {
                v.build.to_string()
            }
        })
        .clone())
}

pub fn check_archive_json(version: &str, location: &str) -> Result<()> {
    check_archive_json_with_policy(
        version,
        location,
        requires_proprietary_codecs(),
        requires_pinned_sha256(),
    )
}

fn check_archive_json_with_policy(
    version: &str,
    location: &str,
    require_codecs: bool,
    require_pinned: bool,
) -> Result<()> {
    let expected_raw = unwrap_cef_version(version)?;
    let expected = Version::parse(&expected_raw)?;

    static PATTERN: OnceLock<core::result::Result<Regex, regex::Error>> = OnceLock::new();
    let pattern = PATTERN
        .get_or_init(|| Regex::new(r"^cef_binary_([^+]+)(:?\+.+)?$"))
        .as_ref()
        .map_err(Clone::clone)?;
    let archive_json: CefFile = serde_json::from_reader(File::open(archive_json_path(location))?)?;
    let archive_version = pattern.replace(&archive_json.name, "$1");
    let archive = Version::parse(&archive_version)?;

    if archive > expected {
        return Err(Error::VersionMismatch {
            location: location.to_string(),
            expected: expected.to_string(),
            archive: archive.to_string(),
        });
    }

    if require_codecs && archive_json.proprietary_codecs != Some(true) {
        return Err(Error::MissingProprietaryCodecs(location.to_string()));
    }

    if require_pinned {
        if lookup_pinned_release(&expected_raw).is_none() {
            return Err(Error::UnpinnedCefVersion(expected_raw));
        }
        let Some((full_ver, platform_name)) = parse_minimal_archive_name(&archive_json.name) else {
            return Err(Error::InvalidArchiveFile(archive_json.name));
        };
        let Some(expected_sha) = lookup_pinned_sha256(full_ver, platform_name) else {
            return Err(Error::UnpinnedCefVersion(full_ver.to_string()));
        };
        let actual_sha = archive_json
            .sha256
            .as_deref()
            .and_then(normalize_sha256_hex)
            .unwrap_or_else(|| "<missing>".to_string());
        if actual_sha != expected_sha {
            return Err(Error::PinnedHashMismatch {
                location: location.to_string(),
                expected: expected_sha.to_string(),
                actual: actual_sha,
            });
        }
    }

    Ok(())
}

fn archive_json_path<P>(location: P) -> PathBuf
where
    P: AsRef<Path>,
{
    let location = location.as_ref().join("archive.json");
    std::path::absolute(&location).unwrap_or(location)
}

pub fn default_download_url() -> String {
    if let Ok(custom) = env::var("CEF_DOWNLOAD_URL") {
        return custom;
    }
    if let Ok(repo) = configured_github_repo()
        && repo != DEFAULT_CEF_GITHUB_REPO
    {
        return format!("https://api.github.com/repos/{repo}/releases?per_page=30");
    }
    DEFAULT_CDN_URL.to_owned()
}

fn is_github_releases_api_url(url: &str) -> bool {
    let path_part = url.split('?').next().unwrap_or(url).trim_end_matches('/');
    path_part.ends_with("/releases")
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    Stable,
    Beta,
}

impl Display for Channel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Channel::Stable => write!(f, "stable"),
            Channel::Beta => write!(f, "beta"),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, Default)]
pub struct CefIndex {
    pub macosarm64: CefPlatform,
    pub macosx64: CefPlatform,
    pub windows64: CefPlatform,
    pub windowsarm64: CefPlatform,
    pub windows32: CefPlatform,
    pub linux64: CefPlatform,
    pub linuxarm64: CefPlatform,
    pub linuxarm: CefPlatform,
}

#[derive(Deserialize)]
struct GithubRelease {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<GithubReleaseAsset>,
}

fn parse_release_tag_revision(tag_name: &str) -> u32 {
    tag_name
        .rsplit_once("-r")
        .and_then(|(_, rev)| rev.parse::<u32>().ok())
        .unwrap_or(1)
}

#[derive(Deserialize)]
struct GithubReleaseAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    digest: Option<String>,
}

fn normalize_sha256_hex(raw: &str) -> Option<String> {
    let candidate = raw.trim();
    let hex = candidate.strip_prefix("sha256:").unwrap_or(candidate);
    if hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(hex.to_ascii_lowercase())
    } else {
        None
    }
}

fn fetch_sha256_sidecar(url: &str) -> Result<Option<String>> {
    let text = ureq::get(url)
        .header("User-Agent", USER_AGENT)
        .call()?
        .into_body()
        .with_config()
        .limit(4096)
        .read_to_string()?;
    let first_token = text.split_whitespace().next().unwrap_or("");
    Ok(normalize_sha256_hex(first_token))
}

impl CefIndex {
    pub fn download() -> Result<Self> {
        Self::download_from(&default_download_url())
    }

    pub fn download_from(url: &str) -> Result<Self> {
        if requires_pinned_sha256() && is_github_releases_api_url(url) {
            let repo = configured_github_repo()?;
            return Ok(Self::from_pinned_releases(&repo));
        }
        if is_github_releases_api_url(url) {
            Self::download_from_github_releases(url)
        } else {
            Ok(
                ureq::get(&format!("{}/index.json", url.trim_end_matches('/')))
                    .header("User-Agent", USER_AGENT)
                    .call()?
                    .into_body()
                    .with_config()
                    .limit(MAX_INDEX_BYTES)
                    .read_json()?,
            )
        }
    }

    /// Builds a deterministic offline [`CefIndex`] strictly from [`PINNED_CEF_RELEASES`],
    /// avoiding unauthenticated `api.github.com` rate limits and rejecting any unpinned
    /// CEF upgrade until audited.
    pub fn from_pinned_releases(github_repo: &str) -> Self {
        Self::from_pinned_releases_slice(github_repo, PINNED_CEF_RELEASES)
    }

    fn from_pinned_releases_slice(github_repo: &str, releases: &[PinnedCefRelease]) -> Self {
        let mut index = Self {
            macosarm64: CefPlatform::pinned_empty(),
            macosx64: CefPlatform::pinned_empty(),
            windows64: CefPlatform::pinned_empty(),
            windowsarm64: CefPlatform::pinned_empty(),
            windows32: CefPlatform::pinned_empty(),
            linux64: CefPlatform::pinned_empty(),
            linuxarm64: CefPlatform::pinned_empty(),
            linuxarm: CefPlatform::pinned_empty(),
        };

        for release in releases {
            for asset in release.assets {
                let target_platform = match asset.platform {
                    "macosarm64" => &mut index.macosarm64,
                    "macosx64" => &mut index.macosx64,
                    "windows64" => &mut index.windows64,
                    "windowsarm64" => &mut index.windowsarm64,
                    "windows32" => &mut index.windows32,
                    "linux64" => &mut index.linux64,
                    "linuxarm64" => &mut index.linuxarm64,
                    "linuxarm" => &mut index.linuxarm,
                    _ => continue,
                };
                let file_name = format!(
                    "cef_binary_{}_{}_minimal.tar.bz2",
                    release.full_version, asset.platform
                );
                let download_url =
                    github_release_asset_download_url(github_repo, release.release_tag, &file_name);
                target_platform.versions.push(CefVersion {
                    channel: Channel::Stable,
                    cef_version: release.full_version.to_string(),
                    files: vec![CefFile {
                        file_type: "minimal".to_string(),
                        name: file_name,
                        sha1: String::new(),
                        sha256: Some(asset.sha256.to_string()),
                        download_url: Some(download_url),
                        proprietary_codecs: Some(true),
                    }],
                });
            }
        }

        index
    }

    fn download_from_github_releases(url: &str) -> Result<Self> {
        let cache_index_path = if url == DEFAULT_CDN_URL {
            default_archive_cache_dir().map(|dir| dir.join(CACHED_GITHUB_INDEX_FILE))
        } else {
            None
        };

        let response = ureq::get(url)
            .header("User-Agent", USER_AGENT)
            .header("Accept", "application/vnd.github+json")
            .call();

        match response {
            Ok(resp) => {
                let releases: Vec<GithubRelease> = resp
                    .into_body()
                    .with_config()
                    .limit(MAX_INDEX_BYTES)
                    .read_json()?;
                let index = Self::from_github_releases(&releases, true)?;
                if let Some(path) = &cache_index_path {
                    if let Some(parent) = path.parent() {
                        let _ = fs_err::create_dir_all(parent);
                    }
                    if let Ok(serialized) = serde_json::to_vec_pretty(&index) {
                        let _ = fs_err::write(path, serialized);
                    }
                }
                Ok(index)
            }
            Err(net_err) => {
                if let Some(path) = &cache_index_path
                    && path.is_file()
                    && let Ok(file) = File::open(path)
                    && let Ok(cached) = serde_json::from_reader::<_, Self>(file)
                {
                    return Ok(cached);
                }
                Err(Error::Request(net_err))
            }
        }
    }

    fn from_github_releases(releases: &[GithubRelease], allow_sidecar_fetch: bool) -> Result<Self> {
        let mut index = Self::default();
        let mut ordered: Vec<&GithubRelease> = releases.iter().filter(|r| !r.draft).collect();
        ordered.sort_by(|a, b| {
            parse_release_tag_revision(&b.tag_name).cmp(&parse_release_tag_revision(&a.tag_name))
        });

        for release in ordered {
            let channel = if release.prerelease {
                Channel::Beta
            } else {
                Channel::Stable
            };

            for asset in &release.assets {
                let Some((cef_version, platform_name)) = parse_minimal_archive_name(&asset.name)
                else {
                    continue;
                };

                let target_platform = match platform_name {
                    "macosarm64" => &mut index.macosarm64,
                    "macosx64" => &mut index.macosx64,
                    "windows64" => &mut index.windows64,
                    "windowsarm64" => &mut index.windowsarm64,
                    "windows32" => &mut index.windows32,
                    "linux64" => &mut index.linux64,
                    "linuxarm64" => &mut index.linuxarm64,
                    "linuxarm" => &mut index.linuxarm,
                    _ => continue,
                };

                let mut sha256 = asset.digest.as_deref().and_then(normalize_sha256_hex);
                if sha256.is_none() && allow_sidecar_fetch {
                    let sidecar_name = format!("{}.sha256", asset.name);
                    if let Some(sidecar) = release.assets.iter().find(|a| a.name == sidecar_name) {
                        sha256 = fetch_sha256_sidecar(&sidecar.browser_download_url)?;
                    }
                }
                let Some(sha256) = sha256 else {
                    return Err(Error::MissingChecksum(asset.name.clone()));
                };

                let file = CefFile {
                    file_type: "minimal".to_string(),
                    name: asset.name.clone(),
                    sha1: String::new(),
                    sha256: Some(sha256),
                    download_url: Some(asset.browser_download_url.clone()),
                    proprietary_codecs: Some(true),
                };

                target_platform.versions.push(CefVersion {
                    channel: channel.clone(),
                    cef_version: cef_version.to_string(),
                    files: vec![file],
                });
            }
        }

        Ok(index)
    }

    pub fn platform(&self, target: &str) -> Result<&CefPlatform> {
        match target {
            "aarch64-apple-darwin" => Ok(&self.macosarm64),
            "x86_64-apple-darwin" => Ok(&self.macosx64),
            "x86_64-pc-windows-msvc" => Ok(&self.windows64),
            "aarch64-pc-windows-msvc" => Ok(&self.windowsarm64),
            "i686-pc-windows-msvc" => Ok(&self.windows32),
            "x86_64-unknown-linux-gnu" => Ok(&self.linux64),
            "aarch64-unknown-linux-gnu" => Ok(&self.linuxarm64),
            "arm-unknown-linux-gnueabi" => Ok(&self.linuxarm),
            v => Err(Error::UnsupportedTarget(v.to_string())),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, Default)]
pub struct CefPlatform {
    pub versions: Vec<CefVersion>,
    #[serde(skip)]
    pinned_only: bool,
}

impl CefPlatform {
    const fn pinned_empty() -> Self {
        Self {
            versions: Vec::new(),
            pinned_only: true,
        }
    }

    pub fn version(&self, cef_version: &str) -> Result<&CefVersion> {
        let version_prefix = format!("{cef_version}+");
        self.versions
            .iter()
            .find(|v| v.cef_version == cef_version || v.cef_version.starts_with(&version_prefix))
            .ok_or_else(|| {
                if self.pinned_only && lookup_pinned_release(cef_version).is_none() {
                    Error::UnpinnedCefVersion(cef_version.to_string())
                } else {
                    Error::VersionNotFound(cef_version.to_string())
                }
            })
    }

    pub fn latest(&self, channel: Channel) -> Result<&CefVersion> {
        static PATTERN: OnceLock<core::result::Result<Regex, regex::Error>> = OnceLock::new();
        let pattern = PATTERN
            .get_or_init(|| Regex::new(r"^([^+]+)(:?\+.+)?$"))
            .as_ref()
            .map_err(Clone::clone)?;

        self.versions
            .iter()
            .filter_map(|value| {
                if value.channel == channel {
                    let key = Version::parse(&pattern.replace(&value.cef_version, "$1")).ok()?;
                    Some((key, value))
                } else {
                    None
                }
            })
            .max_by(|(a, _), (b, _)| a.cmp(b))
            .map(|(_, v)| v)
            .ok_or_else(|| Error::VersionNotFound("latest".to_string()))
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CefVersion {
    pub channel: Channel,
    pub cef_version: String,
    pub files: Vec<CefFile>,
}

impl CefVersion {
    pub fn download_archive<P>(&self, location: P, show_progress: bool) -> Result<PathBuf>
    where
        P: AsRef<Path>,
    {
        self.download_archive_from(&default_download_url(), location, show_progress)
    }

    pub fn download_archive_from<P>(
        &self,
        url: &str,
        location: P,
        show_progress: bool,
    ) -> Result<PathBuf>
    where
        P: AsRef<Path>,
    {
        let entry = self.minimal()?;
        let file_name = entry.name.as_str();

        // Use the shared SSD cache directory for codecs archives when available so `debug`/`release`
        // profiles and `cargo clean` reuse the verified 180 MB archive without re-downloading.
        let store_dir = if entry.proprietary_codecs == Some(true)
            && let Some(cache_dir) = default_archive_cache_dir()
        {
            cache_dir
        } else {
            location.as_ref().to_path_buf()
        };

        // Also honor an already-verified archive sitting directly in `location`.
        let direct_candidate = location.as_ref().join(file_name);
        if direct_candidate != store_dir.join(file_name)
            && direct_candidate.is_file()
            && verify_archive_checksum(&direct_candidate, entry)?
        {
            if show_progress {
                println!("Verified archive: {}", direct_candidate.display());
            }
            return Ok(direct_candidate);
        }

        fs_err::create_dir_all(&store_dir)?;
        let target_file = store_dir.join(file_name);

        if target_file.is_file() {
            if verify_archive_checksum(&target_file, entry)? {
                if show_progress {
                    println!("Verified cached archive: {}", target_file.display());
                }
                return Ok(target_file);
            }

            if show_progress {
                println!("Cleaning corrupted archive: {}", target_file.display());
            }
            let _ = fs_err::remove_file(&target_file);
        }

        let cef_url = entry
            .download_url
            .clone()
            .unwrap_or_else(|| format!("{}/{file_name}", url.trim_end_matches('/')));
        if show_progress {
            println!("Using archive url: {cef_url}");
        }

        let part_file_path = store_dir.join(format!("{file_name}.part.{}", std::process::id()));
        let resp = ureq::get(&cef_url)
            .header("User-Agent", USER_AGENT)
            .call()?;

        let expected = match resp.headers().get("Content-Length") {
            Some(raw) => {
                let raw_str = raw.to_str()?;
                let parsed = raw_str
                    .parse::<u64>()
                    .map_err(|_| Error::InvalidContentLength(raw_str.to_owned()))?;
                Some(parsed)
            }
            None if entry.sha256.is_some() => None,
            None => return Err(Error::MissingContentLength),
        };

        let downloaded = {
            let mut part_file = File::create(&part_file_path)?;
            let bytes = if let Some(total) = expected
                && show_progress
                && io::stdout().is_terminal()
            {
                const DOWNLOAD_TEMPLATE: &str = "{msg} {spinner:.green} [{elapsed_precise}] [{wide_bar:.cyan/blue}] {bytes}/{total_bytes} ({eta})";
                let bar = indicatif::ProgressBar::new(total);
                bar.set_style(
                    indicatif::ProgressStyle::with_template(DOWNLOAD_TEMPLATE)
                        .expect("invalid template")
                        .progress_chars("##-"),
                );
                bar.set_message("Downloading");
                std::io::copy(
                    &mut bar.wrap_read(resp.into_body().into_reader()),
                    &mut part_file,
                )?
            } else {
                let mut reader = resp.into_body().into_reader();
                std::io::copy(&mut reader, &mut part_file)?
            };
            part_file.flush()?;
            bytes
        };

        if let Some(expected) = expected
            && downloaded != expected
        {
            let _ = fs_err::remove_file(&part_file_path);
            return Err(Error::UnexpectedFileSize {
                downloaded,
                expected,
            });
        }

        if !verify_archive_checksum(&part_file_path, entry)? {
            let _ = fs_err::remove_file(&part_file_path);
            return Err(Error::CorruptedFile(target_file.display().to_string()));
        }

        if let Err(rename_err) = fs_err::rename(&part_file_path, &target_file) {
            // Handle concurrent builds racing to populate the same shared cache entry.
            let _ = fs_err::remove_file(&part_file_path);
            if !(target_file.is_file() && verify_archive_checksum(&target_file, entry)?) {
                return Err(Error::Io(rename_err));
            }
        }

        if show_progress {
            println!("Downloaded archive: {}", target_file.display());
        }
        Ok(target_file)
    }

    pub fn download_archive_with_retry<P>(
        &self,
        location: P,
        show_progress: bool,
        retry_delay: Duration,
        max_retries: u32,
    ) -> Result<PathBuf>
    where
        P: AsRef<Path>,
    {
        self.download_archive_with_retry_from(
            &default_download_url(),
            location,
            show_progress,
            retry_delay,
            max_retries,
        )
    }

    pub fn download_archive_with_retry_from<P>(
        &self,
        url: &str,
        location: P,
        show_progress: bool,
        retry_delay: Duration,
        max_retries: u32,
    ) -> Result<PathBuf>
    where
        P: AsRef<Path>,
    {
        let mut result = self.download_archive_from(url, &location, show_progress);

        let mut retry = 0;
        while let Err(Error::Io(_) | Error::Request(_)) = &result {
            if retry >= max_retries {
                break;
            }
            retry += 1;
            thread::sleep(retry_delay * retry);
            result = self.download_archive_from(url, &location, show_progress);
        }

        result
    }

    pub fn minimal(&self) -> Result<&CefFile> {
        self.files
            .iter()
            .find(|f| f.file_type == "minimal")
            .ok_or_else(|| Error::VersionNotFound(self.cef_version.clone()))
    }

    pub fn write_archive_json<P>(&self, location: P) -> Result<()>
    where
        P: AsRef<Path>,
    {
        self.minimal()?.write_archive_json(location)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct CefFile {
    #[serde(rename = "type")]
    pub file_type: String,
    pub name: String,
    #[serde(default)]
    pub sha1: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proprietary_codecs: Option<bool>,
}

impl CefFile {
    pub fn write_archive_json<P>(&self, location: P) -> Result<()>
    where
        P: AsRef<Path>,
    {
        let archive_version = serde_json::to_string_pretty(self)?;
        let mut archive_json = File::create(archive_json_path(location))?;
        archive_json.write_all(archive_version.as_bytes())?;
        Ok(())
    }
}

impl TryFrom<&Path> for CefFile {
    type Error = Error;

    fn try_from(location: &Path) -> Result<Self> {
        let file_type = "minimal".to_string();
        let name = location
            .file_name()
            .map(|f| f.display().to_string())
            .ok_or_else(|| Error::InvalidArchiveFile(location.display().to_string()))?;
        let sha1 = calculate_file_sha1(location)?;
        let sha256 = Some(calculate_file_sha256(location)?);
        Ok(Self {
            file_type,
            name,
            sha1,
            sha256,
            download_url: None,
            proprietary_codecs: None,
        })
    }
}

fn verify_archive_checksum(path: &Path, entry: &CefFile) -> Result<bool> {
    if let Some(expected_sha256) = &entry.sha256 {
        let normalized = normalize_sha256_hex(expected_sha256)
            .ok_or_else(|| Error::MissingChecksum(entry.name.clone()))?;
        return Ok(calculate_file_sha256(path)? == normalized);
    }
    if !entry.sha1.trim().is_empty() {
        return Ok(calculate_file_sha1(path)? == entry.sha1.trim().to_ascii_lowercase());
    }
    Err(Error::MissingChecksum(entry.name.clone()))
}

pub fn download_target_archive<P>(
    target: &str,
    cef_version: &str,
    location: P,
    show_progress: bool,
) -> Result<PathBuf>
where
    P: AsRef<Path>,
{
    download_target_archive_from(
        &default_download_url(),
        target,
        cef_version,
        location,
        show_progress,
    )
}

pub fn download_target_archive_from<P>(
    url: &str,
    target: &str,
    cef_version: &str,
    location: P,
    show_progress: bool,
) -> Result<PathBuf>
where
    P: AsRef<Path>,
{
    if show_progress {
        println!("Downloading CEF archive for {target}...");
    }

    let index = CefIndex::download_from(url)?;
    let platform = index.platform(target)?;
    let version = platform.version(cef_version)?;

    version.download_archive_with_retry_from(
        url,
        location,
        show_progress,
        Duration::from_secs(15),
        3,
    )
}

pub fn extract_target_archive<P, Q>(
    target: &str,
    archive: P,
    location: Q,
    show_progress: bool,
) -> Result<PathBuf>
where
    P: AsRef<Path>,
    Q: AsRef<Path>,
{
    if show_progress {
        println!("Extracting archive: {}", archive.as_ref().display());
    }
    let decoder = BzDecoder::new(BufReader::new(File::open(archive.as_ref())?));
    tar::Archive::new(decoder).unpack(&location)?;

    let extracted_dir = archive
        .as_ref()
        .file_name()
        .ok_or_else(|| Error::InvalidArchiveFile(archive.as_ref().display().to_string()))?
        .display()
        .to_string();
    let extracted_dir = extracted_dir
        .strip_suffix(".tar.bz2")
        .map(PathBuf::from)
        .ok_or(Error::InvalidArchiveFile(extracted_dir))?;
    let extracted_dir = location.as_ref().join(extracted_dir);

    let os_and_arch = OsAndArch::try_from(target)?;
    let OsAndArch { os, arch } = os_and_arch;
    let cef_dir = location.as_ref().join(os_and_arch.to_string());

    if cef_dir.exists() {
        let old_dir = location.as_ref().join(format!("old_{os}_{arch}"));
        if show_progress {
            println!("Cleaning up: {}", old_dir.display());
        }
        if old_dir.exists() {
            fs_err::remove_dir_all(&old_dir)?;
        }
        fs_err::rename(&cef_dir, &old_dir)?;
        fs_err::remove_dir_all(old_dir)?;
    }

    const RELEASE_DIR: &str = "Release";
    fs_err::rename(extracted_dir.join(RELEASE_DIR), &cef_dir)?;

    if os != "macos" {
        let resources = extracted_dir.join("Resources");
        for entry in fs_err::read_dir(&resources)? {
            let entry = entry?;
            fs_err::rename(entry.path(), cef_dir.join(entry.file_name()))?;
        }
    }

    for item in [
        "CMakeLists.txt",
        "cmake",
        "include",
        "libcef_dll",
        "CREDITS.html",
    ] {
        fs_err::rename(extracted_dir.join(item), cef_dir.join(item))?;
    }

    if show_progress {
        println!("Moved contents to: {}", cef_dir.display());
    }

    let old_dir = extracted_dir
        .parent()
        .map(|parent| parent.join(format!("extracted_{os}_{arch}")))
        .ok_or_else(|| Error::InvalidArchiveFile(extracted_dir.display().to_string()))?;
    if show_progress {
        println!("Cleaning up: {}", old_dir.display());
    }
    if old_dir.exists() {
        fs_err::remove_dir_all(&old_dir)?;
    }
    fs_err::rename(&extracted_dir, &old_dir)?;
    fs_err::remove_dir_all(old_dir)?;

    Ok(cef_dir)
}

pub fn install_nix_cef<P>(cef_version: &str, location: P, show_progress: bool) -> Result<()>
where
    P: AsRef<Path>,
{
    use std::process::{Command, Stdio};

    let cef_version = format!(r#""{cef_version}""#);
    let nix_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("nix")
        .display()
        .to_string();
    let out_link = location.as_ref().display().to_string();
    let output = Command::new("nix-build")
        .args([
            &nix_dir,
            "--arg",
            "version",
            &cef_version,
            "--out-link",
            &out_link,
        ])
        .stdin(Stdio::null())
        .stdout(if show_progress {
            Stdio::inherit()
        } else {
            Stdio::null()
        })
        .stderr(Stdio::inherit())
        .output()?;

    if !output.status.success() {
        return Err(Error::NixFailed(output.status));
    }

    Ok(())
}

fn calculate_file_sha1(path: &Path) -> Result<String> {
    let mut file = BufReader::new(File::open(path)?);
    let mut sha1 = Sha1::new();
    let mut buffer = [0u8; 64 * 1024];

    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        sha1.update(&buffer[..count]);
    }

    Ok(sha1.digest().to_string())
}

fn calculate_file_sha256(path: &Path) -> Result<String> {
    let mut file = BufReader::new(File::open(path)?);
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];

    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }

    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest.as_slice() {
        let _ = write!(&mut hex, "{byte:02x}");
    }
    Ok(hex)
}

pub struct OsAndArch {
    pub os: &'static str,
    pub arch: &'static str,
}

impl Display for OsAndArch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "cef_{}_{}", self.os, self.arch)
    }
}

impl TryFrom<&str> for OsAndArch {
    type Error = Error;

    fn try_from(target: &str) -> Result<Self> {
        match target {
            "aarch64-apple-darwin" => Ok(OsAndArch {
                os: "macos",
                arch: "aarch64",
            }),
            "x86_64-apple-darwin" => Ok(OsAndArch {
                os: "macos",
                arch: "x86_64",
            }),
            "x86_64-pc-windows-msvc" => Ok(OsAndArch {
                os: "windows",
                arch: "x86_64",
            }),
            "aarch64-pc-windows-msvc" => Ok(OsAndArch {
                os: "windows",
                arch: "aarch64",
            }),
            "i686-pc-windows-msvc" => Ok(OsAndArch {
                os: "windows",
                arch: "x86",
            }),
            "x86_64-unknown-linux-gnu" => Ok(OsAndArch {
                os: "linux",
                arch: "x86_64",
            }),
            "aarch64-unknown-linux-gnu" => Ok(OsAndArch {
                os: "linux",
                arch: "aarch64",
            }),
            "arm-unknown-linux-gnueabi" => Ok(OsAndArch {
                os: "linux",
                arch: "arm",
            }),
            v => Err(Error::UnsupportedTarget(v.to_string())),
        }
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub const DEFAULT_TARGET: &str = "x86_64-unknown-linux-gnu";
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
pub const DEFAULT_TARGET: &str = "aarch64-unknown-linux-gnu";
#[cfg(all(target_os = "linux", target_arch = "arm"))]
pub const DEFAULT_TARGET: &str = "arm-unknown-linux-gnueabi";

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
pub const DEFAULT_TARGET: &str = "x86_64-pc-windows-msvc";
#[cfg(all(target_os = "windows", target_arch = "x86"))]
pub const DEFAULT_TARGET: &str = "i686-pc-windows-msvc";
#[cfg(all(target_os = "windows", target_arch = "aarch64"))]
pub const DEFAULT_TARGET: &str = "aarch64-pc-windows-msvc";

#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
pub const DEFAULT_TARGET: &str = "x86_64-apple-darwin";
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub const DEFAULT_TARGET: &str = "aarch64-apple-darwin";

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = env::temp_dir().join(format!(
            "vetra-dl-cef-test-{label}-{}-{nonce}",
            std::process::id()
        ));
        fs_err::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parses_github_releases_manifest_across_platforms_with_sha256_digests() {
        let sample_json = r#"[
            {
                "prerelease": false,
                "draft": false,
                "assets": [
                    {
                        "name": "cef_binary_158.0.7+g8900448+chromium-158.0.8127.108_windows64_minimal.args.gn",
                        "browser_download_url": "https://example.invalid/windows64.args.gn",
                        "digest": "sha256:30825c3977e950381b8996adbaec5329285c3d7bdeb7cc2727aa67f7e08e71ed"
                    },
                    {
                        "name": "cef_binary_158.0.7+g8900448+chromium-158.0.8127.108_windows64_minimal.tar.bz2",
                        "browser_download_url": "https://example.invalid/cef_win64.tar.bz2",
                        "digest": "sha256:3919B9797126DD01FAF249ED4E0221E40CAD631F99EA4FED90940B7E5BD46FA5"
                    },
                    {
                        "name": "cef_binary_158.0.7+g8900448+chromium-158.0.8127.108_linux64_minimal.tar.bz2",
                        "browser_download_url": "https://example.invalid/cef_linux64.tar.bz2",
                        "digest": "sha256:6abc245f3dc8447f23cd460c566b877dd4992a11cfa91c41574ddc843d9feb3a"
                    }
                ]
            }
        ]"#;

        let releases: Vec<GithubRelease> = serde_json::from_str(sample_json).unwrap();
        let index = CefIndex::from_github_releases(&releases, false).unwrap();

        let win = index
            .platform("x86_64-pc-windows-msvc")
            .unwrap()
            .version("158.0.7")
            .unwrap();
        let minimal = win.minimal().unwrap();
        assert_eq!(
            minimal.name,
            "cef_binary_158.0.7+g8900448+chromium-158.0.8127.108_windows64_minimal.tar.bz2"
        );
        assert_eq!(
            minimal.sha256.as_deref(),
            Some("3919b9797126dd01faf249ed4e0221e40cad631f99ea4fed90940b7e5bd46fa5")
        );
        assert_eq!(
            minimal.download_url.as_deref(),
            Some("https://example.invalid/cef_win64.tar.bz2")
        );
        assert_eq!(minimal.proprietary_codecs, Some(true));

        let linux = index
            .platform("x86_64-unknown-linux-gnu")
            .unwrap()
            .version("158.0.7")
            .unwrap();
        assert_eq!(linux.minimal().unwrap().proprietary_codecs, Some(true));
    }

    #[test]
    fn rejects_github_release_asset_without_sha256_checksum() {
        let releases = vec![GithubRelease {
            tag_name: "158.0.7+g8900448+chromium-158.0.8127.108".to_string(),
            prerelease: false,
            draft: false,
            assets: vec![GithubReleaseAsset {
                name:
                    "cef_binary_158.0.7+g8900448+chromium-158.0.8127.108_windows64_minimal.tar.bz2"
                        .to_string(),
                browser_download_url: "https://example.invalid/cef_win64.tar.bz2".to_string(),
                digest: None,
            }],
        }];

        let err = CefIndex::from_github_releases(&releases, false).unwrap_err();
        assert!(matches!(err, Error::MissingChecksum(_)));
    }

    #[test]
    fn check_archive_json_rejects_stock_spotify_archive_and_evicts_stale_dir() {
        let dir = unique_temp_dir("stock-evict");
        let cef_dir = dir.join("cef_windows_x86_64");
        fs_err::create_dir_all(&cef_dir).unwrap();

        let pinned = &PINNED_CEF_RELEASES[0];
        let pinned_win64_sha = pinned
            .assets
            .iter()
            .find(|a| a.platform == "windows64")
            .expect("pinned windows64 asset")
            .sha256;
        let crate_ver = format!("158.1.1+{}", pinned.short_version);

        // Stock Spotify archive.json lacks `proprietary_codecs: true`.
        let stock = CefFile {
            file_type: "minimal".to_string(),
            name: format!(
                "cef_binary_{}_windows64_minimal.tar.bz2",
                pinned.full_version
            ),
            sha1: "2b5634cb982bdac9463a161e009240fcb2601726".to_string(),
            sha256: None,
            download_url: None,
            proprietary_codecs: None,
        };
        stock.write_archive_json(&cef_dir).unwrap();

        let err =
            check_archive_json_with_policy(&crate_ver, &cef_dir.to_string_lossy(), true, true)
                .unwrap_err();
        assert!(matches!(err, Error::MissingProprietaryCodecs(_)));

        evict_stale_extraction_if_needed(&cef_dir, true);
        assert!(
            !cef_dir.exists(),
            "stale stock Spotify CEF dir must be evicted"
        );

        // Codecs-enabled archive.json with wrong SHA-256 is rejected and evicted under pinned policy.
        fs_err::create_dir_all(&cef_dir).unwrap();
        let tampered_codecs = CefFile {
            proprietary_codecs: Some(true),
            sha256: Some(
                "0000000000000000000000000000000000000000000000000000000000000000".to_string(),
            ),
            ..stock.clone()
        };
        tampered_codecs.write_archive_json(&cef_dir).unwrap();
        let mismatch_err =
            check_archive_json_with_policy(&crate_ver, &cef_dir.to_string_lossy(), true, true)
                .unwrap_err();
        assert!(matches!(mismatch_err, Error::PinnedHashMismatch { .. }));
        evict_stale_extraction_if_needed(&cef_dir, true);
        assert!(
            !cef_dir.exists(),
            "CEF dir with unpinned/tampered SHA-256 must be evicted"
        );

        // Codecs-enabled archive.json with audited git-pinned SHA-256 passes policy and is preserved.
        fs_err::create_dir_all(&cef_dir).unwrap();
        let codecs = CefFile {
            proprietary_codecs: Some(true),
            sha256: Some(pinned_win64_sha.to_string()),
            ..stock
        };
        codecs.write_archive_json(&cef_dir).unwrap();

        check_archive_json_with_policy(&crate_ver, &cef_dir.to_string_lossy(), true, true).unwrap();
        evict_stale_extraction_if_needed(&cef_dir, true);
        assert!(
            cef_dir.exists(),
            "codecs-enabled CEF dir with pinned SHA-256 must be preserved"
        );

        // Bumping CEF to a new version without updating PINNED_CEF_RELEASES fails with UnpinnedCefVersion.
        let unpinned_err = check_archive_json_with_policy(
            "999.0.0+999.0.1",
            &cef_dir.to_string_lossy(),
            true,
            true,
        )
        .unwrap_err();
        assert!(matches!(unpinned_err, Error::UnpinnedCefVersion(_)));

        let _ = fs_err::remove_dir_all(&dir);
    }

    #[test]
    fn pinned_index_resolves_all_six_platforms_offline_and_blocks_unpinned_upgrades() {
        let pinned = &PINNED_CEF_RELEASES[0];
        let encoded_tag = pinned.release_tag.replace('+', "%2B");
        let expected_prefix =
            format!("https://github.com/custom-org/cef-builds/releases/download/{encoded_tag}/");
        let index = CefIndex::from_pinned_releases("custom-org/cef-builds");
        for (target, expected_platform) in [
            ("x86_64-pc-windows-msvc", "windows64"),
            ("aarch64-pc-windows-msvc", "windowsarm64"),
            ("x86_64-unknown-linux-gnu", "linux64"),
            ("aarch64-unknown-linux-gnu", "linuxarm64"),
            ("aarch64-apple-darwin", "macosarm64"),
            ("x86_64-apple-darwin", "macosx64"),
        ] {
            let expected_sha = pinned
                .assets
                .iter()
                .find(|a| a.platform == expected_platform)
                .unwrap_or_else(|| panic!("missing pinned asset for {expected_platform}"))
                .sha256;
            let platform = index.platform(target).unwrap();
            let ver = platform.version(pinned.short_version).unwrap();
            let minimal = ver.minimal().unwrap();
            assert_eq!(minimal.sha256.as_deref(), Some(expected_sha));
            assert_eq!(minimal.proprietary_codecs, Some(true));
            let url = minimal.download_url.as_deref().unwrap();
            assert!(
                url.starts_with(&expected_prefix),
                "unexpected download url: {url}"
            );
            assert!(
                url.ends_with(&format!("_{expected_platform}_minimal.tar.bz2")),
                "unexpected platform suffix in {url}"
            );
            assert!(
                !url.contains('+'),
                "literal '+' must be percent-encoded in GitHub release URLs: {url}"
            );

            let upgrade_err = platform.version("999.0.1").unwrap_err();
            assert!(matches!(upgrade_err, Error::UnpinnedCefVersion(_)));
            assert!(
                upgrade_err.to_string().contains("AGENTS.md"),
                "error message must remind developer of AGENTS.md audit checklist: {upgrade_err}"
            );
        }
    }

    #[test]
    fn pinned_release_tag_supports_revision_suffix_for_patch_rebuilds() {
        const SAMPLE_REVISED: &[PinnedCefRelease] = &[PinnedCefRelease {
            short_version: "158.0.7",
            full_version: "158.0.7+g8900448+chromium-158.0.8127.108",
            release_tag: "158.0.7+g8900448+chromium-158.0.8127.108-r2",
            audited_ci_run: "https://github.com/vetra-browser/cef-builds/actions/runs/1",
            assets: &[PinnedCefAsset {
                platform: "linux64",
                sha256: "1111111111111111111111111111111111111111111111111111111111111111",
            }],
        }];
        let index =
            CefIndex::from_pinned_releases_slice("vetra-browser/cef-builds", SAMPLE_REVISED);
        let minimal = index
            .platform("x86_64-unknown-linux-gnu")
            .unwrap()
            .version("158.0.7")
            .unwrap()
            .minimal()
            .unwrap();
        assert_eq!(
            minimal.name,
            "cef_binary_158.0.7+g8900448+chromium-158.0.8127.108_linux64_minimal.tar.bz2"
        );
        assert_eq!(
            minimal.download_url.as_deref(),
            Some(
                "https://github.com/vetra-browser/cef-builds/releases/download/\
                 158.0.7%2Bg8900448%2Bchromium-158.0.8127.108-r2/\
                 cef_binary_158.0.7%2Bg8900448%2Bchromium-158.0.8127.108_linux64_minimal.tar.bz2"
            )
        );
    }

    #[test]
    fn downloads_verifies_sha256_and_detects_tampered_payload() {
        let dir = unique_temp_dir("sha256-download");
        let payload = b"vetra-cef-codecs-test-payload";
        let mut hasher = Sha256::new();
        hasher.update(payload);
        let digest = hasher.finalize();
        let mut expected_hex = String::new();
        for b in digest.as_slice() {
            let _ = write!(&mut expected_hex, "{b:02x}");
        }

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            for body in [&payload[..], b"tampered-bytes-with-wrong-sha"] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut req = [0u8; 2048];
                let _ = stream.read(&mut req);
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                stream.write_all(header.as_bytes()).unwrap();
                stream.write_all(body).unwrap();
            }
        });

        let file_name =
            "cef_binary_158.0.7+g8900448+chromium-158.0.8127.108_windows64_minimal.tar.bz2";
        let good_version = CefVersion {
            channel: Channel::Stable,
            cef_version: "158.0.7+g8900448+chromium-158.0.8127.108".to_string(),
            files: vec![CefFile {
                file_type: "minimal".to_string(),
                name: file_name.to_string(),
                sha1: String::new(),
                sha256: Some(expected_hex.clone()),
                download_url: Some(format!("http://{addr}/{file_name}")),
                // Keep `None` so this test isolates writes to `dir` instead of the user's OS cache.
                proprietary_codecs: None,
            }],
        };

        let saved = good_version
            .download_archive_from(&format!("http://{addr}"), &dir, false)
            .unwrap();
        assert_eq!(fs_err::read(&saved).unwrap(), payload);

        // Remove local file and verify tampered response is rejected with `CorruptedFile`.
        fs_err::remove_file(&saved).unwrap();
        let err = good_version
            .download_archive_from(&format!("http://{addr}"), &dir, false)
            .unwrap_err();
        assert!(matches!(err, Error::CorruptedFile(_)));
        assert!(!saved.exists());

        server.join().unwrap();
        let _ = fs_err::remove_dir_all(&dir);
    }
}
