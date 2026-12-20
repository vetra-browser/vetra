<p align="center">
  <img src="assets/icon.svg" width="96" height="96" alt="Vetra Logo" />
</p>

<h1 align="center">Vetra</h1>

<p align="center">
  <strong>Fast, lightweight native desktop browser written from scratch in Rust.</strong><br />
  100% GPU-rendered native UI &middot; Live CSS panel customization &middot; QuickJS scripting &middot; Decoupled web engine
</p>

---

## Overview

**Vetra** replaces bloated web-based browser shells with a tiny, responsive native GPU UI built on **GPUI**, paired with aggressive inactive-tab freeze/discard and a clean trait boundary around the web rendering engine.

### Core Pillars

1. **Speed & low memory footprint** — 100% native GPU-rendered browser chrome (no Electron, React, or HTML/JS UI), zero lag across hundreds of tabs, and automatic LRU/idle tab freeze & process teardown out of the box.
2. **Pixel-level CSS panel customization** — layout and appearance of browser panels (`#tab-bar`, `#url-bar`, tabs, controls) are driven by an external user `profile/theme.css` (flex/grid, sizing, spacing, colors, gradients, borders, radii, `order`, `opacity`, transitions, `:hover`, and state classes) with live hot-reload and zero recompilation.
3. **Scriptable behavior without V8 bloat** — embedded lightweight **QuickJS** (`rquickjs`, ES2020+) engine executing `profile/init.js` with live hot-reload to script panels, auto-hide rules, custom hotkeys (layout-independent across Latin and Cyrillic layouts), and tab lifecycle hooks.
4. **Decoupled web rendering engine** — strict `WebEngine` trait boundary separating browser core & UI from web content rendering. Ships with **Blink (CEF)** in native child-window mode (backed by first-party codecs-enabled builds from [`vetra-browser/cef-builds`](https://github.com/vetra-browser/cef-builds)) plus a headless `StubEngine` for instant UI-only development and testing.

## Workspace Architecture

| Crate | Responsibility |
| :--- | :--- |
| `crates/vetra-core` | Platform-independent core: tab/LRU discard model, URL normalization, localization, CSS subset parser (`cssparser`), and QuickJS runtime (`rquickjs`). |
| `crates/vetra-engine` | Engine-agnostic `WebEngine` trait, `EngineEvent`, `ViewportRect`, and headless `StubEngine`. |
| `crates/vetra-engine-cef` | Blink/Chromium backend on `cef` (native child window embedding, cross-focus shortcut interception, favicon pipeline, and full renderer teardown on tab discard). |
| `crates/vetra-ui` | Native GPU chrome on **GPUI**, CSS-to-GPUI style bridge, reusable vector widget kit (`vetra://settings`, `vetra://about`, `vetra://credits`, popup menus), and `notify` hot-reload. |
| `crates/vetra-app` | Desktop executable wiring multi-process CEF entry, profile bootstrap (`profile/theme.css`, `profile/init.js`), and the GPUI application shell. |
| `crates/download-cef` | Workspace `[patch.crates-io]` resolver enforcing git-pinned SHA-256 checksums for first-party H.264/AAC/HEVC-enabled CEF archives from [`vetra-browser/cef-builds`](https://github.com/vetra-browser/cef-builds). |

## Building & Development

### Prerequisites (Windows)

- **Rust** (latest stable toolchain, `x86_64-pc-windows-msvc` or `aarch64-pc-windows-msvc`)
- **Visual Studio Build Tools / MSVC** (`link.exe`, Windows 10/11 SDK) + **CMake** & **Ninja** (`winget install Ninja-build.Ninja`)

### Build & Run

```powershell
# Full browser with Blink (CEF) backend
cargo run

# UI-only shell with StubEngine (skips CEF initialization)
$env:VETRA_ENGINE = "stub"
cargo run

# Fast workspace unit tests
cargo test --workspace --lib

# Full workspace verification (unit tests + live CEF integration suite)
cargo test --workspace
```

Verified CEF `.tar.bz2` archives are cached in `%LOCALAPPDATA%\Vetra\cef-cache` (`~/Library/Caches/Vetra/cef-cache` on macOS, `$XDG_CACHE_HOME/vetra/cef-cache` on Linux, overrideable via `VETRA_CEF_CACHE_DIR`) so `debug`/`release` builds and `cargo clean` reuse archives offline without re-downloading.

## Live Customization

On first launch, Vetra seeds a portable `profile/` directory with:

- `profile/theme.css` — edit colors, gradients, spacing, border radii, panel order, or visibility and save to hot-reload the native GPU UI immediately.
- `profile/init.js` — bind custom shortcuts (`vetra.bind("Ctrl+Shift+S", () => ...)`), toggle panels, or automate tab management on the fly.
