use std::env;
use std::fs;
use std::path::PathBuf;

fn extract_quoted_after<'a>(haystack: &'a str, marker: &str) -> Option<&'a str> {
    let after = haystack.split_once(marker)?.1;
    let first_quote = after.find('"')?;
    let rest = &after[first_quote + 1..];
    let end_quote = rest.find('"')?;
    Some(&rest[..end_quote])
}

fn find_locked_cef_short_version(cargo_lock: &str) -> Option<&str> {
    for pkg in cargo_lock.split("[[package]]").skip(1) {
        if pkg.contains("name = \"cef-dll-sys\"")
            && let Some(ver) = extract_quoted_after(pkg, "version =")
        {
            return Some(ver.split_once('+').map_or(ver, |(_, short)| short));
        }
    }
    None
}

fn find_pinned_full_version<'a>(
    download_cef_src: &'a str,
    short_version: Option<&str>,
) -> Option<&'a str> {
    let pinned_section = download_cef_src.split_once("PINNED_CEF_RELEASES")?.1;
    let mut first_full = None;
    for entry in pinned_section.split("PinnedCefRelease {").skip(1) {
        let entry_short = extract_quoted_after(entry, "short_version:");
        let entry_full = extract_quoted_after(entry, "full_version:");
        if first_full.is_none() {
            first_full = entry_full;
        }
        if let (Some(target), Some(found_short), Some(found_full)) =
            (short_version, entry_short, entry_full)
            && found_short == target
        {
            return Some(found_full);
        }
    }
    first_full
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../download-cef/src/lib.rs");
    println!("cargo:rerun-if-changed=../../Cargo.lock");
    println!("cargo:rerun-if-env-changed=VETRA_CEF_GITHUB_REPO");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let download_cef_path = manifest_dir.join("../download-cef/src/lib.rs");
    let download_cef_src = fs::read_to_string(&download_cef_path)
        .unwrap_or_else(|err| panic!("failed to read {}: {err}", download_cef_path.display()));

    let default_repo = extract_quoted_after(&download_cef_src, "DEFAULT_CEF_GITHUB_REPO: &str =")
        .expect("missing DEFAULT_CEF_GITHUB_REPO in crates/download-cef/src/lib.rs");
    let source_repo = env::var("VETRA_CEF_GITHUB_REPO")
        .ok()
        .map(|s| s.trim().trim_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| default_repo.trim().trim_matches('/').to_string());

    let cargo_lock_path = manifest_dir.join("../../Cargo.lock");
    let cargo_lock = fs::read_to_string(&cargo_lock_path).unwrap_or_default();
    let short_ver = find_locked_cef_short_version(&cargo_lock);
    let full_version = find_pinned_full_version(&download_cef_src, short_ver)
        .expect("missing full_version in PINNED_CEF_RELEASES");

    println!("cargo:rustc-env=VETRA_CEF_FULL_VERSION={full_version}");
    println!("cargo:rustc-env=VETRA_CEF_SOURCE_REPO={source_repo}");
}
