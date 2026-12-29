use super::*;

pub(super) fn verify_archive_checksum(path: &Path, entry: &CefFile) -> Result<bool> {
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

/// Downloads and verifies the minimal CEF archive for `target` and `cef_version` from the
/// default download URL into `location` (or the shared local archive cache).
///
/// # Errors
///
/// Returns an error if the configured GitHub repository slug is invalid, the index cannot be
/// downloaded, `target` or `cef_version` is unsupported or unpinned, the archive download fails
/// after retries, checksum verification fails, or local filesystem I/O fails.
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

/// Downloads and verifies the minimal CEF archive for `target` and `cef_version` from `url`
/// into `location` (or the shared local archive cache).
///
/// # Errors
///
/// Returns an error if the index cannot be downloaded or parsed, `target` or `cef_version` is
/// unsupported or unpinned, the archive download fails after retries, checksum verification
/// fails, or local filesystem I/O fails.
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

/// Extracts a downloaded `.tar.bz2` CEF `archive` for `target` into `location` and normalizes
/// its directory layout.
///
/// # Errors
///
/// Returns an error if `archive` cannot be opened or unpacked, its filename does not end with
/// `.tar.bz2`, `target` is unsupported, or moving/cleaning extracted files fails.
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
    const RELEASE_DIR: &str = "Release";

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

    let os_and_arch: OsAndArch = target.parse()?;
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

/// Builds and links the requested `cef_version` into `location` via `nix-build`.
///
/// # Errors
///
/// Returns an error if spawning `nix-build` fails or if `nix-build` exits with a non-zero
/// status (`Error::NixFailed`).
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

pub(super) fn calculate_file_sha1(path: &Path) -> Result<String> {
    let mut file = BufReader::new(File::open(path)?);
    let mut sha1 = Sha1::new();
    let mut buffer = vec![0u8; 64 * 1024];

    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        sha1.update(&buffer[..count]);
    }

    Ok(sha1.digest().to_string())
}

pub(super) fn calculate_file_sha256(path: &Path) -> Result<String> {
    let mut file = BufReader::new(File::open(path)?);
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];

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

impl core::str::FromStr for OsAndArch {
    type Err = Error;

    fn from_str(target: &str) -> Result<Self> {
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

impl TryFrom<&str> for OsAndArch {
    type Error = Error;

    fn try_from(target: &str) -> Result<Self> {
        target.parse()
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
