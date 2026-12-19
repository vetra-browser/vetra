# Vetra — Project Vision & Engineering Rules

## Vision & Goals

**Vetra** is a fast, lightweight native desktop browser written from scratch in **Rust** (Windows first, cross-platform architecture from day one, with a platform-independent core reusable on mobile).

### Core Pillars
1. **Speed & low footprint** — 100% native GPU-rendered UI (no Electron/React/web UI for browser chrome), zero lag with hundreds of tabs, aggressive out-of-the-box freeze/discard of inactive tabs.
2. **Pixel-level panel customization** — layout and styling of browser chrome panels driven by an external user `theme.css` (CSS subset: flex/grid, sizing, spacing, colors, gradients, borders, border-radius, `order`, `opacity`, `transition`, `:hover`, state classes) with live hot-reload and no browser recompilation.
3. **Scriptable panel behavior** — embedded lightweight scripting engine (**QuickJS** via `rquickjs`, ES2020+ JS, no heavy V8 and no DOM) controlling panels, hotkeys, auto-hide, and tab lifecycle through an explicit Rust API with hot-reload (`init.js`).
4. **Decoupled web rendering engine** — strict `WebEngine` trait boundary between chrome/core and the rendering engine. Starts with **Blink (CEF)** in native child-window mode (with GPUI `WindowKind::PopUp` overlays when needed), designed so **Servo** or another experimental engine can be plugged in later as a second backend.

## Architecture (Cargo Workspace)

- `crates/vetra-core` — platform-independent core: tab/group/tree/split model, LRU/idle discard policy, URL normalization, CSS subset parser (`cssparser`), QuickJS scripting engine (`rquickjs`).
- `crates/vetra-engine` — `WebEngine` trait, `EngineEvent`, `ViewportRect`, `EngineError`, and `StubEngine` for headless/UI-only testing.
- `crates/vetra-engine-cef` — Blink backend on `cef` (native child `HWND` on Windows, real process/browser teardown on `discard_tab`, multi-process subprocess hook).
- `crates/vetra-ui` — native GPU UI on **GPUI** (`gpui` + `gpui_platform`), CSS-to-GPUI bridge (`style_bridge`), reusable GPUI widget kit (`widgets`) for menus/dialogs/`vetra://` pages, and live `notify` hot-reload for `theme.css` and `init.js`.
- `crates/vetra-app` — desktop binary wiring subprocess entry, user profile bootstrap (`profile/theme.css`, `profile/init.js`), `WebEngine`, and `vetra-ui`.

## Dependency & Toolchain Policy

- **Latest & up-to-date first**: always target the newest actual versions of the Rust toolchain, GPUI, CEF, and crate dependencies.
- **Prefer stable releases**: use the latest stable versions by default.
- **Pre-releases / betas**: allowed when justified, **only after asking and confirming with the user**.
- Keep crate versions aligned across the workspace via `[workspace.dependencies]` in the root `Cargo.toml`.

## Local Dev Notes (Windows)

- Build/test commands (`cargo check`, `cargo test`, `cargo build`) require MSVC `link.exe` and (on first run) network access for crates / CEF binaries.
- On this dev machine, `D:\Projects\Vetra\target` is an NTFS junction to `C:\Users\alexw\AppData\Local\cargo-target\Vetra` so Cargo artifacts, `.pdb` linking, and `libcef.dll` live on the NVMe SSD (`C:`) while keeping `target\debug\vetra.exe` at its standard workspace path.
- Use `VETRA_ENGINE=stub` or `--no-default-features` to launch/check the GPUI shell without initializing CEF.
- Always pass `--workspace` for fast unit-test runs (`cargo test --workspace --lib`) rather than `-p <crate> --lib`: per-package invocations change Cargo feature unification on `gpui`/`tracing` and trigger a ~90s full rebuild of `gpui`.
- Never kill a user-launched `vetra.exe` process yourself. Before running `cargo build` / `smoke.rs` (or if linking fails with `os error 5` / `LNK1104` on `target\debug\vetra.exe`), check if `vetra.exe` is running and, if so, immediately ask the user to close it via the interactive question prompt (`ask_question`, so the app triggers an audible notification) and wait for confirmation.

## Engineering Invariants & Verification Gate

1. **No synchronous Win32/CEF calls inside GPUI callbacks**: `render()`, `on_mouse_down()`, `on_key_down()`, and `on_tick()` must NEVER synchronously invoke Win32 window calls (`SetWindowPos`, `ShowWindow`, `DestroyWindow`) or CEF calls (`browser_host_create_browser`, `close_browser`, `do_message_loop_work`). Enqueue commands into `CefEngine`'s `pending_ops` and execute them strictly inside `WebEngine::tick()` **outside** GPUI's `App`/`Window` borrow.
2. **Never hold a `Mutex` across Win32/CEF calls**: copy/take the needed handles or ops, release the lock, then call Win32/CEF. Re-entrant Win32 callbacks will otherwise deadlock.
3. **Child-HWND close contract in CEF**: `LifeSpanHandler::do_close` MUST return `1` for embedded child `HWND`s on Windows and defer `DestroyWindow(child_hwnd)` to `tick()` — otherwise CEF posts `WM_CLOSE` to the top-level GPUI parent window.
4. **Verify crate/API contracts in source before coding**: when integrating new CEF handlers or GPUI window/focus/input APIs, inspect the exact local crate signatures and docs first rather than coding from memory.
5. **Vector icons only for UI controls**: never use Unicode symbol characters or emoji (`←`, `→`, `↻`, `☰`, `+`, `×`, `💤`, `⚙`, etc.) as button or status icons in browser chrome, tabs, menus, or dialogs — fallback fonts render them with inconsistent baselines, stroke weights, and optical centering. Always use embedded Lucide SVG icons via `IconGlyph` + `VectorIcon` in `crates/vetra-ui/src/widgets.rs` (painted via `Window::paint_svg` inside `canvas`, which inherits `window.text_style().color` so CSS `color`, `:hover`, `.active`, and `.discarded` states tint icons automatically — unlike `gpui::svg()`, which does not inherit parent `div` text color).
6. **Typography scale & hyperlinks (`16px` baseline)**: GPUI's default `window.rem_size()` is `16px` (used by `#tab-bar` and `#url-bar`), so never default to cramped IDE-style `11–13px` text on internal pages (`vetra://...`). Use `28px` for page titles, `16px` for primary control/card titles, and `14–15px` for section headers, descriptions, key-value rows, and captions (never below `14px` on pages; `12–13px` is reserved for compact popup menu items and buttons). Desktop controls keep the standard OS arrow cursor, while clickable text/path hyperlinks use `TextLink` (`cursor_pointer()` + underline, shrink-wrapped to the link text without `w_full()`/`flex_1()` so blank space to the right never captures hover or clicks).
7. **GPUI interactive elements & window-leave hover**: in GPUI 0.3, `.hover(...)` only repaints `Stateful<Div>` (elements with an explicit `.id(...)`), and clicks must use `StatefulInteractiveElement::on_click` rather than raw `.on_mouse_up(MouseButton::Left, ...)` (for nested controls that must block click-through to a parent, place `on_mouse_down(..., stop_propagation)` on an outer wrapper `div`, not on the same element as `.on_click`). Because `gpui_platform_windows 0.3` does not dispatch `MouseExited` on `WM_MOUSELEAVE`, every GPUI root window/popup/dialog view must call `sync_window_hover_state(window, cx)` in `render()`.
8. **Shared chrome active/hover styles**: interactive chrome controls (tabs, nav buttons, toggleable buttons) must resolve styles via `resolve_interactive_style` in `crates/vetra-ui/src/style_bridge.rs` and share the abstract `.active` CSS rule in `assets/default_theme.css` instead of duplicating per-control active styles or letting plain `:hover` overwrite active state.
9. **Reusable GPUI widget kit (`vetra_ui::widgets`) & Flexbox guards**: customizable chrome panels (`#tab-bar`, `#url-bar`) resolve user CSS selectors via `crates/vetra-ui/src/style_bridge.rs`, whereas popup menus, dialogs, and internal `vetra://...` pages (`dialogs.rs`, `pages.rs`) must compose from — or extend — `crates/vetra-ui/src/widgets.rs` (`UiPalette::from_stylesheet`, `Button`, `IconButton`, `Checkbox`, `Switch`, `SettingToggleRow`, `MenuItem`, `PopupShell`, `DialogShell`, `Divider`, `SectionHeader`, `KeyValueRow`, `TextLink`, `CaptionText`) rather than hand-rolling ad-hoc `div()` controls. In composite rows and new widgets, always put `flex_shrink_0()` on fixed indicators/icons and `flex_1().min_w(px(0.0))` on adjacent text columns so long localized strings wrap or truncate cleanly without crushing controls in Taffy Flexbox.
10. **Verification gate (tiered by scope)**:
   - **Core lifecycle, windowing, engine, or PE resources**: never report a core browser feature or bugfix as done on `cargo build` alone. Every change touching Win32/HWND/GPUI window behavior, binary resources, `WebEngine`/CEF, or tab lifecycle (launch, open tab, switch tab, navigate, freeze/discard, close tab, close last tab, clean window close) must be covered by automated tests (including live `vetra.exe` CEF tests in `crates/vetra-app/tests/smoke.rs`) and pass `cargo test --workspace` with zero panics, zero `RefCell` errors, and zero `FATAL` logs.
   - **Cosmetic, string, style, or pure `vetra-core` tweaks**: for minor text/formatting, CSS bridge, or pure model edits that do not affect Win32/CEF/window lifecycle or PE resources, verify with `cargo test --workspace --lib` (~7s) plus `cargo build` instead of launching the full live CEF `smoke.rs` suite on every tweak.
