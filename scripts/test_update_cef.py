import unittest
from pathlib import Path

import update_cef

PLATFORMS = [
    "windows64",
    "windowsarm64",
    "linux64",
    "linuxarm64",
    "macosarm64",
    "macosx64",
]


def sample_args_gn(platform: str, branding: str = "Chromium", proprietary: bool = True) -> str:
    lines = [
        "is_official_build = true",
        f"proprietary_codecs = {'true' if proprietary else 'false'}",
        f'ffmpeg_branding = "{branding}"',
        "symbol_level = 0",
    ]
    if platform.startswith("linux"):
        lines.append("is_component_ffmpeg = true")
    return "\n".join(lines) + "\n"


def build_mock_release(full_ver: str, release_tag: str, sha_prefix: str = "a") -> tuple[dict, dict[str, str]]:
    assets = []
    text_by_url: dict[str, str] = {}
    for idx, plat in enumerate(PLATFORMS):
        sha = f"{sha_prefix}{idx}" * 32
        sha = sha[:64]
        stem = f"cef_binary_{full_ver}_{plat}_minimal"
        tar_url = f"https://example.invalid/{release_tag}/{stem}.tar.bz2"
        sha_url = f"https://example.invalid/{release_tag}/{stem}.tar.bz2.sha256"
        gn_url = f"https://example.invalid/{release_tag}/{stem}.args.gn"
        assets.extend(
            [
                {"name": f"{stem}.tar.bz2", "browser_download_url": tar_url, "digest": f"sha256:{sha}"},
                {"name": f"{stem}.tar.bz2.sha256", "browser_download_url": sha_url},
                {"name": f"{stem}.args.gn", "browser_download_url": gn_url},
            ]
        )
        text_by_url[sha_url] = f"{sha}  {stem}.tar.bz2\n"
        text_by_url[gn_url] = sample_args_gn(plat)
    release = {
        "tag_name": release_tag,
        "target_commitish": "main",
        "draft": False,
        "prerelease": False,
        "assets": assets,
    }
    return release, text_by_url


class UpdateCefTests(unittest.TestCase):
    def test_selects_highest_stable_cef_crate_ignoring_backports_and_yanked(self):
        crates_payload = {
            "versions": [
                # Newer backport on 156 branch uploaded most recently:
                {"num": "156.7.0+156.0.31", "yanked": False},
                # Yanked 160 release:
                {"num": "160.0.0+160.0.1", "yanked": True},
                # Prerelease:
                {"num": "160.0.0-beta.1+160.0.1", "yanked": False},
                # True latest stable:
                {"num": "158.1.1+158.0.7", "yanked": False},
                {"num": "158.1.0+158.0.7", "yanked": False},
            ]
        }
        crate_ver, short_ver = update_cef.select_latest_stable_cef_crate(crates_payload)
        self.assertEqual(crate_ver, "158.1.1+158.0.7")
        self.assertEqual(short_ver, "158.0.7")

    def test_prefers_newest_complete_revision_release_for_short_version(self):
        full_ver = "158.0.7+g8900448+chromium-158.0.8127.108"
        r1, _ = build_mock_release(full_ver, full_ver, sha_prefix="1")
        r2, _ = build_mock_release(full_ver, f"{full_ver}-r2", sha_prefix="2")
        # Incomplete r3 (missing macosx64):
        r3, _ = build_mock_release(full_ver, f"{full_ver}-r3", sha_prefix="3")
        r3["assets"] = [a for a in r3["assets"] if "macosx64" not in a["name"]]

        chosen = update_cef.find_matching_complete_release([r1, r3, r2], "158.0.7")
        self.assertIsNotNone(chosen)
        assert chosen is not None
        self.assertEqual(chosen.release_tag, f"{full_ver}-r2")
        self.assertEqual(chosen.full_version, full_ver)

    def test_validates_args_gn_rejects_chrome_ffmpeg_branding_or_missing_linux_component(self):
        update_cef.validate_args_gn("windows64", sample_args_gn("windows64"))
        update_cef.validate_args_gn("linux64", sample_args_gn("linux64"))

        with self.assertRaisesRegex(ValueError, "ffmpeg_branding"):
            update_cef.validate_args_gn(
                "windows64", sample_args_gn("windows64", branding="Chrome")
            )
        with self.assertRaisesRegex(ValueError, "proprietary_codecs"):
            update_cef.validate_args_gn(
                "macosarm64", sample_args_gn("macosarm64", proprietary=False)
            )
        with self.assertRaisesRegex(ValueError, "is_component_ffmpeg"):
            update_cef.validate_args_gn(
                "linux64",
                "is_official_build = true\nproprietary_codecs = true\nffmpeg_branding = \"Chromium\"\n",
            )

    def test_rewrites_pinned_cef_releases_and_cargo_toml_cleanly(self):
        repo_root = Path(__file__).resolve().parents[1]
        orig_lib = (repo_root / "crates" / "download-cef" / "src" / "lib.rs").read_text(
            encoding="utf-8"
        )
        current = update_cef.parse_current_pinned_release(orig_lib)
        self.assertEqual(current.short_version, "158.0.7")

        new_digests = {plat: f"{i + 1:064x}" for i, plat in enumerate(PLATFORMS)}
        rewritten = update_cef.rewrite_pinned_cef_releases(
            orig_lib,
            short_version="159.0.2",
            full_version="159.0.2+gabcdef0+chromium-159.0.8200.55",
            release_tag="159.0.2+gabcdef0+chromium-159.0.8200.55-r2",
            audited_ci_run="https://github.com/vetra-browser/cef-builds/actions/runs/99999 (commit 1234567)",
            digests=new_digests,
        )
        reparsed = update_cef.parse_current_pinned_release(rewritten)
        self.assertEqual(reparsed.short_version, "159.0.2")
        self.assertEqual(reparsed.full_version, "159.0.2+gabcdef0+chromium-159.0.8200.55")
        self.assertEqual(reparsed.release_tag, "159.0.2+gabcdef0+chromium-159.0.8200.55-r2")
        self.assertEqual(reparsed.digests, new_digests)

        orig_cargo = (repo_root / "Cargo.toml").read_text(encoding="utf-8")
        new_cargo, changed = update_cef.rewrite_cargo_toml_cef_version(orig_cargo, "159.2.1+159.0.2")
        self.assertTrue(changed)
        self.assertIn('cef = { version = "159.2", default-features = false }', new_cargo)

    def test_parses_slsa_git_commit_and_aggregates_multi_run_provenance_ignoring_branch_commitish(
        self,
    ):
        full_ver = "158.0.7+g8900448+chromium-158.0.8127.108"
        rel, _ = build_mock_release(full_ver, f"{full_ver}-r2", sha_prefix="2")
        chosen = update_cef.find_matching_complete_release([rel], "158.0.7")
        assert chosen is not None
        # Branch name `target_commitish: "main"` must never be treated as a commit SHA.
        self.assertEqual(chosen.target_commitish, "")

        slsa_win_json = """[
          {
            "verificationResult": {
              "statement": {
                "predicate": {
                  "buildDefinition": {
                    "resolvedDependencies": [
                      {
                        "uri": "git+https://github.com/vetra-browser/cef-builds@refs/heads/main",
                        "digest": {"gitCommit": "787db3476705596fd5750305feab36b98f9d546b"}
                      }
                    ]
                  },
                  "runDetails": {
                    "metadata": {
                      "invocationId": "https://github.com/vetra-browser/cef-builds/actions/runs/50740697793/attempts/1"
                    }
                  }
                }
              }
            }
          }
        ]"""
        slsa_linux_json = slsa_win_json.replace("50740697793", "50902257917").replace(
            "787db3476705596fd5750305feab36b98f9d546b",
            "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678",
        )

        win_entry = update_cef.parse_slsa_attestation_provenance(
            slsa_win_json, "vetra-browser/cef-builds", chosen.target_commitish
        )
        self.assertEqual(
            win_entry,
            ("https://github.com/vetra-browser/cef-builds/actions/runs/50740697793", "787db34"),
        )

        # Single run or multiple runs at the same commit collapse cleanly:
        same_commit = update_cef.format_audited_ci_runs(
            [
                win_entry,
                win_entry,
                (
                    "https://github.com/vetra-browser/cef-builds/actions/runs/50902257917",
                    "787db34",
                ),
            ]
        )
        self.assertEqual(
            same_commit,
            "https://github.com/vetra-browser/cef-builds/actions/runs/50740697793, "
            "https://github.com/vetra-browser/cef-builds/actions/runs/50902257917 (commit 787db34)",
        )

        # Distinct commits across re-runs preserve per-run commit SHAs:
        linux_entry = update_cef.parse_slsa_attestation_provenance(
            slsa_linux_json, "vetra-browser/cef-builds", ""
        )
        multi_commit = update_cef.format_audited_ci_runs([win_entry, linux_entry])
        self.assertEqual(
            multi_commit,
            "https://github.com/vetra-browser/cef-builds/actions/runs/50740697793 (commit 787db34), "
            "https://github.com/vetra-browser/cef-builds/actions/runs/50902257917 (commit a1b2c3d)",
        )


if __name__ == "__main__":
    unittest.main()
