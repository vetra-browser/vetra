---
name: vetra-cef
description: >-
  CEF embedding, Win32/DWM windowing, input/focus, multi-window pump, tab
  lifecycle, JS/beforeunload dialogs, media/find/page-ops, fullscreen animator,
  and live smoke test invariants for Vetra browser. Use before editing
  crates/vetra-engine, crates/vetra-engine-cef, crates/vetra-ui/src/platform/,
  fullscreen_anim/, tab switching, focus/hotkeys, or tests/smoke/.
---

# CEF Embedding, Win32 / DWM Windowing & Input Invariants

## Critical Always-On Rules

1. **No synchronous Win32/CEF calls inside GPUI callbacks**: `render()`, `on_mouse_down()`, `on_key_down()`, `on_tick()`, and `on_window_closed()` must NEVER synchronously invoke Win32 window calls (`SetWindowPos`, `ShowWindow`, `DestroyWindow`) or CEF calls (`browser_host_create_browser`, `close_browser`, `do_message_loop_work`). Enqueue commands into `CefEngine`'s `pending_ops` / `SharedState::detach_host_state` and execute them strictly inside `WebEngine::tick()` / `shutdown()` (`flush_pending_destroys`) **outside** GPUI's `App`/`Window` borrow (otherwise `ShowWindow`/`DestroyWindow` on child CEF `HWND`s inside `on_window_closed` re-entrantly dispatches `WM_NCHITTEST` to the parent GPUI `HWND` while `RefCell<App>` is mutably borrowed).
2. **Never hold a `Mutex` across Win32/CEF calls**: copy/take the needed handles or ops, release the lock, then call Win32/CEF. Re-entrant Win32 callbacks will otherwise deadlock.
3. **Child-HWND close contract & `live_cef_browser_count` shutdown drain**: `LifeSpanHandler::do_close` MUST return `1` for embedded child `HWND`s on Windows and defer `DestroyWindow(child_hwnd)` to `tick()` / `detach_host()` — otherwise CEF posts `WM_CLOSE` to the top-level GPUI parent window. Because `detach_host` and `unload_tab` remove `TabId` entries from `SharedState::browsers` before CEF delivers `on_before_close`, track actual live `CefBrowser` instances via `SharedState::live_cef_browser_count` (`+1` in `on_after_created`, `-1` unconditionally at the top of `on_before_close`) and drain until `live_cef_browser_count == 0` before calling `cef::shutdown()`.
4. **Guard every `VetraClient` handler by `Browser::is_same` + `pending_unloads`**: when a tab unloads and immediately reloads a web URL under the **same `TabId`**, the outgoing `CefBrowser`'s async teardown overlaps the replacement `CefBrowser` in `state.browsers`. Every `VetraClient` callback MUST check `is_current_tab_browser(&state, self.tab_id, browser)` (`cur.is_same(Some(candidate)) != 0`) before emitting events, `on_before_close` MUST return early without wiping `state.browsers`/`pending_creates`/`tab_hosts` when `!cur.is_same(closing)`, and `pending_unloads` must prevent delayed creates from racing an in-flight unload.
5. **Dedicated CEF `TID_UI` on Windows/Linux vs. `external_message_pump` on macOS**: `use_multi_threaded_message_loop()` enables `multi_threaded_message_loop = 1` (`external_message_pump = 0`) on Windows/Linux (waking `TID_UI` via coalesced `CefUiPumpTask`, never calling `do_message_loop_work()` on GPUI's main thread), while keeping `external_message_pump = 1` on macOS (AppKit main thread). During multi-threaded `CefEngine::shutdown()`, the main thread MUST pump Win32 messages (`win32::pump_main_thread_messages_once`) while waiting for `shutdown_done` (bounded 4s) to avoid cross-thread `WM_PARENTNOTIFY` deadlock from `DestroyWindow(child_hwnd)` on `TID_UI`.

## Detailed Topic References

Read only the reference file(s) matching the area you are modifying:

| Reference | When to read |
| :--- | :--- |
| [references/windowing-and-focus.md](./references/windowing-and-focus.md) | `WS_EX_NOREDIRECTIONBITMAP` & 120ms tab-switch overlap, frameless caption buttons, multi-window Z-order/minimized restore, single paint pump & `RDW_NOCHILDREN`, cross-focus/non-Latin shortcuts, `WH_GETMESSAGE`, `activate_window()`/`WindowFromPoint` pitfalls |
| [references/lifecycle-and-dialogs.md](./references/lifecycle-and-dialogs.md) | Clean relaunch & `.shutdown.lock`, `StartupLoadQueue`, `TabEngineNavBridge` & `BrowsingHistory`, `alert`/`confirm`/`prompt` JS dialogs, `beforeunload` close batches (`cef#4420`), manual vs. idle unload |
| [references/media-find-and-page-ops.md](./references/media-find-and-page-ops.md) | Passive V8 media/audibility observer, deferred background-tab autoplay, `ContextMenuHandler` & `.mhtml`/`.html`/`.pdf` export, `VetraDragHandler` file drops, TLS/cookies, Find in page (`cef#4372`), `cef 158.1` `CefStringList`/`Weak` |
| [references/fullscreen-and-smoke.md](./references/fullscreen-and-smoke.md) | Windows fullscreen DWM/DXGI animator (`GpuTextureDownsampler`) and `tests/smoke/` Win32 child/popup invariants (`Chrome_WidgetWin_<N>`, `VETRA_TEST_POPUP_DIR`) |
