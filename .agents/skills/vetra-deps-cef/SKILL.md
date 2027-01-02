---
name: vetra-deps-cef
description: >-
  Dependency policy, vetra://credits third-party license/NOTICE maintenance,
  and CEF upgrade and 6-platform SHA-256 checksum pinning procedure for
  vetra-browser/cef-builds. Use before editing Cargo.toml, Cargo.lock,
  crates/download-cef, crates/vetra-ui/build.rs, credits_data.rs,
  scripts/update_cef.py, or bundled fonts/icons/assets.
---

# Dependencies, Licenses (`vetra://credits`) & CEF Upgrades

## Dependency & Toolchain Policy

- **Latest & up-to-date first**: always target the newest actual versions of the Rust toolchain, GPUI, CEF, and crate dependencies.
- **Prefer stable releases**: use the latest stable versions by default.
- **Pre-releases / betas**: allowed when justified, **only after asking and confirming with the user**.
- Keep crate versions aligned across the workspace via `[workspace.dependencies]` in the root `Cargo.toml`.

## Third-Party Licenses & Attribution Maintenance (`vetra://credits`)

Whenever adding, updating, replacing, or removing any Cargo dependency, engine binary, icon set, font, or bundled asset, keep the in-app licenses page (`vetra://credits`, linked from `vetra://about`) accurate and compliant:

1. **License & `NOTICE` audit before adopting or upgrading**: verify the dependency's SPDX license and upstream `LICENSE*` / `NOTICE` files. Reject incompatible copyleft dependencies (such as GPL/AGPL, or statically linked LGPL) unless explicitly reviewed and approved by the user.
2. **Auto-collected crate inventory (`crates/vetra-ui/build.rs`)**: `THIRD_PARTY_CRATES` is regenerated at build time from `Cargo.lock` and workspace `Cargo.toml` manifests (runtime dependencies of `vetra-app` for the target OS, excluding workspace crates, proc-macros, and build/dev-only dependencies). When adding a new workspace crate or changing `Cargo.toml` dependency sections, verify `cargo test --workspace --lib` still collects the exact runtime set cleanly.
3. **Curated components, assets & full license texts (`crates/vetra-ui/src/credits_data.rs`)**:
   - Add, update, or remove top-level cards in `build_featured_components` (and matching expectations in `credits_data::tests`) whenever a core subsystem, rendering/scripting/UI library, icon set, font, or non-Cargo asset is added, replaced, or removed, or when an existing component's license, copyright notice, or upstream/build URL changes.
   - Ensure every SPDX license identifier present across `THIRD_PARTY_CRATES` has its full standard text in `STANDARD_LICENSE_TEXTS`, and surface any required Apache-2.0 `NOTICE` or MPL-2.0 §3.2 source-URL notice.

## CEF Upgrade & Checksum Pinning Procedure (`vetra-browser/cef-builds`)

Official `cef-builds.spotifycdn.com` archives compile Chromium with `proprietary_codecs=false` (disabling MP4/MSE container demuxing and breaking Twitch with `Error #4000`), while `ffmpeg_branding="Chrome"` bundles patented H.264/AAC software decoders inside the binary. Vetra maintains its own patent-clean first-party build pipeline at **`https://github.com/vetra-browser/cef-builds`** (built directly from official `chromiumembedded/cef` + Google Chromium with `proprietary_codecs=true`, `ffmpeg_branding="Chromium"`, OS Media Foundation / D3D11 / VideoToolbox / AudioToolbox decoders on Windows & macOS, `is_component_ffmpeg=true` on Linux, and cryptographic GitHub SLSA build provenance attestations) and overrides `download-cef` via `[patch.crates-io]` (`crates/download-cef`).

`crates/download-cef` **fails closed** with `Error::UnpinnedCefVersion` whenever `cef` / `cef-dll-sys` moves to a CEF version not listed in `PINNED_CEF_RELEASES` (`crates/download-cef/src/lib.rs`), making it impossible to upgrade CEF and forget to pin the new first-party build. Automated tracking runs daily via `.github/workflows/build.yml` (`scripts/resolve-upstream.py`) in `vetra-browser/cef-builds` and `.github/workflows/update-cef.yml` (`scripts/update_cef.py`) in `vetra`, while `renovate.json` tracks all non-CEF Cargo dependencies (such as `gpui`) and GitHub Actions.

**Mandatory checklist when checking for or applying a CEF update (automated by `scripts/update_cef.py`):**

1. **Check upstream releases**: compare `[workspace.dependencies] cef` in `Cargo.toml` against the latest `cef` / `cef-dll-sys` crate on crates.io (the `+158.x.y` build metadata suffix is the required `short_version`) and trigger/verify the matching `CEF_VERSION` build in `https://github.com/vetra-browser/cef-builds`.
2. **Verify first-party CI build & SLSA provenance before pinning**:
   - Confirm the release tag in `vetra-browser/cef-builds` was built and published automatically by GitHub Actions (`actions/runs/<id>`) on standard isolated GitHub-hosted runners (`windows-2025`, `ubuntu-24.04`, `xcode-27`).
   - Verify SLSA build provenance (`gh attestation verify <archive.tar.bz2> --repo vetra-browser/cef-builds`) and confirm `<platform>_minimal.args.gn` includes `is_official_build=true`, `proprietary_codecs=true`, and `ffmpeg_branding="Chromium"` (plus `is_component_ffmpeg=true` on Linux).
3. **Pin all 6 SHA-256 digests**: update `PINNED_CEF_RELEASES` in `crates/download-cef/src/lib.rs` with `short_version`, `full_version`, `release_tag`, `audited_ci_run` (`https://github.com/vetra-browser/cef-builds/actions/runs/<id>` + commit SHA), and the 6 `.tar.bz2` SHA-256 hashes (`windows64`, `windowsarm64`, `linux64`, `linuxarm64`, `macosarm64`, `macosx64`).
4. **Verify end-to-end**: run `cargo test -p download-cef` and `cargo test --workspace` (including `supports_proprietary_media_codecs_for_twitch_playback_in_cef` in `crates/vetra-app/tests/smoke/web_content.rs`).
