use gpui::{
    App, Context, FocusHandle, IntoElement, KeyDownEvent, MouseButton, Render, RenderImage,
    SharedString, Task, TextRun, Window, div, img, prelude::*, px,
};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use vetra_core::{
    BrowserState, Language, ShortcutAction, ShortcutBindings, TabId, TabLifecycle, ToolbarItem,
    format_shortcut, map_key_to_us_qwerty,
};

use crate::motion::{
    FULLSCREEN_TOAST_HEIGHT_PX, FULLSCREEN_TOAST_TOP_OFFSET_PX, FullscreenToastMotion,
    InteractiveMotion, apply_press_tint, lerp_hsla, lerp_optional_hsla,
};
use crate::widgets::{
    Button, ButtonSize, ButtonVariant, Divider, IconButton, IconGlyph, MENU_ITEM_HEIGHT_PX,
    MENU_POPUP_DEFAULT_WIDTH, MenuItem, PopupShell, TextLink, UiLabel, UiPalette, VectorIcon,
    menu_popup_height, sync_window_hover_state,
};
use crate::{raw_window_hwnd_usize, sync_fullscreen_toast_hwnd};

pub const MENU_POPUP_WIDTH: f32 = MENU_POPUP_DEFAULT_WIDTH;
pub const MENU_POPUP_HEIGHT: f32 = menu_popup_height(5, 3);

pub const CLOSE_CONFIRM_DIALOG_WIDTH: f32 = 420.0;
pub const CLOSE_CONFIRM_DIALOG_HEIGHT: f32 = 172.0;

pub const TOOLBAR_CONTEXT_MENU_WIDTH: f32 = 220.0;

pub fn toolbar_context_menu_height(has_remove_item: bool) -> f32 {
    if has_remove_item {
        menu_popup_height(2, 1)
    } else {
        menu_popup_height(1, 0)
    }
}

pub const CUSTOMIZE_TOOLBAR_PALETTE_WIDTH: f32 = 468.0;
pub const CUSTOMIZE_TOOLBAR_PALETTE_MIN_HEIGHT: f32 = 220.0;
const CUSTOMIZE_PALETTE_TILE_WIDTH_PX: f32 = 102.0;
const CUSTOMIZE_PALETTE_TILE_HEIGHT_PX: f32 = 76.0;
const CUSTOMIZE_PALETTE_TILE_GAP_PX: f32 = 8.0;
const CUSTOMIZE_PALETTE_COLS: usize = 4;
// Header (~60px) + drop-zone padding (24px) + footer (~54px) + outer padding (32px) + borders (2px).
const CUSTOMIZE_PALETTE_CHROME_HEIGHT_PX: f32 = 172.0;

pub fn compute_customize_palette_height(item_count: usize) -> f32 {
    let rows = item_count.max(1).div_ceil(CUSTOMIZE_PALETTE_COLS);
    let grid_h = rows as f32 * CUSTOMIZE_PALETTE_TILE_HEIGHT_PX
        + rows.saturating_sub(1) as f32 * CUSTOMIZE_PALETTE_TILE_GAP_PX;
    (CUSTOMIZE_PALETTE_CHROME_HEIGHT_PX + grid_h).max(CUSTOMIZE_TOOLBAR_PALETTE_MIN_HEIGHT)
}

fn toolbar_item_label(item: ToolbarItem, language: Language) -> &'static str {
    let s = language.strings();
    match item {
        ToolbarItem::TabStrip => s.toolbar_item_tab_strip,
        ToolbarItem::Back => s.toolbar_item_back,
        ToolbarItem::Forward => s.toolbar_item_forward,
        ToolbarItem::Reload => s.toolbar_item_reload,
        ToolbarItem::AddressBar => s.toolbar_item_address_bar,
        ToolbarItem::Menu => s.toolbar_item_menu,
        ToolbarItem::Spacer => s.toolbar_item_spacer,
    }
}

fn toolbar_item_icon(item: ToolbarItem) -> IconGlyph {
    match item {
        ToolbarItem::TabStrip => IconGlyph::PanelTop,
        ToolbarItem::Back => IconGlyph::ArrowLeft,
        ToolbarItem::Forward => IconGlyph::ArrowRight,
        ToolbarItem::Reload => IconGlyph::RotateCw,
        ToolbarItem::AddressBar => IconGlyph::Search,
        ToolbarItem::Menu => IconGlyph::Menu,
        ToolbarItem::Spacer => IconGlyph::Spacer,
    }
}

pub const TAB_CONTEXT_MENU_WIDTH: f32 = 260.0;
pub const TAB_CONTEXT_MENU_HEIGHT: f32 = menu_popup_height(10, 3);

pub const NAV_HISTORY_MENU_WIDTH: f32 = 260.0;
pub const NAV_HISTORY_MENU_MAX_ITEMS: usize = 12;

pub fn compute_nav_history_menu_height(entry_count: usize) -> f32 {
    let history_rows = if entry_count == 0 {
        1
    } else {
        entry_count.min(NAV_HISTORY_MENU_MAX_ITEMS)
    };
    // History rows (or 1 muted "No pages" row) + 1 divider + 1 checkbox row.
    menu_popup_height(history_rows + 1, 1)
}

pub const FULLSCREEN_TOAST_HEIGHT: f32 = FULLSCREEN_TOAST_HEIGHT_PX;
const FULLSCREEN_TOAST_TEXT_SIZE_PX: f32 = 14.0;
const FULLSCREEN_TOAST_CHROME_BUDGET_PX: f32 = 68.0;
const FULLSCREEN_TOAST_MIN_WIDTH_PX: f32 = 220.0;
const FULLSCREEN_TOAST_MAX_WIDTH_PX: f32 = 680.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FullscreenToastCopy {
    pub prefix: String,
    pub action: &'static str,
    pub suffix: &'static str,
}

pub fn fullscreen_toast_copy(
    language: Language,
    is_content_fullscreen: bool,
    fullscreen_key_display: Option<&str>,
) -> FullscreenToastCopy {
    let strings = language.strings();
    let prefix = if is_content_fullscreen {
        strings.fullscreen_exit_esc_prefix.to_string()
    } else {
        language.format_fullscreen_key_prefix(fullscreen_key_display)
    };
    FullscreenToastCopy {
        prefix,
        action: strings.fullscreen_exit_action,
        suffix: strings.fullscreen_exit_suffix,
    }
}

pub fn measure_fullscreen_toast_width(copy: &FullscreenToastCopy, window: &Window) -> f32 {
    let text_style = window.text_style();
    let mut text_width_px = 0.0_f32;
    for segment in [copy.prefix.as_str(), copy.action, copy.suffix] {
        if segment.is_empty() {
            continue;
        }
        let text: SharedString = segment.to_string().into();
        let run = TextRun {
            len: text.len(),
            font: text_style.font(),
            color: text_style.color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line =
            window
                .text_system()
                .shape_line(text, px(FULLSCREEN_TOAST_TEXT_SIZE_PX), &[run], None);
        text_width_px += f32::from(line.width).ceil();
    }
    (text_width_px + FULLSCREEN_TOAST_CHROME_BUDGET_PX)
        .clamp(FULLSCREEN_TOAST_MIN_WIDTH_PX, FULLSCREEN_TOAST_MAX_WIDTH_PX)
}

pub struct MenuPopupView {
    focus_handle: FocusHandle,
    palette: UiPalette,
    language: Language,
    new_window_hint: Option<SharedString>,
    settings_hint: Option<SharedString>,
    exit_hint: Option<SharedString>,
    customizing_toolbar: bool,
    on_new_window: Rc<dyn Fn(&mut App)>,
    on_toggle_customize_toolbar: Rc<dyn Fn(&mut App)>,
    on_open_settings: Rc<dyn Fn(&mut App)>,
    on_open_about: Rc<dyn Fn(&mut App)>,
    on_exit: Rc<dyn Fn(&mut App)>,
}

impl MenuPopupView {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        palette: UiPalette,
        language: Language,
        new_window_hint: Option<SharedString>,
        settings_hint: Option<SharedString>,
        exit_hint: Option<SharedString>,
        customizing_toolbar: bool,
        on_new_window: Rc<dyn Fn(&mut App)>,
        on_toggle_customize_toolbar: Rc<dyn Fn(&mut App)>,
        on_open_settings: Rc<dyn Fn(&mut App)>,
        on_open_about: Rc<dyn Fn(&mut App)>,
        on_exit: Rc<dyn Fn(&mut App)>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();

        Self {
            focus_handle,
            palette,
            language,
            new_window_hint,
            settings_hint,
            exit_hint,
            customizing_toolbar,
            on_new_window,
            on_toggle_customize_toolbar,
            on_open_settings,
            on_open_about,
            on_exit,
        }
    }

    pub fn set_palette(&mut self, palette: UiPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    pub fn set_language(&mut self, language: Language, cx: &mut Context<Self>) {
        self.language = language;
        cx.notify();
    }

    pub fn set_new_window_hint(&mut self, hint: Option<SharedString>, cx: &mut Context<Self>) {
        self.new_window_hint = hint;
        cx.notify();
    }

    pub fn set_settings_hint(&mut self, hint: Option<SharedString>, cx: &mut Context<Self>) {
        self.settings_hint = hint;
        cx.notify();
    }

    pub fn set_exit_hint(&mut self, hint: Option<SharedString>, cx: &mut Context<Self>) {
        self.exit_hint = hint;
        cx.notify();
    }

    pub fn set_customizing_toolbar(&mut self, active: bool, cx: &mut Context<Self>) {
        self.customizing_toolbar = active;
        cx.notify();
    }
}

impl Render for MenuPopupView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        let p = self.palette;
        let strings = self.language.strings();
        let on_new_window = self.on_new_window.clone();
        let on_customize = self.on_toggle_customize_toolbar.clone();
        let on_settings = self.on_open_settings.clone();
        let on_about = self.on_open_about.clone();
        let on_exit = self.on_exit.clone();
        let customize_label = if self.customizing_toolbar {
            strings.menu_done_customizing
        } else {
            strings.menu_customize_toolbar
        };
        let mut new_window_item = MenuItem::new("menu-new-window", strings.menu_new_window)
            .palette(p)
            .on_click(cx.listener(move |_this, _, window, cx| {
                window.remove_window();
                on_new_window(cx);
            }));
        if let Some(ref hint) = self.new_window_hint {
            new_window_item = new_window_item.hint(hint.clone());
        }
        let mut settings_item = MenuItem::new("menu-settings", strings.menu_settings)
            .palette(p)
            .on_click(cx.listener(move |_this, _, window, cx| {
                window.remove_window();
                on_settings(cx);
            }));
        if let Some(ref hint) = self.settings_hint {
            settings_item = settings_item.hint(hint.clone());
        }

        let mut exit_item = MenuItem::new("menu-exit", strings.menu_exit)
            .palette(p)
            .on_click(cx.listener(move |_this, _, window, cx| {
                window.remove_window();
                on_exit(cx);
            }));
        if let Some(ref hint) = self.exit_hint {
            exit_item = exit_item.hint(hint.clone());
        }

        PopupShell::new(self.focus_handle.clone())
            .palette(p)
            .child(new_window_item)
            .child(Divider::menu().palette(p))
            .child(
                MenuItem::new("menu-customize-toolbar", customize_label)
                    .palette(p)
                    .on_click(cx.listener(move |_this, _, window, cx| {
                        window.remove_window();
                        on_customize(cx);
                    })),
            )
            .child(Divider::menu().palette(p))
            .child(settings_item)
            .child(
                MenuItem::new("menu-about", strings.menu_about)
                    .palette(p)
                    .on_click(cx.listener(move |_this, _, window, cx| {
                        window.remove_window();
                        on_about(cx);
                    })),
            )
            .child(Divider::menu().palette(p))
            .child(exit_item)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabContextAction {
    NewTabRight,
    Reload,
    Duplicate,
    CopyAddress,
    UnloadTab,
    UnloadOtherTabs,
    CloseTab,
    CloseOtherTabs,
    CloseTabsToRight,
    CustomizeToolbar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabContextMenuFlags {
    pub can_reload: bool,
    pub can_copy_address: bool,
    pub can_unload_tab: bool,
    pub can_unload_others: bool,
    pub can_close_others: bool,
    pub can_close_right: bool,
}

pub fn resolve_tab_context_menu_flags(
    state: &BrowserState,
    tab_id: TabId,
) -> Option<TabContextMenuFlags> {
    let idx = state.tabs.iter().position(|t| t.id == tab_id)?;
    let tab = &state.tabs[idx];
    let is_internal = tab.is_internal();
    Some(TabContextMenuFlags {
        can_reload: !is_internal,
        can_copy_address: !tab.url.trim().is_empty(),
        can_unload_tab: !is_internal && tab.lifecycle != TabLifecycle::Unloaded,
        can_unload_others: state.can_unload_other_tabs(tab_id),
        can_close_others: state.tabs.len() > 1,
        can_close_right: idx + 1 < state.tabs.len(),
    })
}

pub fn clamp_context_menu_origin(
    cursor_x: f32,
    cursor_y: f32,
    popup_w: f32,
    popup_h: f32,
    area_x: f32,
    area_y: f32,
    area_w: f32,
    area_h: f32,
) -> (f32, f32) {
    const EDGE_MARGIN_PX: f32 = 4.0;
    let min_x = area_x + EDGE_MARGIN_PX;
    let min_y = area_y + EDGE_MARGIN_PX;
    let max_right = area_x + area_w - EDGE_MARGIN_PX;
    let max_bottom = area_y + area_h - EDGE_MARGIN_PX;

    let x = if cursor_x + popup_w > max_right {
        (max_right - popup_w).max(min_x)
    } else {
        cursor_x.max(min_x)
    };
    let y = if cursor_y + popup_h > max_bottom {
        (cursor_y - popup_h).max(min_y)
    } else {
        cursor_y.max(min_y)
    };
    (x, y)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TabContextMenuHints {
    pub reload: Option<SharedString>,
    pub duplicate: Option<SharedString>,
    pub unload_tab: Option<SharedString>,
    pub unload_others: Option<SharedString>,
    pub close_tab: Option<SharedString>,
    pub close_others: Option<SharedString>,
    pub close_right: Option<SharedString>,
}

pub fn resolve_tab_context_menu_hints(shortcuts: &ShortcutBindings) -> TabContextMenuHints {
    TabContextMenuHints {
        reload: shortcuts
            .primary_display(ShortcutAction::ReloadTab)
            .map(SharedString::from),
        duplicate: shortcuts
            .primary_display(ShortcutAction::DuplicateTab)
            .map(SharedString::from),
        unload_tab: shortcuts
            .primary_display(ShortcutAction::UnloadTab)
            .map(SharedString::from),
        unload_others: shortcuts
            .primary_display(ShortcutAction::UnloadOtherTabs)
            .map(SharedString::from),
        close_tab: shortcuts
            .primary_display(ShortcutAction::CloseTab)
            .map(SharedString::from),
        close_others: shortcuts
            .primary_display(ShortcutAction::CloseOtherTabs)
            .map(SharedString::from),
        close_right: shortcuts
            .primary_display(ShortcutAction::CloseTabsToRight)
            .map(SharedString::from),
    }
}

pub struct TabContextMenuView {
    focus_handle: FocusHandle,
    palette: UiPalette,
    language: Language,
    flags: TabContextMenuFlags,
    hints: TabContextMenuHints,
    customizing_toolbar: bool,
    on_action: Rc<dyn Fn(TabContextAction, &mut App)>,
}

impl TabContextMenuView {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        palette: UiPalette,
        language: Language,
        flags: TabContextMenuFlags,
        hints: TabContextMenuHints,
        customizing_toolbar: bool,
        on_action: Rc<dyn Fn(TabContextAction, &mut App)>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();

        Self {
            focus_handle,
            palette,
            language,
            flags,
            hints,
            customizing_toolbar,
            on_action,
        }
    }

    pub fn set_palette(&mut self, palette: UiPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    pub fn set_language(&mut self, language: Language, cx: &mut Context<Self>) {
        self.language = language;
        cx.notify();
    }

    pub fn set_hints(&mut self, hints: TabContextMenuHints, cx: &mut Context<Self>) {
        self.hints = hints;
        cx.notify();
    }
}

impl Render for TabContextMenuView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let strings = self.language.strings();
        let flags = self.flags;
        let hints = self.hints.clone();
        let make_item = |id: &'static str,
                         label: &'static str,
                         hint: Option<SharedString>,
                         enabled: bool,
                         action: TabContextAction| {
            let cb = self.on_action.clone();
            let mut item = MenuItem::new(id, label)
                .palette(p)
                .disabled(!enabled)
                .on_click(cx.listener(move |_this, _, window, cx| {
                    window.remove_window();
                    cb(action, cx);
                }));
            if let Some(h) = hint {
                item = item.hint(h);
            }
            item
        };

        PopupShell::new(self.focus_handle.clone())
            .palette(p)
            .child(make_item(
                "tab-ctx-new-right",
                strings.tab_menu_new_tab_right,
                None,
                true,
                TabContextAction::NewTabRight,
            ))
            .child(make_item(
                "tab-ctx-reload",
                strings.tab_menu_reload,
                hints.reload,
                flags.can_reload,
                TabContextAction::Reload,
            ))
            .child(make_item(
                "tab-ctx-duplicate",
                strings.tab_menu_duplicate,
                hints.duplicate,
                true,
                TabContextAction::Duplicate,
            ))
            .child(make_item(
                "tab-ctx-copy-url",
                strings.tab_menu_copy_url,
                None,
                flags.can_copy_address,
                TabContextAction::CopyAddress,
            ))
            .child(Divider::menu().palette(p))
            .child(make_item(
                "tab-ctx-unload",
                strings.tab_menu_unload,
                hints.unload_tab,
                flags.can_unload_tab,
                TabContextAction::UnloadTab,
            ))
            .child(make_item(
                "tab-ctx-unload-others",
                strings.tab_menu_unload_others,
                hints.unload_others,
                flags.can_unload_others,
                TabContextAction::UnloadOtherTabs,
            ))
            .child(Divider::menu().palette(p))
            .child(make_item(
                "tab-ctx-close",
                strings.tab_menu_close,
                hints.close_tab,
                true,
                TabContextAction::CloseTab,
            ))
            .child(make_item(
                "tab-ctx-close-others",
                strings.tab_menu_close_others,
                hints.close_others,
                flags.can_close_others,
                TabContextAction::CloseOtherTabs,
            ))
            .child(make_item(
                "tab-ctx-close-right",
                strings.tab_menu_close_right,
                hints.close_right,
                flags.can_close_right,
                TabContextAction::CloseTabsToRight,
            ))
            .child(Divider::menu().palette(p))
            .child(make_item(
                "tab-ctx-customize-toolbar",
                if self.customizing_toolbar {
                    strings.menu_done_customizing
                } else {
                    strings.menu_customize_toolbar
                },
                None,
                true,
                TabContextAction::CustomizeToolbar,
            ))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavHistoryDirection {
    Back,
    Forward,
}

#[derive(Clone)]
pub struct NavHistoryMenuEntry {
    pub delta: isize,
    pub title: SharedString,
    pub favicon: Option<Arc<RenderImage>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavHistoryMenuAction {
    GoToDelta(isize),
    ToggleHideWhenEmpty,
}

pub struct NavHistoryMenuView {
    focus_handle: FocusHandle,
    palette: UiPalette,
    language: Language,
    direction: NavHistoryDirection,
    entries: Vec<NavHistoryMenuEntry>,
    hide_when_empty: bool,
    on_action: Rc<dyn Fn(NavHistoryMenuAction, &mut App)>,
}

impl NavHistoryMenuView {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        palette: UiPalette,
        language: Language,
        direction: NavHistoryDirection,
        entries: Vec<NavHistoryMenuEntry>,
        hide_when_empty: bool,
        on_action: Rc<dyn Fn(NavHistoryMenuAction, &mut App)>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();

        Self {
            focus_handle,
            palette,
            language,
            direction,
            entries,
            hide_when_empty,
            on_action,
        }
    }

    pub fn set_palette(&mut self, palette: UiPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    pub fn set_language(&mut self, language: Language, cx: &mut Context<Self>) {
        self.language = language;
        cx.notify();
    }

    pub fn set_entries(&mut self, entries: Vec<NavHistoryMenuEntry>, cx: &mut Context<Self>) {
        self.entries = entries;
        cx.notify();
    }
}

impl Render for NavHistoryMenuView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        let p = self.palette;
        let strings = self.language.strings();
        let dir_tag = match self.direction {
            NavHistoryDirection::Back => "back",
            NavHistoryDirection::Forward => "forward",
        };
        let mut shell = PopupShell::new(self.focus_handle.clone()).palette(p);

        if self.entries.is_empty() {
            let empty_id = gpui::ElementId::Name(SharedString::from(format!(
                "nav-hist-empty-{dir_tag}"
            )));
            shell = shell.child(
                MenuItem::new(empty_id, strings.nav_menu_empty)
                    .palette(p)
                    .disabled(true),
            );
        } else {
            for (idx, entry) in self.entries.iter().take(NAV_HISTORY_MENU_MAX_ITEMS).enumerate() {
                let delta = entry.delta;
                let title = entry.title.clone();
                let favicon = entry.favicon.clone();
                let cb = self.on_action.clone();
                let id = gpui::ElementId::Name(SharedString::from(format!(
                    "nav-hist-{dir_tag}-{idx}"
                )));
                let on_click = cx.listener(move |_this, _, window, cx| {
                    window.remove_window();
                    cb(NavHistoryMenuAction::GoToDelta(delta), cx);
                });
                shell = shell.child(
                    InteractiveMotion::new(id.clone(), move |frame| {
                        let cur_fg = lerp_hsla(p.text_primary, p.text_strong, frame.hover);
                        let cur_bg = lerp_optional_hsla(None, Some(p.popup_item_hover_bg), frame.hover)
                            .map(|c| apply_press_tint(c, frame.press));
                        let leading = if let Some(fav) = favicon.clone() {
                            div()
                                .w(px(14.0))
                                .h(px(14.0))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    img(fav)
                                        .w(px(14.0))
                                        .h(px(14.0))
                                        .rounded(px(2.0)),
                                )
                        } else {
                            div()
                                .w(px(14.0))
                                .h(px(14.0))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(VectorIcon::new(IconGlyph::Globe).size(13.0))
                        };
                        let mut row = div()
                            .id(id)
                            .w_full()
                            .h(px(MENU_ITEM_HEIGHT_PX))
                            .px(px(10.0))
                            .flex_shrink_0()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .rounded(px(5.0))
                            .text_size(px(13.0))
                            .line_height(px(18.0))
                            .text_color(cur_fg)
                            .child(leading)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .truncate()
                                    .child(UiLabel::new(title)),
                            )
                            .on_click(on_click);
                        if let Some(bg_c) = cur_bg {
                            row = row.bg(bg_c);
                        }
                        row
                    }),
                );
            }
        }

        let toggle_cb = self.on_action.clone();
        let checked = self.hide_when_empty;
        let toggle_id = gpui::ElementId::Name(SharedString::from(format!(
            "nav-hist-hide-{dir_tag}"
        )));
        let on_toggle = cx.listener(move |_this, _, window, cx| {
            window.remove_window();
            toggle_cb(NavHistoryMenuAction::ToggleHideWhenEmpty, cx);
        });

        shell = shell.child(Divider::menu().palette(p)).child(
            InteractiveMotion::new(toggle_id.clone(), move |frame| {
                let cur_fg = lerp_hsla(p.text_primary, p.text_strong, frame.hover);
                let cur_bg = lerp_optional_hsla(None, Some(p.popup_item_hover_bg), frame.hover)
                    .map(|c| apply_press_tint(c, frame.press));
                let mut leading = div()
                    .w(px(14.0))
                    .h(px(14.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center();
                if checked {
                    leading = leading.child(VectorIcon::new(IconGlyph::Check).size(13.0));
                }
                let mut row = div()
                    .id(toggle_id)
                    .w_full()
                    .h(px(MENU_ITEM_HEIGHT_PX))
                    .px(px(10.0))
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .rounded(px(5.0))
                    .text_size(px(13.0))
                    .line_height(px(18.0))
                    .text_color(cur_fg)
                    .child(leading)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .truncate()
                            .child(UiLabel::new(strings.nav_menu_hide_when_empty)),
                    )
                    .on_click(on_toggle);
                if let Some(bg_c) = cur_bg {
                    row = row.bg(bg_c);
                }
                row
            }),
        );

        shell
    }
}

pub struct ToolbarContextMenuView {
    focus_handle: FocusHandle,
    palette: UiPalette,
    language: Language,
    customizing_toolbar: bool,
    on_toggle_customize: Rc<dyn Fn(&mut App)>,
    on_remove_item: Option<Rc<dyn Fn(&mut App)>>,
}

impl ToolbarContextMenuView {
    pub fn new(
        palette: UiPalette,
        language: Language,
        customizing_toolbar: bool,
        on_toggle_customize: Rc<dyn Fn(&mut App)>,
        on_remove_item: Option<Rc<dyn Fn(&mut App)>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            palette,
            language,
            customizing_toolbar,
            on_toggle_customize,
            on_remove_item,
        }
    }

    pub fn set_palette(&mut self, palette: UiPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    pub fn set_language(&mut self, language: Language, cx: &mut Context<Self>) {
        self.language = language;
        cx.notify();
    }

    pub fn set_customizing_toolbar(
        &mut self,
        customizing_toolbar: bool,
        cx: &mut Context<Self>,
    ) {
        self.customizing_toolbar = customizing_toolbar;
        if !customizing_toolbar {
            self.on_remove_item = None;
        }
        cx.notify();
    }
}

impl Render for ToolbarContextMenuView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        let p = self.palette;
        let strings = self.language.strings();
        let on_toggle = self.on_toggle_customize.clone();
        let toggle_label = if self.customizing_toolbar {
            strings.menu_done_customizing
        } else {
            strings.menu_customize_toolbar
        };

        let mut shell = PopupShell::new(self.focus_handle.clone()).palette(p);
        if self.customizing_toolbar
            && let Some(on_remove) = self.on_remove_item.clone()
        {
            shell = shell
                .child(
                    MenuItem::new("toolbar-menu-remove-item", strings.menu_remove_toolbar_item)
                        .palette(p)
                        .on_click(cx.listener(move |_this, _, window, cx| {
                            window.remove_window();
                            on_remove(cx);
                        })),
                )
                .child(Divider::menu().palette(p));
        }

        shell.child(
            MenuItem::new("toolbar-menu-customize", toggle_label)
                .palette(p)
                .on_click(cx.listener(move |_this, _, window, cx| {
                    window.remove_window();
                    on_toggle(cx);
                })),
        )
    }
}

/// Centered floating customization palette (`WindowKind::PopUp`) shown while toolbar
/// customization mode is active. Displays repeatable items (such as `Spacer`) plus any
/// unique items currently removed from toolbars, acts as a drop target for removing items,
/// and provides `Reset` and `Done` actions without shifting the web page underneath.
pub struct CustomizeToolbarBarView {
    focus_handle: FocusHandle,
    palette: UiPalette,
    language: Language,
    is_default_order: bool,
    available_items: Vec<ToolbarItem>,
    drop_hover: bool,
    on_start_drag: Rc<dyn Fn(ToolbarItem, &mut App)>,
    on_reset: Rc<dyn Fn(&mut App)>,
    on_done: Rc<dyn Fn(&mut App)>,
}

impl CustomizeToolbarBarView {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        palette: UiPalette,
        language: Language,
        is_default_order: bool,
        available_items: Vec<ToolbarItem>,
        on_start_drag: Rc<dyn Fn(ToolbarItem, &mut App)>,
        on_reset: Rc<dyn Fn(&mut App)>,
        on_done: Rc<dyn Fn(&mut App)>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            palette,
            language,
            is_default_order,
            available_items,
            drop_hover: false,
            on_start_drag,
            on_reset,
            on_done,
        }
    }

    pub fn set_palette(&mut self, palette: UiPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    pub fn set_language(&mut self, language: Language, cx: &mut Context<Self>) {
        self.language = language;
        cx.notify();
    }

    pub fn set_is_default_order(&mut self, is_default_order: bool, cx: &mut Context<Self>) {
        if self.is_default_order == is_default_order {
            return;
        }
        self.is_default_order = is_default_order;
        cx.notify();
    }

    pub fn set_available_items(&mut self, available_items: Vec<ToolbarItem>, cx: &mut Context<Self>) {
        if self.available_items == available_items {
            return;
        }
        self.available_items = available_items;
        cx.notify();
    }

    pub fn set_drop_hover(&mut self, drop_hover: bool, cx: &mut Context<Self>) {
        if self.drop_hover == drop_hover {
            return;
        }
        self.drop_hover = drop_hover;
        cx.notify();
    }
}

impl Render for CustomizeToolbarBarView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        let p = self.palette;
        let strings = self.language.strings();
        let on_reset = self.on_reset.clone();
        let on_done = self.on_done.clone();
        let drop_accent: gpui::Hsla = gpui::rgba(0x60a5faff).into();

        let mut reset_btn = Button::new("customize-toolbar-reset", strings.toolbar_customize_reset)
            .palette(p)
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::Sm)
            .disabled(self.is_default_order);
        if !self.is_default_order {
            reset_btn = reset_btn.on_click(cx.listener(move |_this, _, _window, cx| {
                on_reset(cx);
            }));
        }

        let on_done_key = on_done.clone();
        let done_btn = Button::new("customize-toolbar-done", strings.toolbar_customize_done)
            .palette(p)
            .primary()
            .size(ButtonSize::Sm)
            .on_click(cx.listener(move |_this, _, window, cx| {
                window.remove_window();
                on_done(cx);
            }));

        let mut grid = div()
            .w_full()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_start()
            .gap(px(CUSTOMIZE_PALETTE_TILE_GAP_PX));

        for &item in &self.available_items {
            let label = toolbar_item_label(item, self.language);
            let icon = toolbar_item_icon(item);
            let is_repeatable = item.is_repeatable();
            let badge_text = strings.toolbar_item_repeatable_badge;
            let on_drag = self.on_start_drag.clone();
            let tile_id = gpui::ElementId::Name(SharedString::from(format!(
                "customize-palette-item-{}",
                item.config_key()
            )));
            let on_mouse_down = cx.listener(move |_this, _event: &gpui::MouseDownEvent, _window, cx| {
                on_drag(item, cx);
                cx.stop_propagation();
            });
            grid = grid.child(
                InteractiveMotion::new(tile_id.clone(), move |frame| {
                    let base_bg = lerp_hsla(p.popup_bg, p.text_strong, 0.075);
                    let bg = lerp_hsla(base_bg, p.popup_item_hover_bg, frame.hover);
                    let bg = apply_press_tint(bg, frame.press);
                    let base_border = lerp_hsla(p.popup_border, p.text_strong, 0.14);
                    let border_col = lerp_hsla(base_border, drop_accent, frame.hover * 0.75);
                    let fg = lerp_hsla(p.text_primary, p.text_strong, frame.hover);
                    let mut tile = div()
                        .id(tile_id)
                        .w(px(CUSTOMIZE_PALETTE_TILE_WIDTH_PX))
                        .h(px(CUSTOMIZE_PALETTE_TILE_HEIGHT_PX))
                        .px(px(6.0))
                        .py(px(8.0))
                        .flex_shrink_0()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(4.0))
                        .rounded(px(7.0))
                        .border_1()
                        .border_color(border_col)
                        .bg(bg)
                        .text_color(fg)
                        .cursor_default()
                        .on_mouse_down(MouseButton::Left, on_mouse_down)
                        .child(
                            div()
                                .w(px(28.0))
                                .h(px(28.0))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(6.0))
                                .text_color(fg)
                                .child(VectorIcon::new(icon).size(17.0)),
                        )
                        .child(
                            div()
                                .w_full()
                                .text_size(px(12.0))
                                .line_height(px(14.0))
                                .text_color(fg)
                                .text_center()
                                .truncate()
                                .child(UiLabel::new(label)),
                        );
                    if is_repeatable {
                        tile = tile.child(
                            div()
                                .text_size(px(10.0))
                                .line_height(px(11.0))
                                .text_color(p.text_muted)
                                .text_center()
                                .truncate()
                                .child(UiLabel::new(badge_text)),
                        );
                    }
                    tile
                }),
            );
        }

        let drop_zone_border = if self.drop_hover {
            drop_accent
        } else {
            p.popup_border
        };
        let drop_zone_bg = if self.drop_hover {
            drop_accent.opacity(0.14)
        } else {
            p.text_primary.opacity(0.03)
        };

        let drop_zone = div()
            .w_full()
            .flex_1()
            .min_h(px(CUSTOMIZE_PALETTE_TILE_HEIGHT_PX + 24.0))
            .p(px(12.0))
            .rounded(px(8.0))
            .border_1()
            .when(self.drop_hover, |el| el.border_dashed())
            .border_color(drop_zone_border)
            .bg(drop_zone_bg)
            .flex()
            .flex_col()
            .items_start()
            .justify_between()
            .gap(px(8.0))
            .child(grid)
            .when(self.drop_hover, |el| {
                el.child(
                    div()
                        .w_full()
                        .text_size(px(12.0))
                        .line_height(px(16.0))
                        .text_color(drop_accent)
                        .text_center()
                        .child(UiLabel::new(strings.toolbar_customize_drop_hint)),
                )
            });

        div()
            .id("customize-toolbar-floating-bar")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(move |_this, event: &KeyDownEvent, window, cx| {
                let ks = &event.keystroke;
                if !ks.modifiers.control
                    && !ks.modifiers.platform
                    && !ks.modifiers.alt
                    && !ks.modifiers.shift
                    && ks.key.eq_ignore_ascii_case("escape")
                {
                    window.remove_window();
                    on_done_key(cx);
                    cx.stop_propagation();
                }
            }))
            .size_full()
            .rounded(px(8.0))
            .border_1()
            .border_color(lerp_hsla(p.popup_border, p.text_strong, 0.18))
            .bg(lerp_hsla(p.popup_bg, p.text_strong, 0.035))
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(15.0))
                            .line_height(px(20.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(p.text_strong)
                            .child(UiLabel::new(strings.toolbar_customize_title)),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .line_height(px(16.0))
                            .text_color(p.text_muted)
                            .child(UiLabel::new(strings.toolbar_customize_hint)),
                    ),
            )
            .child(drop_zone)
            .child(
                div()
                    .w_full()
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .child(reset_btn)
                    .child(done_btn),
            )
    }
}

pub fn toolbar_drag_ghost_size(item: ToolbarItem) -> (f32, f32) {
    match item {
        ToolbarItem::Back | ToolbarItem::Forward | ToolbarItem::Reload | ToolbarItem::Menu => {
            (34.0, 30.0)
        }
        ToolbarItem::Spacer => (28.0, 28.0),
        ToolbarItem::AddressBar | ToolbarItem::TabStrip => (148.0, 30.0),
    }
}

/// Click-through floating preview (`WindowKind::PopUp`) rendered under the cursor while
/// dragging a toolbar item from either a toolbar or the customization palette, sized to
/// resemble the actual toolbar element so placement stays easy to read.
pub struct ToolbarDragGhostView {
    palette: UiPalette,
    language: Language,
    item: ToolbarItem,
}

impl ToolbarDragGhostView {
    pub fn new(palette: UiPalette, language: Language, item: ToolbarItem) -> Self {
        Self {
            palette,
            language,
            item,
        }
    }

    pub fn set_state(
        &mut self,
        palette: UiPalette,
        language: Language,
        item: ToolbarItem,
        cx: &mut Context<Self>,
    ) {
        if self.palette == palette && self.language == language && self.item == item {
            return;
        }
        self.palette = palette;
        self.language = language;
        self.item = item;
        cx.notify();
    }
}

impl Render for ToolbarDragGhostView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let icon = toolbar_item_icon(self.item);
        let accent: gpui::Hsla = gpui::rgba(0x60a5faff).into();
        let bg = lerp_hsla(p.popup_bg, p.text_strong, 0.085);

        match self.item {
            ToolbarItem::Back
            | ToolbarItem::Forward
            | ToolbarItem::Reload
            | ToolbarItem::Menu => div()
                .id("toolbar-drag-ghost")
                .size_full()
                .rounded(px(8.0))
                .border_1()
                .border_color(accent)
                .bg(bg.opacity(0.95))
                .flex()
                .items_center()
                .justify_center()
                .text_color(p.text_strong)
                .child(VectorIcon::new(icon).size(15.0)),
            ToolbarItem::Spacer => div()
                .id("toolbar-drag-ghost")
                .size_full()
                .rounded(px(8.0))
                .border_1()
                .border_dashed()
                .border_color(accent)
                .bg(bg.opacity(0.65)),
            ToolbarItem::AddressBar | ToolbarItem::TabStrip => {
                let label = toolbar_item_label(self.item, self.language);
                div()
                    .id("toolbar-drag-ghost")
                    .size_full()
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(accent)
                    .bg(bg.opacity(0.95))
                    .px(px(10.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .text_color(p.text_strong)
                    .child(VectorIcon::new(icon).size(14.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.0))
                            .line_height(px(14.0))
                            .text_color(p.text_strong)
                            .truncate()
                            .child(UiLabel::new(label)),
                    )
            }
        }
    }
}

/// Non-focus-stealing top-center fullscreen exit card (`WindowKind::PopUp`) whose outer `HWND`
/// matches the card bounds 1:1 (avoiding Windows 11 DWM outer backdrop boxes) and slides smoothly
/// out of the top monitor edge on fullscreen enter or top-center cursor hover.
pub struct FullscreenToastView {
    focus_handle: FocusHandle,
    palette: UiPalette,
    language: Language,
    is_content_fullscreen: bool,
    fullscreen_shortcuts: Vec<String>,
    fullscreen_key_display: Option<String>,
    width_logical_px: f32,
    scale_factor: f32,
    motion: FullscreenToastMotion,
    toast_hwnd_raw: usize,
    parent_hwnd_raw: usize,
    cursor_in_keep_zone: bool,
    last_applied_phase_q: Option<i32>,
    hold_wake_deadline: Option<Instant>,
    _hold_timer: Option<Task<()>>,
    on_exit_fullscreen: Rc<dyn Fn(&mut App)>,
    on_dismiss: Rc<dyn Fn(&mut App)>,
}

impl FullscreenToastView {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        palette: UiPalette,
        language: Language,
        is_content_fullscreen: bool,
        fullscreen_shortcuts: Vec<String>,
        fullscreen_key_display: Option<String>,
        opened_by_cursor: bool,
        width_logical_px: f32,
        parent_scale_factor: f32,
        parent_hwnd_raw: usize,
        on_exit_fullscreen: Rc<dyn Fn(&mut App)>,
        on_dismiss: Rc<dyn Fn(&mut App)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        let now = Instant::now();
        let reduce_motion = cx.reduce_motion();
        let motion = FullscreenToastMotion::new(opened_by_cursor, now, reduce_motion);
        let toast_hwnd_raw = raw_window_hwnd_usize(window);
        let scale_factor = if parent_scale_factor.is_finite() && parent_scale_factor > 0.01 {
            parent_scale_factor
        } else {
            window.scale_factor()
        };
        let initial_phase = if reduce_motion { 1.0 } else { 0.0 };

        cx.foreground_executor()
            .spawn(async move {
                sync_fullscreen_toast_hwnd(
                    toast_hwnd_raw,
                    parent_hwnd_raw,
                    width_logical_px,
                    FULLSCREEN_TOAST_HEIGHT,
                    initial_phase,
                    FULLSCREEN_TOAST_TOP_OFFSET_PX,
                    scale_factor,
                    true,
                );
            })
            .detach();

        Self {
            focus_handle,
            palette,
            language,
            is_content_fullscreen,
            fullscreen_shortcuts,
            fullscreen_key_display,
            width_logical_px,
            scale_factor,
            motion,
            toast_hwnd_raw,
            parent_hwnd_raw,
            cursor_in_keep_zone: opened_by_cursor,
            last_applied_phase_q: None,
            hold_wake_deadline: None,
            _hold_timer: None,
            on_exit_fullscreen,
            on_dismiss,
        }
    }

    pub fn set_palette(&mut self, palette: UiPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    pub fn set_language(
        &mut self,
        language: Language,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> f32 {
        self.language = language;
        let copy = fullscreen_toast_copy(
            self.language,
            self.is_content_fullscreen,
            self.fullscreen_key_display.as_deref(),
        );
        let width_px = measure_fullscreen_toast_width(&copy, window);
        self.width_logical_px = width_px;
        self.last_applied_phase_q = None;
        cx.notify();
        width_px
    }

    pub fn set_fullscreen_shortcuts(
        &mut self,
        fullscreen_shortcuts: Vec<String>,
        fullscreen_key_display: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> f32 {
        self.fullscreen_shortcuts = fullscreen_shortcuts;
        self.fullscreen_key_display = fullscreen_key_display;
        let copy = fullscreen_toast_copy(
            self.language,
            self.is_content_fullscreen,
            self.fullscreen_key_display.as_deref(),
        );
        let width_px = measure_fullscreen_toast_width(&copy, window);
        self.width_logical_px = width_px;
        self.last_applied_phase_q = None;
        cx.notify();
        width_px
    }

    pub fn set_content_fullscreen(
        &mut self,
        is_content_fullscreen: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<f32> {
        if self.is_content_fullscreen == is_content_fullscreen {
            return None;
        }
        self.is_content_fullscreen = is_content_fullscreen;
        let copy = fullscreen_toast_copy(
            self.language,
            self.is_content_fullscreen,
            self.fullscreen_key_display.as_deref(),
        );
        let width_px = measure_fullscreen_toast_width(&copy, window);
        self.width_logical_px = width_px;
        self.last_applied_phase_q = None;
        cx.notify();
        Some(width_px)
    }

    pub fn set_cursor_in_keep_zone(
        &mut self,
        in_keep_zone: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cursor_in_keep_zone = in_keep_zone;
        let pinned = in_keep_zone || window.is_window_hovered();
        if self
            .motion
            .set_cursor_pinned(pinned, Instant::now(), cx.reduce_motion())
        {
            self.hold_wake_deadline = None;
            cx.notify();
        }
    }

    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.hold_wake_deadline = None;
        self._hold_timer = None;
        self.motion.dismiss(Instant::now(), cx.reduce_motion());
        (self.on_dismiss)(cx);
        cx.notify();
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.is_held {
            return;
        }
        let ks = &event.keystroke;
        let ctrl = ks.modifiers.control || ks.modifiers.platform;
        let shift = ks.modifiers.shift;
        let alt = ks.modifiers.alt;
        let has_mods = ctrl || alt || shift;
        let key = map_key_to_us_qwerty(&ks.key)
            .unwrap_or_else(|| ks.key.to_string())
            .to_ascii_lowercase();
        let esc_exit = !has_mods && key == "escape" && self.is_content_fullscreen;
        let shortcut_exit = format_shortcut(ctrl, shift, alt, &ks.key)
            .is_some_and(|sc| self.fullscreen_shortcuts.iter().any(|bound| bound == &sc));
        if esc_exit || shortcut_exit {
            window.remove_window();
            (self.on_exit_fullscreen)(cx);
        }
    }
}

impl Render for FullscreenToastView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        if !self.focus_handle.is_focused(window) {
            self.focus_handle.focus(window, cx);
        }
        let now = Instant::now();
        let reduce_motion = cx.reduce_motion();
        let pinned = self.cursor_in_keep_zone || window.is_window_hovered();
        if self.motion.set_cursor_pinned(pinned, now, reduce_motion) {
            self.hold_wake_deadline = None;
        }

        let (phase, animating, should_close) = self.motion.step(now, reduce_motion);
        if should_close {
            window.remove_window();
        } else {
            let phase_q = (phase * 2000.0).round() as i32;
            if self.last_applied_phase_q != Some(phase_q) {
                self.last_applied_phase_q = Some(phase_q);
                let toast_hwnd = self.toast_hwnd_raw;
                let parent_hwnd = self.parent_hwnd_raw;
                let width_px = self.width_logical_px;
                let scale = self.scale_factor;
                cx.foreground_executor()
                    .spawn(async move {
                        sync_fullscreen_toast_hwnd(
                            toast_hwnd,
                            parent_hwnd,
                            width_px,
                            FULLSCREEN_TOAST_HEIGHT,
                            phase,
                            FULLSCREEN_TOAST_TOP_OFFSET_PX,
                            scale,
                            false,
                        );
                    })
                    .detach();
            }

            if animating {
                window.request_animation_frame();
            } else if let Some(deadline) = self.motion.auto_hide_deadline()
                && self.hold_wake_deadline != Some(deadline)
            {
                self.hold_wake_deadline = Some(deadline);
                let wait = deadline.saturating_duration_since(now) + Duration::from_millis(8);
                let timer = cx.background_executor().timer(wait);
                self._hold_timer = Some(cx.spawn(async move |this, cx| {
                    timer.await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                }));
            }
        }

        let p = self.palette;
        let copy = fullscreen_toast_copy(
            self.language,
            self.is_content_fullscreen,
            self.fullscreen_key_display.as_deref(),
        );
        let on_exit = self.on_exit_fullscreen.clone();

        div()
            .size_full()
            .pl(px(14.0))
            .pr(px(6.0))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .rounded(px(8.0))
            .bg(p.popup_bg)
            .border_1()
            .border_color(p.popup_border)
            .overflow_hidden()
            .track_focus(&self.focus_handle)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.focus_handle.focus(window, cx);
                }),
            )
            .on_key_down(cx.listener(Self::handle_key_down))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_size(px(FULLSCREEN_TOAST_TEXT_SIZE_PX))
                    .line_height(px(20.0))
                    .text_color(p.text_primary)
                    .child(UiLabel::new(copy.prefix))
                    .child(
                        TextLink::new("fullscreen-toast-exit-link", copy.action)
                            .text_size(FULLSCREEN_TOAST_TEXT_SIZE_PX)
                            .optical_baseline()
                            .palette(p)
                            .on_click(cx.listener(move |_, _, window, cx| {
                                window.remove_window();
                                on_exit(cx);
                            })),
                    )
                    .child(UiLabel::new(copy.suffix)),
            )
            .child(
                IconButton::new("fullscreen-toast-close", IconGlyph::Close)
                    .ghost()
                    .box_size(28.0)
                    .icon_size(14.0)
                    .palette(p)
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.dismiss(cx);
                    })),
            )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseConfirmFocus {
    Cancel,
    CloseWindow,
    ExitBrowser,
}

impl CloseConfirmFocus {
    pub const fn step_forward(self) -> Self {
        match self {
            Self::Cancel => Self::CloseWindow,
            Self::CloseWindow => Self::ExitBrowser,
            Self::ExitBrowser => Self::Cancel,
        }
    }

    pub const fn step_backward(self) -> Self {
        match self {
            Self::Cancel => Self::ExitBrowser,
            Self::CloseWindow => Self::Cancel,
            Self::ExitBrowser => Self::CloseWindow,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CloseConfirmKeyOutcome {
    Focus(CloseConfirmFocus),
    Trigger(CloseConfirmFocus),
    Cancel,
}

fn resolve_close_confirm_key(
    current: CloseConfirmFocus,
    key: &str,
    shift: bool,
    ctrl_or_alt_or_platform: bool,
) -> Option<CloseConfirmKeyOutcome> {
    if ctrl_or_alt_or_platform {
        return None;
    }
    let canonical =
        map_key_to_us_qwerty(key).unwrap_or_else(|| key.to_ascii_lowercase());
    match canonical.as_str() {
        "escape" => Some(CloseConfirmKeyOutcome::Cancel),
        "tab" => Some(CloseConfirmKeyOutcome::Focus(if shift {
            current.step_backward()
        } else {
            current.step_forward()
        })),
        "right" if !shift => Some(CloseConfirmKeyOutcome::Focus(current.step_forward())),
        "left" if !shift => Some(CloseConfirmKeyOutcome::Focus(current.step_backward())),
        "enter" | "space" | " " if !shift => Some(CloseConfirmKeyOutcome::Trigger(current)),
        _ => None,
    }
}

pub struct CloseConfirmDialogView {
    focus_handle: FocusHandle,
    palette: UiPalette,
    language: Language,
    focused_button: CloseConfirmFocus,
    on_close_window: Rc<dyn Fn(&mut App)>,
    on_exit_browser: Rc<dyn Fn(&mut App)>,
    on_cancel: Rc<dyn Fn(&mut App)>,
}

impl CloseConfirmDialogView {
    pub fn new(
        palette: UiPalette,
        language: Language,
        on_close_window: Rc<dyn Fn(&mut App)>,
        on_exit_browser: Rc<dyn Fn(&mut App)>,
        on_cancel: Rc<dyn Fn(&mut App)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        Self {
            focus_handle,
            palette,
            language,
            focused_button: CloseConfirmFocus::CloseWindow,
            on_close_window,
            on_exit_browser,
            on_cancel,
        }
    }

    pub fn focus_dialog(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.focus(window, cx);
    }
}

impl Render for CloseConfirmDialogView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        let p = self.palette;
        let strings = self.language.strings();
        let focused_btn = self.focused_button;
        let on_close_window = self.on_close_window.clone();
        let on_exit_browser = self.on_exit_browser.clone();
        let on_cancel = self.on_cancel.clone();
        let on_close_key = on_close_window.clone();
        let on_exit_key = on_exit_browser.clone();
        let on_cancel_key = on_cancel.clone();

        let cancel_btn = Button::new("close-confirm-cancel", strings.close_confirm_cancel)
            .palette(p)
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Sm)
            .focused(focused_btn == CloseConfirmFocus::Cancel)
            .on_click(cx.listener(move |_this, _, _window, cx| {
                on_cancel(cx);
            }));

        let close_window_btn =
            Button::new("close-confirm-window", strings.close_confirm_close_window)
                .palette(p)
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Sm)
                .focused(focused_btn == CloseConfirmFocus::CloseWindow)
                .on_click(cx.listener(move |_this, _, _window, cx| {
                    on_close_window(cx);
                }));

        let exit_browser_btn =
            Button::new("close-confirm-exit", strings.close_confirm_exit_browser)
                .palette(p)
                .variant(ButtonVariant::Danger)
                .size(ButtonSize::Sm)
                .focused(focused_btn == CloseConfirmFocus::ExitBrowser)
                .on_click(cx.listener(move |_this, _, _window, cx| {
                    on_exit_browser(cx);
                }));

        div()
            .id("close-confirm-dialog")
            .track_focus(&self.focus_handle)
            .size_full()
            .rounded(px(8.0))
            .border_1()
            .border_color(lerp_hsla(p.popup_border, p.text_strong, 0.28))
            .bg(lerp_hsla(p.popup_bg, p.text_strong, 0.04))
            .p(px(18.0))
            .flex()
            .flex_col()
            .justify_between()
            .gap(px(12.0))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                let ks = &event.keystroke;
                let has_mods = ks.modifiers.control || ks.modifiers.platform || ks.modifiers.alt;
                if let Some(outcome) =
                    resolve_close_confirm_key(this.focused_button, &ks.key, ks.modifiers.shift, has_mods)
                {
                    cx.stop_propagation();
                    match outcome {
                        CloseConfirmKeyOutcome::Focus(next) => {
                            this.focused_button = next;
                            cx.notify();
                        }
                        CloseConfirmKeyOutcome::Cancel => {
                            on_cancel_key(cx);
                        }
                        CloseConfirmKeyOutcome::Trigger(target) => match target {
                            CloseConfirmFocus::Cancel => on_cancel_key(cx),
                            CloseConfirmFocus::CloseWindow => on_close_key(cx),
                            CloseConfirmFocus::ExitBrowser => on_exit_key(cx),
                        },
                    }
                }
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(16.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(p.text_strong)
                            .child(UiLabel::new(strings.close_confirm_title)),
                    )
                    .child(
                        div()
                            .text_size(px(13.5))
                            .text_color(p.text_muted)
                            .child(UiLabel::new(strings.close_confirm_message)),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .gap(px(10.0))
                    .child(cancel_btn)
                    .child(close_window_btn)
                    .child(exit_browser_btn),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CloseConfirmFocus, CloseConfirmKeyOutcome, MENU_POPUP_HEIGHT, resolve_close_confirm_key,
    };
    use crate::widgets::menu_popup_height;

    #[test]
    fn main_menu_popup_height_accounts_for_five_items_and_three_dividers() {
        assert_eq!(MENU_POPUP_HEIGHT, menu_popup_height(5, 3));
        assert_eq!(MENU_POPUP_HEIGHT, 191.0);
    }

    #[test]
    fn close_confirm_keyboard_navigation_cycles_with_tab_arrows_and_activates() {
        let mut focus = CloseConfirmFocus::CloseWindow;
        assert_eq!(
            resolve_close_confirm_key(focus, "tab", false, false),
            Some(CloseConfirmKeyOutcome::Focus(CloseConfirmFocus::ExitBrowser))
        );
        focus = CloseConfirmFocus::ExitBrowser;
        assert_eq!(
            resolve_close_confirm_key(focus, "right", false, false),
            Some(CloseConfirmKeyOutcome::Focus(CloseConfirmFocus::Cancel))
        );
        focus = CloseConfirmFocus::Cancel;
        assert_eq!(
            resolve_close_confirm_key(focus, "tab", true, false),
            Some(CloseConfirmKeyOutcome::Focus(CloseConfirmFocus::ExitBrowser))
        );
        assert_eq!(
            resolve_close_confirm_key(focus, "left", false, false),
            Some(CloseConfirmKeyOutcome::Focus(CloseConfirmFocus::ExitBrowser))
        );
        assert_eq!(
            resolve_close_confirm_key(CloseConfirmFocus::CloseWindow, "enter", false, false),
            Some(CloseConfirmKeyOutcome::Trigger(CloseConfirmFocus::CloseWindow))
        );
        assert_eq!(
            resolve_close_confirm_key(CloseConfirmFocus::ExitBrowser, "space", false, false),
            Some(CloseConfirmKeyOutcome::Trigger(CloseConfirmFocus::ExitBrowser))
        );
        assert_eq!(
            resolve_close_confirm_key(CloseConfirmFocus::ExitBrowser, "escape", false, false),
            Some(CloseConfirmKeyOutcome::Cancel)
        );
    }
}
