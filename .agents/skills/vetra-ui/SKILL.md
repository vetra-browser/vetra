---
name: vetra-ui
description: >-
  GPUI UI, theme.css, widget kit, mandatory motion/animations, scrollbars,
  popups/modals, chrome panels, drag-and-drop, text input, internal vetra://
  pages, performance caching, and headless #[gpui::test] TDD invariants for
  Vetra browser. Use before editing crates/vetra-ui, assets/default_theme.css,
  or crates/vetra-core/src/{style,text_input.rs}.
---

# GPUI UI, `theme.css`, Widget Kit, Motion & Layout Invariants

## Hard Rule: Animations Everywhere (Mandatory)

This is a strict project rule, NOT a suggestion. Every UI element, control, list, placeholder, banner, button, popup, menu, and dialog in `crates/vetra-ui` MUST animate smoothly on every state change (while respecting `cx.reduce_motion()`). NEVER ship bare `if visible { ... }` / `if empty { ... } else { ... }` / un-animated `for item in list` flips, and NEVER ask the user whether a transition should be animated.

**Mandatory pre-handoff audit for every UI change:**
- **Vertical card/row lists on `vetra://` pages** (add, remove, clear-all, last-item removal, live search filtering, cross-window updates): wrap items in `AnimatedCollapse` (`.animate_on_mount(true)` only for newly added items while mounted, never on initial page open; keep a closing snapshot + `.on_settled_closed(...)` for removed items; use `.top_gap_px(...)` instead of Flexbox `.gap(...)` on containers holding `0px` collapsed children).
- **Moving rows between sibling sections/drawers**: animate both the departing row (collapse) and arriving row (expand), plus group headers when a group empties or refills.
- **Empty-state placeholders & banners**: keep mounted in `AnimatedCollapse` so switching between empty state and items animates both ways.
- **Conditional header, toolbar & inline buttons/chips/badges**: wrap in `AnimatedHorizontalReveal` (with `.leading_gap_px(...)`) — never `if has_items { row = row.child(btn); }`.
- **Popups, menus & dialogs**: animate BOTH enter and exit (never dismiss with bare `window.remove_window()`, and make exiting `HWND`s click-through at `t = 0ms`).
- **Open/active highlights & non-drag reorders**: drive through spring channels (never hard-clamp `frame.hover.max(1.0)` or mutate visible `Vec` order without slide/collapse transitions).
- **Allowed instant exceptions (exhaustive)**: (1) `cx.reduce_motion() == true` (`AppSettings::animations == false`); (2) single-step native CEF child `HWND` `ViewportRect` updates to prevent per-frame `SetWindowPos` Blink `100vh` reflows.

## Core Always-On UI Invariants

1. **Vector SVG icons only & Close vs. Delete semantics**: never use Unicode glyphs/emoji (`←`, `×`, `⚙`, etc.) in chrome, tabs, menus, or dialogs. Always use `IconGlyph` + `VectorIcon` (`Window::paint_svg`, inheriting `window.text_style().color`; multi-color SVGs like `AppIcon` use `SvgRenderer::parse_svg` + `render_parsed(..., SvgSize::ExactSize(...))` cached per DPI). Use `IconGlyph::Close` strictly for closing/dismissing/clearing, and `IconGlyph::Trash2` for removing/deleting items.
2. **Typography (`16px` baseline), control sizing parity & `TextLink`**: page titles `28px`, primary card/control titles `16px`, section headers/descriptions/rows `14–15px` (never `< 14px` on pages; `12–13px` reserved for compact popup menus/buttons). Standalone page buttons beside a `Select` MUST use `ButtonSize::Lg` (`fixed_height_px: Some(SELECT_TRIGGER_HEIGHT_PX)` = `34px`); modal footer and inline selection buttons use `ButtonSize::Md`. Embedded controls inside `.cursor_text()` inputs must set `.cursor_default()` explicitly. Clickable text links use shrink-wrapped `TextLink` (`widgets/links.rs`, no `w_full()`/`flex_1()`; navigable URLs use `.on_link_click` / `KeyValueRow::url_link` via `LinkClickDisposition::resolve_link_click`). Always put `flex_shrink_0()` on fixed indicators/icons and `flex_1().min_w(px(0.0))` on adjacent text columns.
3. **GPUI `0.3` interactive elements & hover sync**: `.hover(...)` only repaints `Stateful<Div>` (with `.id(...)`); clicks use `StatefulInteractiveElement::on_click` (put `on_mouse_down(..., stop_propagation)` on an outer wrapper, not on the same element as `.on_click`). Every root window/popup/dialog view must call `sync_window_hover_state(window, cx)` in `render()`, and animated controls route through `InteractiveMotion::paint` (upstream tracking: `zed-industries/gpui#849`).
4. **Canonical `WindowOptions` constructors (`window_placement.rs`)**: NEVER construct raw `gpui::WindowOptions { ... ..Default::default() }` outside `window_placement.rs` (default sets `Opaque` white corners and throttles unfocused/noactivate windows to 30 FPS via `inactive_frame_interval`). Always use `browser_window_options` or `popup_overlay_window_options` (`Transparent`, `show: false`, `inactive_frame_interval: None`). Close GPUI windows/popups via `remove_gpui_window_cleanly(window)` (and `quiesce_removed_gpui_hwnd` in `on_window_closed`).
5. **Shared `TextInputController` & `SelectableTextGroup`**: every single-line input routes through `TextInputController` (`vetra-ui/src/text_input.rs`) using `word_index_for_x` (`LineLayout::index_for_x`, never `closest_index_for_x`) for double-click/word-drag, and every root view hosting a `TextInputController` or `SelectableTextGroup` mounts `text_drag_capture_canvas` (paint-phase `DispatchPhase::Capture`, ignoring unpressed `OFF_WINDOW_CURSOR_COORD` moves) while `is_dragging()`.
6. **Headless `#[gpui::test]` TDD contract**: cover every interactive popup, dialog, `vetra://` page, and `VetraWindow` pointer gesture test-first via `#[gpui::test]` + `debug_selector` + `window::hub::create_test_vetra_window` (`simulate_click`, `simulate_mouse_down`/`move`/`up`, `simulate_keystrokes`, `debug_bounds`). Never substitute pure hit-test math or mock-boolean harnesses for real `VetraWindow` gesture tests. Keep `gpui` `test-support` strictly under `[dev-dependencies]` in `crates/vetra-ui/Cargo.toml`.

## Detailed Topic References

Read only the reference file(s) matching the area you are modifying:

| Reference | When to read |
| :--- | :--- |
| [references/motion-and-scroll.md](./references/motion-and-scroll.md) | `vetra_ui::motion` springs, `AnimatedCollapse`/`DisclosureCard`, pixel-wobble ban (`zed#53306`), concentric inner radii, permanent Fluent scrollbars & `VerticalScrollbar` ordering, pre-layout device-pixel snapping |
| [references/popups-and-modals.md](./references/popups-and-modals.md) | `WindowKind::PopUp` DWM contract, `DialogShell` + `ModalOverlayDriver`, zero-copy `SourceConstantAlpha` scrim, focusable popovers (`BookmarkPopupView`, `WM_ACTIVATE -> bounds_changed`), `PopupShell`/`MenuItem`, `PageContextMenuView`, `FindBarPopupView`, tooltips & `.danger_on_hover()` |
| [references/chrome-and-panels.md](./references/chrome-and-panels.md) | `.active`/`.anonymous`/`theme.css` cascade, customize mode (non-layout outlines, multi-panel chrome, `Spacer`/`FlexibleSpacer`), vertical side panels & `SidePanelOverlayView`, pinned tabs & audio indicator, Bookmarks Bar, address-bar URL parts |
| [references/drag-and-drop.md](./references/drag-and-drop.md) | Tab drag (resting bounds, vertical 2D pinned drag, turning-point overlap, tear-off & cross-window docking), toolbar/palette 16ms polling, external OS file drag (`ExternalPaths`), in-page drag + `.occlude()` capture routing |
| [references/pages-and-perf.md](./references/pages-and-perf.md) | Selection switches vs. action buttons, `vetra://settings` canonical URLs/per-tab state/`beforeunload`, Downloads UI, render-path favicon/history caching, `CoalescedBackgroundWriter`, `dev` `opt-level`, planned UI notes |
