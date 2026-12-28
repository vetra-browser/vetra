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
            name: "cef_binary_158.0.7+g8900448+chromium-158.0.8127.108_windows64_minimal.tar.bz2"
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

    let err = check_archive_json_with_policy(&crate_ver, &cef_dir.to_string_lossy(), true, true)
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
    let unpinned_err =
        check_archive_json_with_policy("999.0.0+999.0.1", &cef_dir.to_string_lossy(), true, true)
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
    let index = CefIndex::from_pinned_releases_slice("vetra-browser/cef-builds", SAMPLE_REVISED);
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

    let file_name = "cef_binary_158.0.7+g8900448+chromium-158.0.8127.108_windows64_minimal.tar.bz2";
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
