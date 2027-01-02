# Windows Fullscreen Animator & Live Smoke Test Invariants

## 1. Windows Fullscreen Transition Animator (`crates/vetra-ui/src/fullscreen_anim/`)

- Strictly isolated behind `#[cfg(target_os = "windows")]` (no-op fallback on Linux/macOS).
- Uses DWM thumbnail `Morph` for `F11` and frosted-glass `ScrimZoom` (off-screen `blur_src_hwnd` -> GPU-scaled/faded `overlay_hwnd` via `DwmRegisterThumbnail`) for HTML5 fullscreen.
- On exit, captures the live fullscreen frame via `DxgiMonitorDuplicator` (`IDXGIOutputDuplication`, opened after enter and dropped right after exit) and downsamples on the GPU via `GpuTextureDownsampler`:
  - `D3D11_RESOURCE_MISC_GENERATE_MIPS` + `CopySubresourceRegion` into mip 0 (never `CopyResource`, which requires identical `MipLevels`).
  - Release `IDXGIOutputDuplication::ReleaseFrame()` immediately before `GenerateMips`/`Map`.
  - Copy a UV-proportional `mip_tex_w / tex_w` crop box into a compact `<= 256x144` `D3D11_USAGE_STAGING` texture for 4-tap bilinear resampling instead of a 15–33 MB full-monitor PCIe readback.
  - Verify capture changes with deterministic staging-size and GPU mip-filtering invariants rather than wall-clock timing thresholds.
- The worker thread's `GetMessageW`/`PeekMessageW` MUST pass `null_mut()` (pumping all thread HWNDs, not just `overlay_hwnd`), otherwise Windows' 5-second ghost-window hung-app detector paints dark artifacts over `blur_src_hwnd`/`freeze_hwnd` during repeated toggles.
- On enter, `on_scrim_opaque` pre-targets the child CEF viewport while the main window is still windowed so Chromium starts resizing in parallel with the morph.

## 2. Live Smoke Test Win32 Child & Popup Invariants (`crates/vetra-app/tests/smoke/`)

- **Numbered `Chrome_WidgetWin_<N>` child classes (`is_chrome_widget_win_class`)**: Chromium's `ui::ClassRegistrar` dynamically registers recreated Aura widget windows as `Chrome_WidgetWin_0`, `Chrome_WidgetWin_1`, etc., within the same process (and `Chrome_RenderWidgetHostHWND` is not eagerly instantiated on `about:blank`). Win32 child-HWND lookups (`find_cef_widget_child_hwnd`, `snapshot_direct_cef_children`) MUST match `Chrome_WidgetWin_<digits>` via `common::is_chrome_widget_win_class` rather than hardcoding `"Chrome_WidgetWin_0"`.
- **`Zed::Window` readiness**: `common::find_live_gpui_window_hwnd(pid)` panics immediately if no top-level `Zed::Window` exists yet — always gate initial `HWND` lookup on `session.stdout().contains("GPUI window opened")`.
- **Closing-popup filtering**: exiting GPUI popups/dialogs (`125ms` fade) install `VetraClkThruProc` (`CLICKTHROUGH_ORIG_WNDPROC_PROP`) or `VetraRmWndProc` at `t = 0ms` of exit while locking keyboard input and disabling menu items. `common::find_all_gpui_window_hwnds` filters out `is_closing_or_removed_gpui_hwnd`, and back-to-back dialog/menu smoke steps must also exclude the just-dismissed popup `HWND` (`wait_for_next_js_dialog_hwnd` / exclusion sets).
- **Off-screen `WindowKind::PopUp` painting (`VETRA_TEST_BACKGROUND=1`)**: off-screen test popups (`(-32_000, -32_000)`) receive no spontaneous DWM composition paint after `SWP_SHOWWINDOW` (and `position_popup_hwnd` preserves owner-relative `<= -10_000` coordinates for both `OwnedFloatingPanel` and `OwnedModalDialog` in `background_test` mode so layout tests can verify alignment). Before posting synthetic clicks to a newly opened popup `HWND`, wait until `IsWindowVisible(popup_hwnd) != 0` and call `InvalidateRect(hwnd, null(), 0)` immediately before `SendMessageW(hwnd, WM_PAINT, 0, 0)` so GPUI runs layout and registers hitboxes first.
- **Dynamic item lookup (`VETRA_TEST_POPUP_DIR`)**: never hardcode pixel Y offsets or total menu heights in smoke tests — use `common::{click_popup_menu_item, read_popup_menu_snapshot}` (backed by `PopupShell`'s `VETRA_TEST_POPUP_DIR` prepaint bounds snapshot outside `profile/`) to look up items by semantic `ElementId` or visible label.
