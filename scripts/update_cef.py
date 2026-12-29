#!/usr/bin/env python3
"""Audits and updates Vetra's git-pinned CEF release and crates.io `cef` version.

Checks:
1. Latest stable non-yanked `cef` version on crates.io (`<crate_ver>+<short_ver>`),
   sorted strictly by semver so older-branch backports never win over newer releases.
2. Matching complete 6-platform release in `vetra-browser/cef-builds` (preferring the
   highest `-r<N>` build revision when multiple revisions exist for `<short_ver>`).
3. `.args.gn` patent-clean flags on all 6 platforms (`is_official_build = true`,
   `proprietary_codecs = true`, `ffmpeg_branding = "Chromium"`, plus
   `is_component_ffmpeg = true` on Linux targets).
4. Exact SHA-256 agreement between GitHub API asset digests, `.tar.bz2.sha256`
   sidecars, and downloaded `.tar.bz2` archives, plus cryptographic GitHub SLSA
   build provenance verification via `gh attestation verify --repo vetra-browser/cef-builds`.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import urllib.request
from dataclasses import dataclass
from pathlib import Path

CRATES_IO_CEF_URL = "https://crates.io/api/v1/crates/cef"
DEFAULT_CEF_BUILDS_REPO = "vetra-browser/cef-builds"
PLATFORMS = (
    "windows64",
    "windowsarm64",
    "linux64",
    "linuxarm64",
    "macosarm64",
    "macosx64",
)

CRATE_VERSION_RE = re.compile(
    r"^([0-9]+)\.([0-9]+)\.([0-9]+)\+([0-9]+\.[0-9]+\.[0-9]+)$"
)
ARCHIVE_NAME_RE = re.compile(
    r"^cef_binary_([0-9]+\.[0-9]+\.[0-9]+\+g[0-9a-f]+\+chromium-[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+)_([a-z0-9]+)_minimal\.tar\.bz2$"
)


@dataclass(frozen=True)
class MatchedCefRelease:
    short_version: str
    full_version: str
    release_tag: str
    revision: int
    target_commitish: str
    tar_urls: dict[str, str]
    sha_urls: dict[str, str]
    gn_urls: dict[str, str]
    api_digests: dict[str, str | None]


@dataclass(frozen=True)
class PinnedReleaseState:
    short_version: str
    full_version: str
    release_tag: str
    audited_ci_run: str
    digests: dict[str, str]


def parse_release_revision(tag_name: str, full_version: str) -> int | None:
    if tag_name == full_version:
        return 1
    prefix = f"{full_version}-r"
    if tag_name.startswith(prefix):
        suffix = tag_name[len(prefix) :]
        if suffix.isdigit() and int(suffix) >= 1:
            return int(suffix)
    return None


def select_latest_stable_cef_crate(crates_payload: dict) -> tuple[str, str]:
    best_key: tuple[tuple[int, int, int], tuple[int, ...]] | None = None
    best_pair: tuple[str, str] | None = None

    for entry in crates_payload.get("versions", []):
        if entry.get("yanked"):
            continue
        num = str(entry.get("num", "")).strip()
        match = CRATE_VERSION_RE.match(num)
        if not match:
            continue
        crate_tuple = (int(match.group(1)), int(match.group(2)), int(match.group(3)))
        short_ver = match.group(4)
        short_tuple = tuple(int(part) for part in short_ver.split("."))
        key = (crate_tuple, short_tuple)
        if best_key is None or key > best_key:
            best_key = key
            best_pair = (num, short_ver)

    if best_pair is None:
        raise RuntimeError("No stable non-yanked `cef` version with `+short_ver` metadata found on crates.io")
    return best_pair


def find_matching_complete_release(
    releases: list[dict], short_version: str
) -> MatchedCefRelease | None:
    candidates: list[MatchedCefRelease] = []
    short_prefix = f"{short_version}+"

    for rel in releases:
        if rel.get("draft") or rel.get("prerelease"):
            continue
        tag_name = str(rel.get("tag_name", "")).strip()
        assets_by_name = {
            str(a["name"]): a
            for a in rel.get("assets", [])
            if isinstance(a, dict) and "name" in a and "browser_download_url" in a
        }

        full_version: str | None = None
        for name in assets_by_name:
            mt = ARCHIVE_NAME_RE.match(name)
            if mt and mt.group(1).startswith(short_prefix):
                full_version = mt.group(1)
                break
        if full_version is None:
            continue

        revision = parse_release_revision(tag_name, full_version)
        if revision is None:
            continue

        tar_urls: dict[str, str] = {}
        sha_urls: dict[str, str] = {}
        gn_urls: dict[str, str] = {}
        api_digests: dict[str, str | None] = {}
        complete = True

        for plat in PLATFORMS:
            stem = f"cef_binary_{full_version}_{plat}_minimal"
            tar_asset = assets_by_name.get(f"{stem}.tar.bz2")
            sha_asset = assets_by_name.get(f"{stem}.tar.bz2.sha256")
            gn_asset = assets_by_name.get(f"{stem}.args.gn")
            if not (tar_asset and sha_asset and gn_asset):
                complete = False
                break
            tar_urls[plat] = str(tar_asset["browser_download_url"])
            sha_urls[plat] = str(sha_asset["browser_download_url"])
            gn_urls[plat] = str(gn_asset["browser_download_url"])
            raw_digest = tar_asset.get("digest")
            if isinstance(raw_digest, str) and raw_digest.startswith("sha256:"):
                api_digests[plat] = raw_digest.removeprefix("sha256:").strip().lower()
            else:
                api_digests[plat] = None

        if complete:
            raw_commitish = str(rel.get("target_commitish", "")).strip()
            hex_commitish = (
                raw_commitish[:7].lower()
                if re.fullmatch(r"[0-9a-fA-F]{7,40}", raw_commitish)
                else ""
            )
            candidates.append(
                MatchedCefRelease(
                    short_version=short_version,
                    full_version=full_version,
                    release_tag=tag_name,
                    revision=revision,
                    target_commitish=hex_commitish,
                    tar_urls=tar_urls,
                    sha_urls=sha_urls,
                    gn_urls=gn_urls,
                    api_digests=api_digests,
                )
            )

    if not candidates:
        return None
    return max(candidates, key=lambda c: c.revision)


def validate_args_gn(platform: str, args_gn_text: str) -> None:
    if not re.search(r"(?m)^\s*is_official_build\s*=\s*true\s*$", args_gn_text):
        raise ValueError(f"{platform}.args.gn missing `is_official_build = true`")
    if not re.search(r"(?m)^\s*proprietary_codecs\s*=\s*true\s*$", args_gn_text):
        raise ValueError(f"{platform}.args.gn missing `proprietary_codecs = true`")
    if not re.search(r'(?m)^\s*ffmpeg_branding\s*=\s*"Chromium"\s*$', args_gn_text):
        raise ValueError(
            f'{platform}.args.gn does not have patent-clean `ffmpeg_branding = "Chromium"`'
        )
    if platform.startswith("linux") and not re.search(
        r"(?m)^\s*is_component_ffmpeg\s*=\s*true\s*$", args_gn_text
    ):
        raise ValueError(f"{platform}.args.gn missing `is_component_ffmpeg = true`")


def parse_current_pinned_release(download_cef_src: str) -> PinnedReleaseState:
    block_match = re.search(
        r"pub const PINNED_CEF_RELEASES:\s*&\[PinnedCefRelease\]\s*=\s*&\[PinnedCefRelease\s*\{(.*?)\}\];",
        download_cef_src,
        re.S,
    )
    if not block_match:
        raise RuntimeError("Could not locate PINNED_CEF_RELEASES in crates/download-cef/src/lib.rs")
    body = block_match.group(1)

    def extract_field(name: str) -> str:
        m = re.search(rf'{name}:\s*"([^"]+)"', body)
        if not m:
            raise RuntimeError(f"Missing `{name}` in PINNED_CEF_RELEASES")
        return m.group(1)

    digests: dict[str, str] = {}
    for m in re.finditer(
        r'PinnedCefAsset\s*\{\s*platform:\s*"([^"]+)",\s*sha256:\s*"([0-9a-fA-F]{64})",?\s*\}',
        body,
    ):
        digests[m.group(1)] = m.group(2).lower()

    return PinnedReleaseState(
        short_version=extract_field("short_version"),
        full_version=extract_field("full_version"),
        release_tag=extract_field("release_tag"),
        audited_ci_run=extract_field("audited_ci_run"),
        digests=digests,
    )


def rewrite_pinned_cef_releases(
    download_cef_src: str,
    *,
    short_version: str,
    full_version: str,
    release_tag: str,
    audited_ci_run: str,
    digests: dict[str, str],
) -> str:
    newline = "\r\n" if "\r\n" in download_cef_src else "\n"
    asset_lines = []
    for plat in PLATFORMS:
        sha = digests[plat].lower()
        if not re.fullmatch(r"[0-9a-f]{64}", sha):
            raise ValueError(f"Invalid SHA-256 for {plat}: {sha!r}")
        asset_lines.extend(
            [
                "        PinnedCefAsset {",
                f'            platform: "{plat}",',
                f'            sha256: "{sha}",',
                "        },",
            ]
        )

    replacement_lines = [
        "pub const PINNED_CEF_RELEASES: &[PinnedCefRelease] = &[PinnedCefRelease {",
        f'    short_version: "{short_version}",',
        f'    full_version: "{full_version}",',
        f'    release_tag: "{release_tag}",',
        f'    audited_ci_run: "{audited_ci_run}",',
        "    assets: &[",
        *asset_lines,
        "    ],",
        "}];",
    ]
    replacement = newline.join(replacement_lines)

    updated, count = re.subn(
        r"pub const PINNED_CEF_RELEASES:\s*&\[PinnedCefRelease\]\s*=\s*&\[PinnedCefRelease\s*\{.*?\}\];",
        replacement,
        download_cef_src,
        count=1,
        flags=re.S,
    )
    if count != 1:
        raise RuntimeError("Failed to rewrite PINNED_CEF_RELEASES block")
    return updated


def rewrite_cargo_toml_cef_version(cargo_toml_src: str, full_crate_version: str) -> tuple[str, bool]:
    match = CRATE_VERSION_RE.match(full_crate_version)
    if not match:
        raise ValueError(f"Invalid cef crate version: {full_crate_version!r}")
    major_minor = f"{match.group(1)}.{match.group(2)}"
    pattern = re.compile(
        r'(?m)^(\s*cef\s*=\s*(?:\{\s*version\s*=\s*)?)"([^"]+)"((?:\s*,[^}\r\n]*)?\s*\}?\s*)$'
    )
    current_match = pattern.search(cargo_toml_src)
    if not current_match:
        raise RuntimeError(
            'Could not find `cef = "..."` or `cef = { version = "...", ... }` in root Cargo.toml'
        )
    if current_match.group(2) == major_minor:
        return cargo_toml_src, False
    updated = pattern.sub(rf'\1"{major_minor}"\3', cargo_toml_src, count=1)
    return updated, True


def fetch_text(url: str, headers: dict[str, str] | None = None) -> str:
    req_headers = {"User-Agent": "vetra-cef-updater/1.0"}
    if headers:
        req_headers.update(headers)
    req = urllib.request.Request(url, headers=req_headers)
    with urllib.request.urlopen(req, timeout=45) as resp:
        return resp.read().decode("utf-8")


def parse_slsa_attestation_provenance(
    attestation_stdout: str,
    cef_builds_repo: str,
    fallback_commit: str = "",
) -> tuple[str, str]:
    run_url_match = re.search(
        rf"https://github\.com/{re.escape(cef_builds_repo)}/actions/runs/[0-9]+",
        attestation_stdout,
    )
    sha_match = re.search(
        r'"(?:gitCommit|sha1)":\s*"([0-9a-fA-F]{7,40})"',
        attestation_stdout,
    )
    run_url = (
        run_url_match.group(0)
        if run_url_match
        else f"https://github.com/{cef_builds_repo}/releases"
    )
    valid_fallback = (
        fallback_commit[:7].lower()
        if re.fullmatch(r"[0-9a-fA-F]{7,40}", fallback_commit)
        else ""
    )
    commit_short = (
        sha_match.group(1)[:7].lower()
        if sha_match
        else (valid_fallback or "verified")
    )
    return run_url, commit_short


def format_audited_ci_runs(provenance_entries: list[tuple[str, str]]) -> str:
    unique_entries: list[tuple[str, str]] = []
    for entry in provenance_entries:
        if entry not in unique_entries:
            unique_entries.append(entry)
    if not unique_entries:
        return ""
    distinct_commits = {commit for _, commit in unique_entries}
    if len(distinct_commits) == 1:
        only_commit = unique_entries[0][1]
        runs_joined = ", ".join(run_url for run_url, _ in unique_entries)
        return f"{runs_joined} (commit {only_commit})"
    return ", ".join(f"{run_url} (commit {commit})" for run_url, commit in unique_entries)


def download_and_verify_slsa(
    url: str,
    expected_sha256: str,
    cef_builds_repo: str,
    fallback_commit: str,
) -> tuple[str, str]:
    with tempfile.TemporaryDirectory(prefix="vetra-cef-audit-") as tmp_dir:
        filename = url.rsplit("/", 1)[-1].replace("%2B", "+")
        archive_path = Path(tmp_dir) / filename
        req = urllib.request.Request(url, headers={"User-Agent": "vetra-cef-updater/1.0"})
        hasher = hashlib.sha256()
        with urllib.request.urlopen(req, timeout=300) as resp, archive_path.open("wb") as out:
            while True:
                chunk = resp.read(1024 * 1024)
                if not chunk:
                    break
                hasher.update(chunk)
                out.write(chunk)

        actual_sha = hasher.hexdigest()
        if actual_sha != expected_sha256:
            raise RuntimeError(
                f"Downloaded archive {filename} SHA-256 {actual_sha} != expected {expected_sha256}"
            )

        proc = subprocess.run(
            [
                "gh",
                "attestation",
                "verify",
                str(archive_path),
                "--repo",
                cef_builds_repo,
                "--format",
                "json",
            ],
            capture_output=True,
            text=True,
        )
        if proc.returncode != 0:
            raise RuntimeError(
                f"SLSA attestation verification failed for {filename}:\n{proc.stderr}\n{proc.stdout}"
            )

        return parse_slsa_attestation_provenance(
            proc.stdout, cef_builds_repo, fallback_commit
        )


def emit_outputs(output_path: str | None, values: dict[str, str]) -> None:
    if output_path:
        with Path(output_path).open("a", encoding="utf-8") as fh:
            for k, v in values.items():
                fh.write(f"{k}={v}\n")
    for k, v in values.items():
        print(f"{k}={v}")


def main() -> int:
    repo_root = Path(__file__).resolve().parents[1]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cef-builds-repo", default=DEFAULT_CEF_BUILDS_REPO)
    parser.add_argument("--github-output", default=os.environ.get("GITHUB_OUTPUT"))
    parser.add_argument("--dry-run", action="store_true")
    args = parser.parse_args()

    if shutil.which("gh") is None and not args.dry_run:
        raise RuntimeError("GitHub CLI (`gh`) is required for SLSA provenance verification")

    crates_data = json.loads(fetch_text(CRATES_IO_CEF_URL))
    latest_crate_ver, target_short_ver = select_latest_stable_cef_crate(crates_data)
    print(f"Latest stable `cef` crate on crates.io: {latest_crate_ver} (CEF {target_short_ver})")

    gh_headers = {"Accept": "application/vnd.github+json"}
    token = os.environ.get("GH_TOKEN") or os.environ.get("GITHUB_TOKEN")
    if token:
        gh_headers["Authorization"] = f"Bearer {token}"

    releases_url = f"https://api.github.com/repos/{args.cef_builds_repo}/releases?per_page=30"
    releases_data = json.loads(fetch_text(releases_url, gh_headers))
    matched = find_matching_complete_release(releases_data, target_short_ver)
    if matched is None:
        print(
            f"No complete 6-platform release for CEF {target_short_ver} in {args.cef_builds_repo} yet; waiting."
        )
        emit_outputs(args.github_output, {"updated": "false"})
        return 0

    download_cef_path = repo_root / "crates" / "download-cef" / "src" / "lib.rs"
    cargo_toml_path = repo_root / "Cargo.toml"
    cargo_lock_path = repo_root / "Cargo.lock"

    download_cef_src = download_cef_path.read_text(encoding="utf-8")
    current_pinned = parse_current_pinned_release(download_cef_src)
    cargo_lock_src = cargo_lock_path.read_text(encoding="utf-8")

    # Verify sidecar SHA-256 and args.gn across all 6 platforms first (lightweight HTTP reads).
    verified_digests: dict[str, str] = {}
    for plat in PLATFORMS:
        sidecar_text = fetch_text(matched.sha_urls[plat])
        sidecar_sha = sidecar_text.split()[0].strip().lower()
        if not re.fullmatch(r"[0-9a-f]{64}", sidecar_sha):
            raise RuntimeError(f"Invalid .sha256 sidecar for {plat}: {sidecar_text!r}")
        api_sha = matched.api_digests.get(plat)
        if api_sha and api_sha != sidecar_sha:
            raise RuntimeError(
                f"SHA-256 mismatch on {plat}: GitHub API digest {api_sha} != sidecar {sidecar_sha}"
            )
        verified_digests[plat] = sidecar_sha

    lock_has_latest_crate = f'version = "{latest_crate_ver}"' in cargo_lock_src
    already_pinned = (
        current_pinned.short_version == matched.short_version
        and current_pinned.full_version == matched.full_version
        and current_pinned.release_tag == matched.release_tag
        and current_pinned.digests == verified_digests
        and lock_has_latest_crate
    )
    if already_pinned:
        print(f"Vetra is already up to date with {matched.release_tag} ({latest_crate_ver}).")
        emit_outputs(args.github_output, {"updated": "false"})
        return 0

    for plat in PLATFORMS:
        args_gn_text = fetch_text(matched.gn_urls[plat])
        validate_args_gn(plat, args_gn_text)
        print(f"Verified patent-clean args.gn for {plat}")

    if args.dry_run:
        print(f"[dry-run] Would update to {latest_crate_ver} / {matched.release_tag}")
        emit_outputs(
            args.github_output,
            {
                "updated": "true",
                "cef_crate_version": latest_crate_ver,
                "release_tag": matched.release_tag,
            },
        )
        return 0

    provenance_entries: list[tuple[str, str]] = []
    for plat in PLATFORMS:
        print(f"Verifying SLSA build provenance for {plat}...")
        provenance_entries.append(
            download_and_verify_slsa(
                matched.tar_urls[plat],
                verified_digests[plat],
                args.cef_builds_repo,
                matched.target_commitish,
            )
        )
    audited_ci_run = format_audited_ci_runs(provenance_entries)

    cargo_toml_src = cargo_toml_path.read_text(encoding="utf-8")
    new_cargo_toml, toml_changed = rewrite_cargo_toml_cef_version(cargo_toml_src, latest_crate_ver)
    if toml_changed:
        cargo_toml_path.write_text(new_cargo_toml, encoding="utf-8")

    new_download_cef = rewrite_pinned_cef_releases(
        download_cef_src,
        short_version=matched.short_version,
        full_version=matched.full_version,
        release_tag=matched.release_tag,
        audited_ci_run=audited_ci_run,
        digests=verified_digests,
    )
    download_cef_path.write_text(new_download_cef, encoding="utf-8")

    if not lock_has_latest_crate or toml_changed:
        subprocess.run(
            ["cargo", "update", "-p", "cef", "-p", "cef-dll-sys"],
            cwd=repo_root,
            check=True,
        )

    branch_slug = re.sub(r"[^0-9A-Za-z._-]+", "-", matched.release_tag)
    emit_outputs(
        args.github_output,
        {
            "updated": "true",
            "cef_crate_version": latest_crate_ver,
            "short_version": matched.short_version,
            "release_tag": matched.release_tag,
            "audited_ci_run": audited_ci_run,
            "branch": f"chore/cef-{branch_slug}",
        },
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
