# Security Invariants & Future Requirements

## Implemented Security Invariants

1. **Chromium OS-level Sandbox (`crates/vetra-engine-cef`, `crates/vetra-app`)**:
   - On Windows, `crates/vetra-app` compiles as a `cdylib` (`vetra.dll` exporting `RunWinMain` / `RunConsoleMain`) paired with CEF 158's `bootstrapc.exe` (debug builds, preserving console stdout/stderr) or `bootstrap.exe` (release builds, GUI subsystem) staged as `vetra.exe` (with Vetra's `RT_ICON` / `RT_GROUP_ICON` and `VS_VERSION_INFO` patched into it by `crates/vetra-app/build.rs`), passing the live `sandbox_info` pointer into `try_execute_subprocess_with_sandbox` and `CefEngine::new_with_sandbox` with `no_sandbox: 0`.
   - `VetraBrowserProcessHandler::on_already_running_app_relaunch` returns `1` so launching a second instance against an active profile suppresses CEF's default Chromium browser window, and `CefEngine::new_with_sandbox` maps `CEF_RESULT_CODE_NORMAL_EXIT_PROCESS_NOTIFIED` / `CEF_RESULT_CODE_PROFILE_IN_USE` to `EngineError::AlreadyRunning` so the duplicate process exits cleanly instead of falling back to `StubEngine`.
   - On Linux and macOS, `no_sandbox: 0` is enabled by default (with `VETRA_NO_SANDBOX=1` available only as an explicit escape hatch for restricted CI containers).
   - Never disable Chromium Site Isolation, CORB/ORB, Same-Origin Policy, or TLS certificate validation.
2. **Popup Interception (`LifeSpanHandler::on_before_popup`)**:
   - Block popups without `user_gesture != 0` and reject non-`http(s)` / non-blank schemes (`vetra://`, `file://`, `javascript:`, `chrome://`, `devtools://`), allowing `http://`, `https://`, `""`, and `about:blank`.
   - For allowed popups, allocate a fresh collision-free `TabId` from `WindowHub`'s shared allocator, assign a brand-new `VetraClient` (never sharing the opener tab's client), configure `window_info` as a hidden Alloy child (`RuntimeStyle::ALLOY`), and return `0` so `window.opener`, `document.write`, OAuth `postMessage`, and `window.close()` stay intact.
   - Route standard new-tab requests into the current window via `insert_live_tab_after`, and route popup-window requests (`NEW_POPUP` / `is_popup` / `width` or `height`) into a dedicated compact Vetra popup window (address bar with IDN guard, no tab strip, clamped to visible screen bounds, excluded from `session.cfg` and `RecentlyClosedStack`) that adopts and reparents the live browser via `TransferTab`.
3. **IDN Homograph Protection & Self-XSS Paste Stripping (`crates/vetra-core/src/url.rs`)**:
   - `format_url_for_display` forces mixed-script labels, Cyrillic/Greek labels under Latin TLDs (e.g. Cyrillic `аpple.com`), and confusable characters to Punycode (`xn--...`) while preserving legitimate single-script IDNs under matching TLDs (e.g. `.рф`).
   - `sanitize_address_bar_paste` strips leading `javascript:` schemes (including control-char/whitespace obfuscation and repeated prefixes) on clipboard paste into the address bar.
4. **QuickJS `init.js` Resource Limits (`crates/vetra-core/src/script.rs`)**:
   - Enforce `SCRIPT_MEMORY_LIMIT_BYTES` (`16 MiB`), `SCRIPT_MAX_STACK_BYTES` (`256 KiB`), and `SCRIPT_EXECUTION_TIMEOUT` (`250 ms` via `set_interrupt_handler`) so an accidental infinite loop or memory leak in `init.js` aborts cleanly instead of hanging the browser UI.
5. **Profile File Permissions (`crates/vetra-core/src/storage.rs`)**:
   - On Unix (Linux/macOS), create profile directories with `0700` (`ensure_private_dir`) and restrict profile files (`session.cfg`, `history.cfg`, `settings.cfg`, `favicons.cache`, `theme.css`, `init.js`, `vetra.log`) to `0600` (`restrict_file_permissions`). On Windows, `%LOCALAPPDATA%` inherits user-private NTFS ACLs.

## Future Security Requirements (When Implementing Upcoming Features)

1. **Site Permissions & Downloads**:
   - Implement explicit CEF `PermissionHandler` / `MediaAccessHandler` UI prompts with per-origin allow/deny/revoke state for camera, microphone, geolocation, notifications, clipboard, and screen capture.
   - Implement `DownloadHandler` with filename sanitization (strip path traversal, control characters, reserved Windows device names), no silent/automatic downloads outside the user's downloads folder, and clear warnings for executable file types.
2. **Private / Incognito Mode & Container Isolation**:
   - Back private windows with an isolated in-memory CEF `RequestContext` (no disk cache/cookies) and guarantee private tabs never write to `history.cfg`, `session.cfg`, or `favicons.cache`.
3. **Address Bar Security Indicator**:
   - Display explicit HTTPS vs. insecure HTTP / TLS error indicators in the address bar alongside the host.
4. **Mandatory Secret Encryption (Passwords, Payment Cards, Sync Tokens)**:
   - Unlike browsing history/session files (which desktop browsers keep unencrypted on disk alongside OS full-disk encryption), any future saved passwords, payment cards, or cloud sync tokens **MUST** be encrypted using the OS secret store (Windows DPAPI / Credential Manager, macOS Keychain, Linux Secret Service) plus an optional user-configured master password (key derived via Argon2id in RAM, never persisted to disk).
