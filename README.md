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

**Vetra** replaces bloated web-based browser shells with a tiny, responsive native GPU UI built on **GPUI**, paired with aggressive inactive-tab unloading and a clean trait boundary around the web rendering engine.

### Core Pillars

1. **Speed & low memory footprint** — 100% native GPU-rendered browser chrome (no Electron, React, or HTML/JS UI), zero lag across hundreds of tabs, and automatic LRU/idle tab unloading & process teardown out of the box.
2. **Customizable panels & pixel-level CSS theming** — add up to 4 panels on any edge (top, bottom, left, and right — with vertical tab strips, a movable bookmarks bar toggled via `Ctrl+Shift+B`, inline button/address-bar packing, resizable full-height or inset side panels, drag-and-drop items, auto-deleting empty panels, per-panel auto-hide including favicon-only floating side panels with `Ctrl+Alt+Z` / `Ctrl+Shift+/` toggle, movable window controls & separators, Undo/Redo), with panel appearance (`.panel`, `#chrome`, `#chrome-bottom`, `#chrome-left`, `#chrome-right`, `#tab-bar`, `#url-bar`, `#bookmarks-bar`, tabs, controls) driven by an external user `profile/theme.css` with live hot-reload and zero recompilation.
3. **Scriptable behavior without V8 bloat** — embedded lightweight **QuickJS** (`rquickjs`, ES2020+) engine executing `profile/init.js` with live hot-reload to script panels, auto-hide rules, custom hotkeys (layout-independent across Latin and Cyrillic layouts), and tab lifecycle hooks.
4. **Decoupled web rendering engine** — strict `WebEngine` trait boundary separating browser core & UI from web content rendering. Ships with **Blink (CEF)** in native child-window mode (backed by first-party patent-clean builds with OS media decoders from [`vetra-browser/cef-builds`](https://github.com/vetra-browser/cef-builds)) plus a headless `StubEngine` for instant UI-only development and testing.

## Workspace Architecture

| Crate | Responsibility |
| :--- | :--- |
| `crates/vetra-core` | Platform-independent core: tab/LRU unload model, bookmarks (nested folders, search, persistence), history, downloads, permissions, site security/certificate metadata, zoom, search engines, persistent favicon cache, URL normalization, localization, CSS subset parser (`cssparser`), and QuickJS runtime (`rquickjs`). |
| `crates/vetra-engine` | Engine-agnostic `WebEngine` trait, `EngineEvent`, `ViewportRect`, and headless `StubEngine`. |
| `crates/vetra-engine-cef` | Blink/Chromium backend on `cef` (native child window embedding, cross-focus shortcut interception, favicon pipeline, and full renderer teardown on tab unload). |
| `crates/vetra-ui` | Native GPU chrome on **GPUI**, CSS-to-GPUI style bridge, reusable vector widget kit (`vetra://newtab`, `vetra://bookmarks`, `vetra://history`, `vetra://downloads`, `vetra://settings`, `vetra://about`, `vetra://credits`, address-bar bookmark popup, find-in-page bar, site info popup & certificate viewer, popup menus), and `notify` hot-reload. |
| `crates/vetra-app` | Desktop executable wiring multi-process CEF entry, profile bootstrap (`profile/theme.css`, `profile/init.js`), and the GPUI application shell. |
| `crates/download-cef` | Workspace `[patch.crates-io]` resolver enforcing git-pinned SHA-256 checksums for SLSA-attested first-party patent-clean CEF archives (OS media decoders on Windows/macOS, swappable system `libffmpeg.so` on Linux) from [`vetra-browser/cef-builds`](https://github.com/vetra-browser/cef-builds). |

## Building & Development

> **Platform status:** Currently tested and built in full on **Windows** (CI runs full desktop Clippy, tests, and build on Windows). On **Linux**, CI checks the platform-independent crates (`vetra-core`, `vetra-engine`, `download-cef`); **macOS** is not yet covered by CI.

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

# Enable debug logging in stdout and vetra.log (trace | debug | info | warn | error | off)
$env:VETRA_LOG = "debug"
cargo run

# Fast workspace unit tests
cargo test --workspace --lib

# Full workspace verification (unit tests + live CEF integration suite)
cargo test --workspace
```

Verified CEF `.tar.bz2` archives are cached in `%LOCALAPPDATA%\Vetra\cef-cache` (`~/Library/Caches/Vetra/cef-cache` on macOS, `$XDG_CACHE_HOME/vetra/cef-cache` on Linux, overrideable via `VETRA_CEF_CACHE_DIR`) so `debug`/`release` builds and `cargo clean` reuse archives offline without re-downloading.

## Live Customization

On first launch, Vetra seeds a per-user profile directory (`%LOCALAPPDATA%\Vetra\profile` on Windows, `~/Library/Application Support/Vetra/profile` on macOS, `$XDG_DATA_HOME/vetra/profile` or `~/.local/share/vetra/profile` on Linux; overridable via `VETRA_PROFILE_DIR` and accessible directly from `vetra://about`) with live hot-reloaded configuration files:

- `settings.cfg` — general preferences, tab behavior/sizing, and multi-binding keyboard shortcuts (`shortcut.<action> = ...`, layout-independent across Latin and Cyrillic layouts), editable visually in `vetra://settings` or in a text editor with live hot-reload.
- `theme.css` — overrides-only CSS layered on top of Vetra's default theme. Edit colors, gradients, spacing, border radii, transitions, panel order, or visibility and save to hot-reload the native GPU UI immediately.
- `init.js` — QuickJS (`ES2020+`) script hot-reloaded on save for custom shortcuts, panel automation, and tab hooks (empty of active code by default; user edits are preserved across updates):
  - `vetra.bind(shortcut, handler)` — layout-independent hotkeys (e.g. `"Ctrl+B"`, `"Ctrl+Shift+S"` across Latin and Cyrillic keyboard layouts).
  - `vetra.on(event, handler)` — browser lifecycle hooks (`"tab_activated"`, `"pointer_top_edge"`).
  - `vetra.ui.setPanelVisible(panel, visible)` — show or hide `"tab-bar"` and `"url-bar"`.
  - `vetra.tabs` — `open(url)`, `closeActive()`, `navigate(url)`, `activate(index)`, `unloadInactive()`.
  - `vetra.log` — `vetra.log.trace(...)`, `vetra.log.debug(...)`, `vetra.log.info(...)`, `vetra.log.warn(...)`, `vetra.log.error(...)`, plus `vetra.log(...)` as shorthand for `info` (multiple arguments are joined with spaces).

### Logging (`vetra.log` & `VETRA_LOG`)

Vetra writes logs to `vetra.log` inside the active profile directory (reset on each launch) and standard output. By default, Vetra logs at `info` while keeping third-party dependencies capped at `warn`.

Set `VETRA_LOG` to `trace`, `debug`, `info`, `warn`, `error`, or `off` (case-insensitive) to adjust verbosity without raw filter syntax. When `VETRA_LOG` is unset, standard `RUST_LOG` directives remain supported as a low-level fallback.

## License & Contributing

Vetra is licensed under the **GNU General Public License v3.0** (`GPL-3.0-only`) — see [LICENSE](LICENSE).

Pull requests are not accepted at this time; feel free to open an issue to report bugs or suggest ideas.
