# Internal `vetra://` Pages, Selection Switches, Downloads, Render Caching & Planned Notes

## 1. Selection Switches vs. Action Buttons & Multi-Pane `vetra://` Structure

- **Steady active state on location/selection switches**: controls representing current location/selection (`.tab`, `SidebarNavItem`, segmented tabs) must set `InteractiveMotion::pressable(false)` and keep settled active surface (`active == 1.0`) constant across `hover: 0.0..=1.0` (no click flash, no extra `active_hover_bg` unless authored in CSS, zero animation frames on repeated clicks). Reserve `pressable(true)` for repeatable action buttons.
- **Single-layer pane entrance fades**: keep root `div().bg(palette.window_bg)` opaque (`1.0`) from frame 0 and animate each pane's content once (`page-enter-*` / `("settings-section-enter", idx)`), never stacking outer + inner `.opacity(t)`. On section switch, dismiss open overlays, cancel capture/conflict states, and reset scroll + smooth-scroll momentum to `0` (keep the `("settings-section-enter", idx)` key tied to the active section rather than search-mode toggle). Group settings/shortcuts by user-facing domain.

## 2. Canonical `vetra://settings/<section>` Paths, Per-Tab State & `beforeunload` Guards

- `InternalPage::Settings(SettingsSection)` uses trailing-slash-free URLs (`vetra://settings/{general,search,address-bar,tabs,sites,shortcuts}`) and localized `"Settings — <Section>"` titles. Bare `vetra://settings`, trailing slashes, and unrecognized `vetra://settings/<unknown>` subpaths MUST normalize in `InternalPage::parse` to `SettingsSection::General` (returning `None` would fall through into CEF as `ERR_UNKNOWN_URL_SCHEME`).
- `open_settings_tab(section, cx)` always opens a new tab (defaulting to `General`). Store active section on each tab's URL and isolate per-tab interactive Settings UI state in `VetraWindow::settings_tabs: HashMap<TabId, SettingsTabState>` (preserved across tab switches and `move_tab_to_window` transfers, pruned on tab close).
- Wire `SidebarNavItem::on_link_click` through `LinkClickDisposition::resolve_link_click(&settings.link_clicks, None)` (keeping `.pressable(false)`), and guard unsaved Settings state (dirty search engine form, unresolved shortcut/link-click conflict, non-empty Add Site input) with `ModalConfirmSpec::before_unload` across tab/batch/window close, section switch, URL navigation, Back/Forward, and reload.

## 3. Downloads UI (`vetra://downloads`, `DownloadsPopupView`, `ToolbarItem::Downloads`)

- `ToolbarItem::Downloads` is included on the default URL bar (migrated only for untouched defaults) with `hide_downloads_when_empty = true`.
- `DownloadsPopupView` auto-opens on new downloads, keeping header buttons ordered `[Open folder (FolderOpen)]` left + `[Clear finished (BrushCleaning)]` right to match row actions `[Show in folder]` + `[Remove]`.
- Regular windows persist download history to `profile/downloads.cfg`; anonymous windows keep it in RAM (`WindowHub::anonymous_downloads`) and clear when the last anonymous window closes. Do not add executable-file download warnings unless explicitly requested.

## 4. Render-Path Caching, Off-Thread Persistence & `dev` Profile Optimization

- **No per-frame favicon PNG decoding or history re-grouping in `render()`**: never call `decode_favicon_render_image` or `HistoryStore::query_grouped` directly inside `render()` loops (loading spinners run at 60–240Hz and would drop `vetra://history`/`vetra://settings` to ~3–4 FPS). Always resolve favicons via `VetraWindow::resolve_cached_favicon_image` (`FaviconCache::get_with_hash` + bounded FIFO `DecodedFaviconCache<Arc<RenderImage>>` keyed by `u128` content hash), and cache `vetra://history` grouped sections in `VetraWindow::history_query_cache` keyed by `(revision, search_query, language, local_day_bucket)`.
- **Off-thread coalesced disk persistence (`CoalescedBackgroundWriter`)**: periodic (`force == false`) flushes of `session.cfg`, `favicons.cache`, and `history.cfg` MUST stage snapshots into `CoalescedBackgroundWriter<T>` and write on `background_executor`; reserve synchronous `flush_now` strictly for `force == true`, last-window close, and post-`run` shutdown.
- **Optimized third-party crates in `dev` profile (`Cargo.toml`)**: keep `[profile.dev.package."*"] opt-level = 2` (`debug = false`) so `gpui`, `taffy`, `skrifa`, `resvg`, and `image` render smoothly in local dev builds.

## 5. Planned UI & Panel Architecture Notes

- **Collapsible horizontal tab strips & layout presets**: remaining work includes horizontal active-tab-only expand-on-hover collapse and one-click layout presets (Classic, Compact, Split).
- **Optional Settings discoverability for toolbar customization**: deferred; prefer a single entry point opening customization mode indexed in settings search by widget-setting keywords rather than per-widget `"Customize <widget>"` buttons.
- **Customize interface reset wording (revisit with themes)**: menu item and palette title are `"Customize interface"` / `"Настроить интерфейс"`, while reset confirmation still says `"Reset toolbars to default?"` / `"Сбросить панели по умолчанию?"`. Revisit when adding theme settings so layout reset stays distinct from theme reset (in Russian, avoid «раскладка»).
