# Vetra — Project Vision & Engineering Rules

## Communication with the User

- The user is a browser user, not a Rust developer, and does not read the codebase.
- In chat, describe behavior, options, and trade-offs in plain user-visible terms (what happens on screen, what feels different) instead of internal Rust/Win32/CEF identifiers, function names, constants, or jargon (like `scrim`, `main_hwnd`, `on_apply()`, `to_rect`, `SCRIM_SETTLE_HOLD`).

## Vision & Goals

**Vetra** is a fast, lightweight native desktop browser written from scratch in **Rust** (Windows first, cross-platform architecture from day one, with a platform-independent core reusable on mobile).

### Core Pillars
1. **Speed & low footprint** — 100% native GPU-rendered UI (no Electron/React/web UI for browser chrome), zero lag with hundreds of tabs, aggressive out-of-the-box unloading of inactive tabs.
2. **Pixel-level panel customization** — layout and styling of browser chrome panels driven by an external user `theme.css` (CSS subset: flex/grid, sizing, spacing, colors, gradients, borders, border-radius, `order`, `opacity`, `transition`, `:hover`, state classes) with live hot-reload and no browser recompilation.
3. **Scriptable panel behavior** — embedded lightweight scripting engine (**QuickJS** via `rquickjs`, ES2020+ JS, no heavy V8 and no DOM) controlling panels, hotkeys, auto-hide, and tab lifecycle through an explicit Rust API with hot-reload (`init.js`).
4. **Decoupled web rendering engine** — strict `WebEngine` trait boundary between chrome/core and the rendering engine. Starts with **Blink (CEF)** in native child-window mode (with GPUI `WindowKind::PopUp` overlays when needed), designed so **Servo** or another experimental engine can be plugged in later as a second backend.

## Architecture (Cargo Workspace)

- `crates/vetra-core` — platform-independent core: tab/group/tree/split model, persistent per-tab Back/Forward chains (`session.cfg` + `TabEngineNavBridge`), global browsing history (`history.cfg`), LRU/idle unload policy, persistent `favicons.cache`, URL normalization, CSS subset parser (`cssparser`), QuickJS scripting engine (`rquickjs`).
- `crates/vetra-engine` — `WebEngine` trait, `EngineEvent`, `ViewportRect`, `EngineError`, and `StubEngine` for headless/UI-only testing.
- `crates/vetra-engine-cef` — Blink backend on `cef` (native child `HWND` on Windows, real process/browser teardown on `unload_tab`, multi-process subprocess hook).
- `crates/vetra-ui` — native GPU UI on **GPUI** (`gpui` + `gpui_platform`), unified M3 + physical spring motion system (`motion`), CSS-to-GPUI bridge (`style_bridge`), reusable GPUI widget kit (`widgets`) for menus/dialogs/`vetra://` pages, and live `notify` hot-reload for `theme.css` and `init.js`.
- `crates/vetra-app` — desktop binary wiring subprocess entry, user profile bootstrap (`profile/theme.css`, `profile/init.js`), `WebEngine`, and `vetra-ui`.
- `crates/download-cef` — workspace `[patch.crates-io]` replacement for `download-cef 3.0.1`: resolves patent-clean minimal CEF binaries built with `proprietary_codecs=true` and `ffmpeg_branding="Chromium"` (OS media decoders on Windows/macOS for H.264/AAC/HEVC playback on Twitch/MSE, plus `is_component_ffmpeg=true` swappable `libffmpeg.so` on Linux), enforces git-pinned SHA-256 digests across all 6 platforms (`PINNED_CEF_RELEASES`), and caches verified `.tar.bz2` archives in `%LOCALAPPDATA%\Vetra\cef-cache`.

## Subsystem Engineering Guides (`docs/agents/`)

To keep root `AGENTS.md` fast and well below agent rule-size limits (`24 KB`), detailed subsystem invariants live in dedicated files under `docs/agents/`. **Read the relevant guide before editing code in that area:**

| Guide | Must read before touching | Covered invariants & procedures |
| :--- | :--- | :--- |
| [`docs/agents/dependencies-and-cef.md`](docs/agents/dependencies-and-cef.md) | `Cargo.toml`, `Cargo.lock`, `crates/download-cef`, `crates/vetra-ui/build.rs`, `credits_data.rs`, `scripts/update_cef.py`, bundled fonts/icons/assets | Latest stable dependency policy (ask before pre-releases), `vetra://credits` license/NOTICE audit & auto-collected inventory, **CEF Upgrade & Checksum Pinning Procedure** (`vetra-browser/cef-builds` SLSA provenance & 6-platform SHA-256 pins). |
| [`docs/agents/cef-and-windowing.md`](docs/agents/cef-and-windowing.md) | `crates/vetra-engine`, `crates/vetra-engine-cef`, Win32/DWM/HWND handling (`crates/vetra-ui/src/platform/`), tab switching, focus/hotkeys, `fullscreen_anim.rs`, `tests/smoke/` | No sync Win32/CEF calls inside GPUI borrows, no `Mutex` across Win32/CEF calls, child-HWND `do_close -> 1` contract, **unclipped GPUI `WS_EX_NOREDIRECTIONBITMAP` host backdrop & `120ms` Z-ordered CEF tab-switch overlap**, same-`TabId` `Browser::is_same` unload/reload guards, `TabEngineNavBridge` cross-restart Back/Forward & unified `history.cfg` visits, cross-focus/non-Latin shortcut normalization, `cef 158.1` `CefStringList` & `Weak` callback lifetimes, Windows fullscreen DWM/DXGI animator, off-screen popup `WM_PAINT` smoke polling. |
| [`docs/agents/ui-and-theming.md`](docs/agents/ui-and-theming.md) | `crates/vetra-ui` (`window/`, `widgets/`, `style_bridge.rs`, `motion/`, `dialogs/`, `pages/`, `platform/`), `assets/default_theme.css`, `crates/vetra-core/src/style/` | Vector SVG icons only (no Unicode glyphs/emoji), `16px` typography scale, `ButtonSize::Lg` (`Select` parity) & shrink-wrapped `TextLink`, GPUI `0.3` `Stateful<Div>` & stationary/window-leave hover sync, shared `.active` & overrides-only `theme.css` cascade, `WindowKind::PopUp` 1:1 DWM surface & `deferred(anchored())` overlays, M3 + physical spring animations everywhere, shared animated modal `DialogShell` + `ModalOverlayDriver` + zero-copy `SourceConstantAlpha` scrim fade, non-pressable selection switches vs. action buttons, concentric inner corner radii (axis-aligned `overflow_hidden`), permanent Fluent scrollbars & sibling `VerticalScrollbar` ordering, pre-layout device-pixel snapping, tab context menu & deferred menu items (pin, mute, reopen closed tab), toolbar & in-strip drag-and-drop invariants. |

## Local Dev Notes (Windows)

- Build/test commands (`cargo check`, `cargo test`, `cargo build`) require MSVC `link.exe` and (on first run) network access for crates / CEF binaries.
- On this dev machine, `D:\Projects\Vetra\target` is an NTFS junction to `C:\Users\alexw\AppData\Local\cargo-target\Vetra` so Cargo artifacts, `.pdb` linking, and `libcef.dll` live on the NVMe SSD (`C:`) while keeping `target\debug\vetra.exe` at its standard workspace path. Because the Windows sandbox blocks access to targets outside the workspace and hides desktop processes from `Get-Process`, run Cargo commands that touch `target\` (`cargo build`, `cargo check`, `cargo test`, `cargo clippy`, `cargo run`), commands inspecting `target\`, and `Get-Process vetra` directly with `BypassSandbox: true` instead of failing in the sandbox first; keep read-only workspace commands (`cargo fmt --check`, read-only `git`) inside the sandbox.
- Use `VETRA_ENGINE=stub` or `--no-default-features` to launch/check the GPUI shell without initializing CEF.
- User profiles live in the OS app-data directory by default (`%LOCALAPPDATA%\Vetra\profile` on Windows, `~/Library/Application Support/Vetra/profile` on macOS, `$XDG_DATA_HOME/vetra/profile` or `~/.local/share/vetra/profile` on Linux via `vetra_core::default_profile_dir`); pass `VETRA_PROFILE_DIR=<path>` to isolate test or portable runs (every `tests/smoke/` child spawn MUST pass `VETRA_PROFILE_DIR` so tests never touch the user's real profile).
- Use `VETRA_LOG=<trace|debug|info|warn|error|off>` (default `info`) to control log verbosity in stdout and `<profile>/vetra.log` while keeping third-party crates capped at `warn` (`RUST_LOG` remains a low-level fallback when `VETRA_LOG` is unset).
- Always pass `--workspace` for fast unit-test runs (`cargo test --workspace --lib`) rather than `-p <crate> --lib`: per-package invocations change Cargo feature unification on `gpui`/`tracing` and trigger a ~90s full rebuild of `gpui`.
- Never kill a user-launched `vetra.exe` process yourself. Check `Get-Process vetra` **immediately before** running a command that links or runs `target\debug\vetra.exe` (`cargo build`, `cargo test --workspace`, `tests/smoke/`) — never earlier before edits or `--lib` unit tests — or if linking fails with `os error 5` / `LNK1104`. If `vetra.exe` is still running at that exact moment, ask the user to close it via the interactive question prompt (`ask_question`, so the app triggers an audible notification) and wait for confirmation.
- `ensure_profile_files` in `crates/vetra-app/src/main.rs` calls both `ensure_user_theme_file` and `ensure_user_script_file` on every startup — seeding `profile/theme.css` and `profile/init.js` when missing and automatically migrating untouched legacy seeded copies (`LEGACY_DEFAULT_THEMES` / `LEGACY_DEFAULT_SCRIPTS`) without overwriting user edits. Whenever `assets/default_init.js` changes, append the previous default template to `LEGACY_DEFAULT_SCRIPTS` in `crates/vetra-core/src/script.rs` so existing untouched profiles across any working directory upgrade automatically on launch.

## Cross-Cutting Engineering Rules & Verification Gate

1. **Verify crate/API contracts in source before coding**: when integrating new CEF handlers or GPUI window/focus/input APIs, inspect the exact local crate signatures and docs first rather than coding from memory.
2. **Logging levels, `VETRA_LOG` & `init.js` `vetra.log` contract**: routine operational diagnostics (tab switches, loading-state ticks, favicon updates, fullscreen transitions, child-host attach, renderer teardown on tab unload) MUST log at `debug` or `trace`, reserving `info` for high-level lifecycle milestones (such as startup) and explicit `info` script logs. In QuickJS (`crates/vetra-core/src/script.rs`), expose `vetra.log.{trace,debug,info,warn,error}(...args)` with `vetra.log(...args)` as shorthand for `info` (never expose a global `console`), keep `assets/default_init.js` silent out of the box (commented examples only), and resolve runtime log filtering via `VETRA_LOG` (`vetra_core::resolve_log_filter`, falling back to `RUST_LOG` then `DEFAULT_LOG_FILTER = "vetra=info,warn"`).
3. **Verification gate (tiered by scope)**:
   - **Core lifecycle, windowing, engine, or PE resources**: never report a core browser feature or bugfix as done on `cargo build` alone. Every change touching Win32/HWND/GPUI window behavior, binary resources, `WebEngine`/CEF, or tab lifecycle (launch, open tab, switch tab, navigate, unload, close tab, close last tab, clean window close) must be covered by automated tests (including live `vetra.exe` CEF tests in `crates/vetra-app/tests/smoke/`) and pass `cargo test --workspace` with zero panics, zero `RefCell` errors, and zero `FATAL` logs.
   - **Cosmetic, string, style, or pure `vetra-core` tweaks**: for minor text/formatting, CSS bridge, or pure model edits that do not affect Win32/CEF/window lifecycle or PE resources, verify with `cargo test --workspace --lib` (~7s) plus `cargo build` instead of launching the full live CEF `tests/smoke/` suite on every tweak.
   - **No new compiler warnings**: never leave new compiler warnings (`dead_code`, unused helpers/fields, etc.) introduced by your edits when wrapping up or offering to commit — remove dead code left behind after changing approach before finishing.

## Git & Commit Conventions

- Use Conventional Commits in English: `<type>(<scope>): <imperative summary>` (or `<type>: <summary>` for repo-wide changes), lowercase summary without a trailing period — types `feat`, `fix`, `perf`, `refactor`, `test`, `docs`, `build`, `chore`; scopes matching crates or areas (`core`, `engine`, `cef`, `ui`, `app`, `download-cef`, `i18n`, `smoke`, `agents`).
- Do not run `git log` before committing just to check commit message style.
