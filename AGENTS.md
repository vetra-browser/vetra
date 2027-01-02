# Vetra — Project Vision & Engineering Rules

## Communication with the User

- The user is a browser user, not a Rust developer, and does not read the codebase.
- In chat, describe behavior, options, and trade-offs in plain user-visible terms (what happens on screen, what feels different) instead of internal Rust/Win32/CEF identifiers, function names, constants, or jargon (like `scrim`, `main_hwnd`, `on_apply()`, `to_rect`, `SCRIM_SETTLE_HOLD`).

## Vision & Goals

**Vetra** is a fast, lightweight native desktop browser written from scratch in **Rust** (Windows first, cross-platform architecture from day one, with a platform-independent core reusable on mobile).

### Core Pillars
1. **Speed & low footprint** — 100% native GPU-rendered UI (no Electron/React/web UI for browser chrome), zero lag with hundreds of tabs, aggressive out-of-the-box unloading of inactive tabs.
2. **Pixel-level panel customization** — layout and styling of browser chrome panels driven by an external user `theme.css` (CSS subset with live hot-reload, no browser recompilation).
3. **Scriptable panel behavior** — embedded **QuickJS** (`rquickjs`, ES2020+ JS, no V8/DOM) controlling panels, hotkeys, auto-hide, and tab lifecycle through an explicit Rust API with hot-reload (`init.js`).
4. **Decoupled web rendering engine** — strict `WebEngine` trait boundary starting with **Blink (CEF)** in native child-window mode, designed so another engine (e.g. **Servo**) can plug in later.

## Architecture (Cargo Workspace)

- `crates/vetra-core` — platform-independent core: tab/session/history/bookmarks/downloads/permissions/zoom/search-engines/site-info/page-menu/js-dialog models, awake-time idle unload policy, `favicons.cache`, CSS subset parser (`cssparser`), QuickJS scripting engine (`rquickjs`).
- `crates/vetra-engine` — `WebEngine` trait, `EngineEvent`, `ViewportRect`, `EngineError`, and `StubEngine` for headless/UI-only testing.
- `crates/vetra-engine-cef` — Blink backend on `cef` (native child `HWND` on Windows, real process/browser teardown on `unload_tab`, multi-process subprocess hook).
- `crates/vetra-ui` — native GPU UI on **GPUI** (`gpui` + `gpui_platform`), M3 + physical spring motion (`motion`), CSS-to-GPUI bridge (`style_bridge`), reusable widget kit (`widgets`), menus/dialogs/`vetra://` pages, and live `notify` hot-reload for `theme.css` / `init.js`.
- `crates/vetra-app` — desktop binary wiring subprocess entry, profile bootstrap (`profile/theme.css`, `profile/init.js`), `WebEngine`, and `vetra-ui`.
- `crates/download-cef` — `[patch.crates-io]` replacement for `download-cef 3.0.1` resolving first-party patent-clean CEF builds (`proprietary_codecs=true`, `ffmpeg_branding="Chromium"`) with 6-platform SHA-256 pinning (`PINNED_CEF_RELEASES`).

## Subsystem Skills (`.agents/skills/`)

Detailed subsystem invariants live in project skills under `.agents/skills/` (with topic-scoped `references/` files so only relevant context is loaded). **Read the matching skill before editing code in that area:**

| Skill | Must read before touching |
| :--- | :--- |
| `vetra-ui` (`.agents/skills/vetra-ui/SKILL.md`) | `crates/vetra-ui`, `assets/default_theme.css`, `crates/vetra-core/src/{style,text_input.rs}` |
| `vetra-cef` (`.agents/skills/vetra-cef/SKILL.md`) | `crates/vetra-engine`, `crates/vetra-engine-cef`, `crates/vetra-ui/src/{platform/,fullscreen_anim/}`, `tests/smoke/`, tab/focus/hotkey lifecycle |
| `vetra-security` (`.agents/skills/vetra-security/SKILL.md`) | Sandbox, popups/links, IDN/paste guards, QuickJS limits, profile perms, anonymous mode, site permissions, downloads, TLS/site info |
| `vetra-deps-cef` (`.agents/skills/vetra-deps-cef/SKILL.md`) | `Cargo.toml`, `Cargo.lock`, `crates/download-cef`, `crates/vetra-ui/{build.rs,src/credits_data.rs}`, `scripts/update_cef.py`, bundled fonts/icons/assets |

## Local Dev Notes (Windows)

- Build/test commands (`cargo check`, `cargo test`, `cargo build`) require MSVC `link.exe` and (on first run) network access for crates / CEF binaries.
- If `target\` is an NTFS junction/symlink pointing outside the workspace (e.g. to an SSD), the Windows sandbox blocks access to its target and hides desktop processes from `Get-Process`. Run Cargo commands touching `target\` (`cargo build`, `cargo check`, `cargo test`, `cargo clippy`, `cargo run`), commands inspecting `target\`, and `Get-Process vetra` directly with `BypassSandbox: true`; keep read-only workspace commands (`cargo fmt --check`, read-only `git`) inside the sandbox.
- Use `VETRA_ENGINE=stub` or `--no-default-features` to launch/check the GPUI shell without initializing CEF.
- User profiles live in the OS app-data dir by default (`%LOCALAPPDATA%\Vetra\profile` on Windows, `~/Library/Application Support/Vetra/profile` on macOS, `$XDG_DATA_HOME/vetra/profile` or `~/.local/share/vetra/profile` on Linux via `vetra_core::default_profile_dir`); pass `VETRA_PROFILE_DIR=<path>` to isolate test/portable runs (every `tests/smoke/` child spawn MUST pass `VETRA_PROFILE_DIR`).
- Use `VETRA_LOG=<trace|debug|info|warn|error|off>` (default `info`) for log verbosity in stdout and `<profile>/vetra.log` (third-party crates stay capped at `warn`; `RUST_LOG` is fallback when `VETRA_LOG` is unset).
- Always pass `--workspace` for fast unit-test runs (`cargo test --workspace --lib`) rather than `-p <crate> --lib`: per-package invocations change Cargo feature unification on `gpui`/`tracing` and trigger a ~90s full rebuild of `gpui`.
- On Windows, `target\debug\vetra.exe` is the staged Chromium sandbox launcher (`bootstrapc.exe`) loading `target\debug\vetra.dll` (`vetra-app` `cdylib`). Because `cargo test` does not relink `vetra.dll`, always run `cargo build --workspace` after code edits before running live smoke tests (`cargo test --workspace --test smoke ...` or `cargo test --workspace`).
- Never kill a user-launched `vetra.exe` process yourself. Check `Get-Process vetra` **immediately before** running a command that links or runs `target\debug\vetra.exe` (`cargo build`, `cargo test --workspace`, `tests/smoke/`) — never earlier before edits or `--lib` unit tests — or if linking fails with `os error 5` / `LNK1104`. If `vetra.exe` is still running, ask the user to close it via `ask_question` and wait for confirmation.
- `ensure_profile_files` in `crates/vetra-app/src/main.rs` seeds and migrates untouched `profile/theme.css` and `profile/init.js` via `LEGACY_DEFAULT_THEMES` / `LEGACY_DEFAULT_SCRIPTS`. Whenever `assets/default_init.js` changes, append the previous default template to `LEGACY_DEFAULT_SCRIPTS` in `crates/vetra-core/src/script.rs`.

## Cross-Cutting Engineering Rules & Verification Gate

1. **Animations are mandatory everywhere in UI (hard rule)**: EVERY appearance, disappearance, expand/collapse, reorder, empty-state swap, conditional button/badge, card/row add/remove/clear, search-filter change, hover/active highlight, popup, menu, and dialog in `crates/vetra-ui` MUST be animated via `vetra_ui::motion` while respecting `cx.reduce_motion()`. NEVER ship bare `if visible { ... }` or un-animated `for item in list` flips, and NEVER ask whether to animate — just animate it. Only exceptions listed in `vetra-ui`'s `Allowed instant exceptions` may stay instant.
2. **Verify crate/API contracts in source before coding**: inspect exact local crate signatures and docs before integrating new CEF handlers or GPUI window/focus/input APIs.
3. **Logging levels, `VETRA_LOG` & `init.js` `vetra.log`**: routine operational diagnostics (tab switches, loading ticks, favicon updates, fullscreen transitions, child-host attach, renderer teardown) MUST log at `debug` or `trace`, reserving `info` for lifecycle milestones and explicit `info` script logs. In QuickJS (`crates/vetra-core/src/script.rs`), expose `vetra.log.{trace,debug,info,warn,error}(...args)` with `vetra.log(...args)` as `info` shorthand (never expose global `console`), and keep `assets/default_init.js` silent out of the box.
4. **Verification gate (tiered by scope)**:
   - **Strict TDD across all layers**: every feature, bugfix, or behavioral change MUST add/update automated tests first (write failing test before editing production code). Pick the fastest layer exercising the real dispatch path: unit tests (`vetra-core`), headless `#[gpui::test]` via `debug_selector` and `window::hub::create_test_vetra_window` for UI controls/popups/dialogs/pages and real pointer gestures (never substitute pure hit-test math or mock-boolean harnesses for real `VetraWindow` gesture tests), `"stub"` live smoke tests for window/chrome/focus/shortcut/multi-window flows without Chromium, and `"cef"` smoke tests when real Blink/CEF or subprocess lifecycle is involved.
   - **Core lifecycle, windowing, engine, or PE resources**: must be covered by automated tests (including live `vetra.exe` CEF tests in `crates/vetra-app/tests/smoke/`) and pass `cargo test --workspace` with zero panics, zero `RefCell` errors, and zero `FATAL` logs.
   - **Cosmetic, string, style, or pure `vetra-core` tweaks**: verify with `cargo test --workspace --lib` (~7s) plus `cargo build --workspace`.
   - **Always rebuild `vetra.exe` + `vetra.dll` before handing off**: after any code edit in `crates/`, check `Get-Process vetra` and run `cargo build --workspace` before reporting done.
   - **No new compiler/clippy warnings & formatting**: leave zero new warnings from `cargo clippy --workspace --all-targets` and keep `cargo fmt --check` clean.
5. **Module boundaries, file size & DRY hygiene**:
   - Keep `lib.rs` in `vetra-core`, `vetra-ui`, and `vetra-engine-cef` as thin re-export facades; never introduce catch-all files like `model.rs` or `utils.rs`.
   - Split files early before they grow past ~1,000–1,500 lines or mix unrelated responsibilities.
   - Decompose long functions (`too_many_lines`) by responsibility into domain-named helpers or focused view/context structs — never numbered fragments (`render_part_1`/`render_part_2`).
   - Isolate OS/Win32 FFI strictly inside `crates/vetra-ui/src/{platform/,fullscreen_anim/}` and `crates/vetra-engine-cef/src/win32/`.
   - Reuse `TextInputController`, `widgets/`, `dialogs/`, and `tests/smoke/common/` (`SmokeWorkDir`, `VetraSession`, `LocalHttpServer`).
   - Declare crate dependencies in root `[workspace.dependencies]` (`Cargo.toml`); update paths in `AGENTS.md` and `.agents/skills/` when adding/renaming/splitting modules, and update `README.md` for user-visible features, `vetra://` pages, or platform support.

## Git & Commit Conventions

- Conventional Commits in English: `<type>(<scope>): <imperative summary>` (or `<type>: <summary>`), lowercase without trailing period — types `feat`, `fix`, `perf`, `refactor`, `test`, `docs`, `build`, `chore`; scopes matching crates/areas (`core`, `engine`, `cef`, `ui`, `app`, `download-cef`, `i18n`, `smoke`, `agents`).
- Do not run `git log` before committing just to check commit message style.
- Edits limited to project rule/skill files (`AGENTS.md`, `.agents/skills/**`) may be staged by name, committed, and pushed without asking for confirmation first, as long as no unrelated code changes are included.

## Deferred Until First Release

- **README visuals**: add screenshots and/or a short GIF to `README.md` once UI and core features stabilize.
- **GitHub Releases workflow**: add a release/packaging workflow under `.github/workflows/` when ready to publish prebuilt binaries.
