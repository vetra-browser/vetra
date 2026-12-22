use gpui::{
    App, Context, FocusHandle, IntoElement, KeyDownEvent, MouseButton, Render, RenderImage,
    SharedString, Task, TextRun, Window, div, prelude::*, px,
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
    InteractiveMotion, MODAL_SLIDE_OFFSET_PX, ModalMotionFrame, ModalMotionState, apply_press_tint,
    lerp_hsla,
};
use crate::widgets::{
    Button, ButtonSize, ButtonVariant, DialogShell, IconButton, IconGlyph,
    MENU_POPUP_DEFAULT_WIDTH, MenuItem, PopupShell, TextLink, UiLabel, UiPalette, VectorIcon,
    menu_popup_height, sync_window_hover_state,
};
use crate::{raw_window_hwnd_usize, sync_fullscreen_toast_hwnd, sync_modal_overlay_hwnds};

pub const MENU_POPUP_WIDTH: f32 = MENU_POPUP_DEFAULT_WIDTH;
pub const MENU_POPUP_HEIGHT: f32 = menu_popup_height(6, 3);

pub const MODAL_CONFIRM_DIALOG_WIDTH: f32 = 420.0;
pub const MODAL_CONFIRM_DIALOG_HEIGHT: f32 = 172.0;
pub const CLOSE_CONFIRM_DIALOG_WIDTH: f32 = MODAL_CONFIRM_DIALOG_WIDTH;
pub const CLOSE_CONFIRM_DIALOG_HEIGHT: f32 = MODAL_CONFIRM_DIALOG_HEIGHT;

pub const TOOLBAR_CONTEXT_MENU_WIDTH: f32 = 220.0;

pub fn toolbar_context_menu_height(has_remove_item: bool, has_hide_when_empty: bool) -> f32 {
    if has_remove_item {
        let items = if has_hide_when_empty { 3 } else { 2 };
        menu_popup_height(items, 1)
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
        ToolbarItem::History => s.toolbar_item_history,
        ToolbarItem::Menu => s.toolbar_item_menu,
        ToolbarItem::Spacer => s.toolbar_item_spacer,
    }
}

pub(crate) fn toolbar_item_icon(item: ToolbarItem) -> IconGlyph {
    match item {
        ToolbarItem::TabStrip => IconGlyph::PanelTop,
        ToolbarItem::Back => IconGlyph::ArrowLeft,
        ToolbarItem::Forward => IconGlyph::ArrowRight,
        ToolbarItem::Reload => IconGlyph::RotateCw,
        ToolbarItem::AddressBar => IconGlyph::Search,
        ToolbarItem::History => IconGlyph::History,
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
    // History rows (or 1 muted "No pages" row) + 1 divider + 1 customize row.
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
    history_hint: Option<SharedString>,
    settings_hint: Option<SharedString>,
    exit_hint: Option<SharedString>,
    customizing_toolbar: bool,
    on_new_window: Rc<dyn Fn(&mut App)>,
    on_toggle_customize_toolbar: Rc<dyn Fn(&mut App)>,
    on_open_history: Rc<dyn Fn(&mut App)>,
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
        history_hint: Option<SharedString>,
        settings_hint: Option<SharedString>,
        exit_hint: Option<SharedString>,
        customizing_toolbar: bool,
        on_new_window: Rc<dyn Fn(&mut App)>,
        on_toggle_customize_toolbar: Rc<dyn Fn(&mut App)>,
        on_open_history: Rc<dyn Fn(&mut App)>,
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
            history_hint,
            settings_hint,
            exit_hint,
            customizing_toolbar,
            on_new_window,
            on_toggle_customize_toolbar,
            on_open_history,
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

    pub fn set_history_hint(&mut self, hint: Option<SharedString>, cx: &mut Context<Self>) {
        self.history_hint = hint;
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
        let on_history = self.on_open_history.clone();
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
        let mut history_item = MenuItem::new("menu-history", strings.menu_history)
            .palette(p)
            .on_click(cx.listener(move |_this, _, window, cx| {
                window.remove_window();
                on_history(cx);
            }));
        if let Some(ref hint) = self.history_hint {
            history_item = history_item.hint(hint.clone());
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
            .item(new_window_item)
            .divider()
            .item(
                MenuItem::new("menu-customize-toolbar", customize_label)
                    .palette(p)
                    .on_click(cx.listener(move |_this, _, window, cx| {
                        window.remove_window();
                        on_customize(cx);
                    })),
            )
            .divider()
            .item(history_item)
            .item(settings_item)
            .item(
                MenuItem::new("menu-about", strings.menu_about)
                    .palette(p)
                    .on_click(cx.listener(move |_this, _, window, cx| {
                        window.remove_window();
                        on_about(cx);
                    })),
            )
            .divider()
            .item(exit_item)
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
            .item(make_item(
                "tab-ctx-new-right",
                strings.tab_menu_new_tab_right,
                None,
                true,
                TabContextAction::NewTabRight,
            ))
            .item(make_item(
                "tab-ctx-reload",
                strings.tab_menu_reload,
                hints.reload,
                flags.can_reload,
                TabContextAction::Reload,
            ))
            .item(make_item(
                "tab-ctx-duplicate",
                strings.tab_menu_duplicate,
                hints.duplicate,
                true,
                TabContextAction::Duplicate,
            ))
            .item(make_item(
                "tab-ctx-copy-url",
                strings.tab_menu_copy_url,
                None,
                flags.can_copy_address,
                TabContextAction::CopyAddress,
            ))
            .divider()
            .item(make_item(
                "tab-ctx-unload",
                strings.tab_menu_unload,
                hints.unload_tab,
                flags.can_unload_tab,
                TabContextAction::UnloadTab,
            ))
            .item(make_item(
                "tab-ctx-unload-others",
                strings.tab_menu_unload_others,
                hints.unload_others,
                flags.can_unload_others,
                TabContextAction::UnloadOtherTabs,
            ))
            .divider()
            .item(make_item(
                "tab-ctx-close",
                strings.tab_menu_close,
                hints.close_tab,
                true,
                TabContextAction::CloseTab,
            ))
            .item(make_item(
                "tab-ctx-close-others",
                strings.tab_menu_close_others,
                hints.close_others,
                flags.can_close_others,
                TabContextAction::CloseOtherTabs,
            ))
            .item(make_item(
                "tab-ctx-close-right",
                strings.tab_menu_close_right,
                hints.close_right,
                flags.can_close_right,
                TabContextAction::CloseTabsToRight,
            ))
            .divider()
            .item(make_item(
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
    pub icon: Option<IconGlyph>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavHistoryMenuAction {
    GoToDelta(isize),
    CustomizeToolbar,
}

pub struct NavHistoryMenuView {
    focus_handle: FocusHandle,
    palette: UiPalette,
    language: Language,
    direction: NavHistoryDirection,
    entries: Vec<NavHistoryMenuEntry>,
    on_action: Rc<dyn Fn(NavHistoryMenuAction, &mut App)>,
}

impl NavHistoryMenuView {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        palette: UiPalette,
        language: Language,
        direction: NavHistoryDirection,
        entries: Vec<NavHistoryMenuEntry>,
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
            let empty_id =
                gpui::ElementId::Name(SharedString::from(format!("nav-hist-empty-{dir_tag}")));
            shell = shell.item(
                MenuItem::new(empty_id, strings.nav_menu_empty)
                    .palette(p)
                    .disabled(true),
            );
        } else {
            for (idx, entry) in self
                .entries
                .iter()
                .take(NAV_HISTORY_MENU_MAX_ITEMS)
                .enumerate()
            {
                let delta = entry.delta;
                let title = entry.title.clone();
                let favicon = entry.favicon.clone();
                let cb = self.on_action.clone();
                let id =
                    gpui::ElementId::Name(SharedString::from(format!("nav-hist-{dir_tag}-{idx}")));
                let on_click = cx.listener(move |_this, _, window, cx| {
                    window.remove_window();
                    cb(NavHistoryMenuAction::GoToDelta(delta), cx);
                });
                let mut item = MenuItem::new(id, title).palette(p).on_click(on_click);
                if let Some(fav) = favicon {
                    item = item.image(fav);
                } else {
                    item = item.icon(entry.icon.unwrap_or(IconGlyph::Globe));
                }
                shell = shell.item(item);
            }
        }

        let customize_cb = self.on_action.clone();
        let customize_id =
            gpui::ElementId::Name(SharedString::from(format!("nav-hist-customize-{dir_tag}")));
        let on_customize = cx.listener(move |_this, _, window, cx| {
            window.remove_window();
            customize_cb(NavHistoryMenuAction::CustomizeToolbar, cx);
        });

        shell.divider().item(
            MenuItem::new(customize_id, strings.menu_customize_toolbar)
                .palette(p)
                .on_click(on_customize),
        )
    }
}

pub struct ToolbarContextMenuView {
    focus_handle: FocusHandle,
    palette: UiPalette,
    language: Language,
    customizing_toolbar: bool,
    on_toggle_customize: Rc<dyn Fn(&mut App)>,
    on_remove_item: Option<Rc<dyn Fn(&mut App)>>,
    hide_when_empty: Option<(bool, Rc<dyn Fn(&mut App)>)>,
}

impl ToolbarContextMenuView {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        palette: UiPalette,
        language: Language,
        customizing_toolbar: bool,
        on_toggle_customize: Rc<dyn Fn(&mut App)>,
        on_remove_item: Option<Rc<dyn Fn(&mut App)>>,
        hide_when_empty: Option<(bool, Rc<dyn Fn(&mut App)>)>,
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
            hide_when_empty,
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

    pub fn set_customizing_toolbar(&mut self, customizing_toolbar: bool, cx: &mut Context<Self>) {
        self.customizing_toolbar = customizing_toolbar;
        if !customizing_toolbar {
            self.on_remove_item = None;
            self.hide_when_empty = None;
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
            shell = shell.item(
                MenuItem::new("toolbar-menu-remove-item", strings.menu_remove_toolbar_item)
                    .palette(p)
                    .on_click(cx.listener(move |_this, _, window, cx| {
                        window.remove_window();
                        on_remove(cx);
                    })),
            );
            if let Some((checked, on_toggle_hide)) = self.hide_when_empty.clone() {
                shell = shell.item(
                    MenuItem::new(
                        "toolbar-menu-hide-when-empty",
                        strings.nav_menu_hide_when_empty,
                    )
                    .palette(p)
                    .checked(checked)
                    .on_click(cx.listener(move |_this, _, window, cx| {
                        window.remove_window();
                        on_toggle_hide(cx);
                    })),
                );
            }
            shell = shell.divider();
        }

        shell.item(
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

    pub fn set_available_items(
        &mut self,
        available_items: Vec<ToolbarItem>,
        cx: &mut Context<Self>,
    ) {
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
            let on_mouse_down =
                cx.listener(move |_this, _event: &gpui::MouseDownEvent, _window, cx| {
                    on_drag(item, cx);
                    cx.stop_propagation();
                });
            grid = grid.child(InteractiveMotion::new(tile_id.clone(), move |frame| {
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
            }));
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
        ToolbarItem::Back
        | ToolbarItem::Forward
        | ToolbarItem::Reload
        | ToolbarItem::History
        | ToolbarItem::Menu => (34.0, 30.0),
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
            | ToolbarItem::History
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

#[derive(Clone)]
pub struct ModalConfirmActionSpec {
    pub id: &'static str,
    pub label: SharedString,
    pub variant: ButtonVariant,
    pub on_confirm: Rc<dyn Fn(&mut App)>,
}

#[derive(Clone)]
pub struct ModalConfirmSpec {
    pub dialog_id: &'static str,
    pub title: SharedString,
    pub message: SharedString,
    pub cancel_id: &'static str,
    pub cancel_label: SharedString,
    pub on_cancel: Rc<dyn Fn(&mut App)>,
    pub actions: Vec<ModalConfirmActionSpec>,
    /// Index across `[Cancel (0), actions[0] (1), actions[1] (2), ...]`.
    pub initial_focus: usize,
}

impl ModalConfirmSpec {
    pub fn close_multiple_windows(
        language: Language,
        on_close_window: Rc<dyn Fn(&mut App)>,
        on_exit_browser: Rc<dyn Fn(&mut App)>,
        on_cancel: Rc<dyn Fn(&mut App)>,
    ) -> Self {
        let strings = language.strings();
        Self {
            dialog_id: "close-confirm-dialog",
            title: SharedString::from(strings.close_confirm_title),
            message: SharedString::from(strings.close_confirm_message),
            cancel_id: "close-confirm-cancel",
            cancel_label: SharedString::from(strings.close_confirm_cancel),
            on_cancel,
            actions: vec![
                ModalConfirmActionSpec {
                    id: "close-confirm-window",
                    label: SharedString::from(strings.close_confirm_close_window),
                    variant: ButtonVariant::Secondary,
                    on_confirm: on_close_window,
                },
                ModalConfirmActionSpec {
                    id: "close-confirm-exit",
                    label: SharedString::from(strings.close_confirm_exit_browser),
                    variant: ButtonVariant::Danger,
                    on_confirm: on_exit_browser,
                },
            ],
            initial_focus: 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModalConfirmKeyOutcome {
    Focus(usize),
    Trigger(usize),
    Cancel,
}

pub fn resolve_modal_confirm_key(
    current: usize,
    button_count: usize,
    key: &str,
    shift: bool,
    ctrl_or_alt_or_platform: bool,
) -> Option<ModalConfirmKeyOutcome> {
    if ctrl_or_alt_or_platform || button_count == 0 {
        return None;
    }
    let cur = current % button_count;
    let next = (cur + 1) % button_count;
    let prev = (cur + button_count - 1) % button_count;
    let canonical = map_key_to_us_qwerty(key).unwrap_or_else(|| key.to_ascii_lowercase());
    match canonical.as_str() {
        "escape" => Some(ModalConfirmKeyOutcome::Cancel),
        "tab" => Some(ModalConfirmKeyOutcome::Focus(if shift {
            prev
        } else {
            next
        })),
        "right" if !shift => Some(ModalConfirmKeyOutcome::Focus(next)),
        "left" if !shift => Some(ModalConfirmKeyOutcome::Focus(prev)),
        "enter" | "space" | " " if !shift => Some(ModalConfirmKeyOutcome::Trigger(cur)),
        _ => None,
    }
}

/// Reusable entrance/exit coordinator for owned modal `WindowKind::PopUp` views (`DialogShell` +
/// per-pixel rounded backdrop dimming scrim). Synchronizes card opacity, off-borrow `HWND`
/// vertical glide, scrim `SourceConstantAlpha`, single-dispatch action locking, and final window
/// teardown across all modal dialogs.
pub struct ModalOverlayDriver {
    motion: ModalMotionState,
    popup_hwnd_raw: usize,
    scrim_hwnd_raw: usize,
    host_attached: bool,
    target_x_px: i32,
    target_y_px: i32,
    scale_factor: f32,
    background_test: bool,
    action_dispatched: bool,
    last_synced: Option<(i32, u8)>,
    on_exit_complete: Option<Rc<dyn Fn(&mut App)>>,
}

impl ModalOverlayDriver {
    pub fn new(window: &Window, reduce_motion: bool) -> Self {
        let scale_factor = window.scale_factor();
        Self {
            motion: ModalMotionState::new(Instant::now(), reduce_motion),
            popup_hwnd_raw: raw_window_hwnd_usize(window),
            scrim_hwnd_raw: 0,
            host_attached: false,
            target_x_px: 0,
            target_y_px: 0,
            scale_factor: if scale_factor.is_finite() && scale_factor > 0.01 {
                scale_factor
            } else {
                1.0
            },
            background_test: false,
            action_dispatched: false,
            last_synced: None,
            on_exit_complete: None,
        }
    }

    pub fn initial_y_offset_px(reduce_motion: bool) -> f32 {
        if reduce_motion {
            0.0
        } else {
            MODAL_SLIDE_OFFSET_PX
        }
    }

    pub fn attach_host(
        &mut self,
        popup_hwnd_raw: usize,
        scrim_hwnd_raw: usize,
        target_x_px: i32,
        target_y_px: i32,
        scale_factor: f32,
        background_test: bool,
        reduce_motion: bool,
    ) {
        if popup_hwnd_raw != 0 {
            self.popup_hwnd_raw = popup_hwnd_raw;
        }
        self.scrim_hwnd_raw = scrim_hwnd_raw;
        self.target_x_px = target_x_px;
        self.target_y_px = target_y_px;
        if scale_factor.is_finite() && scale_factor > 0.01 {
            self.scale_factor = scale_factor;
        }
        self.background_test = background_test;
        self.host_attached = true;
        self.last_synced = None;
        self.motion.restart_entrance(Instant::now(), reduce_motion);
    }

    pub fn can_accept_input(&self) -> bool {
        !self.action_dispatched && !self.motion.is_closing()
    }

    pub fn try_dispatch_action(&mut self) -> bool {
        if !self.can_accept_input() {
            return false;
        }
        self.action_dispatched = true;
        true
    }

    pub fn disarm_exit_callback(&mut self) {
        self.on_exit_complete = None;
    }

    pub fn begin_exit<V: 'static>(
        &mut self,
        scrim_hwnd_raw: usize,
        on_exit_complete: Rc<dyn Fn(&mut App)>,
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> (bool, usize) {
        self.action_dispatched = true;
        if scrim_hwnd_raw != 0 {
            self.scrim_hwnd_raw = scrim_hwnd_raw;
        }
        if self.popup_hwnd_raw == 0 {
            self.popup_hwnd_raw = raw_window_hwnd_usize(window);
        }
        let reduce_motion = cx.reduce_motion();
        let _ = self.motion.begin_close(Instant::now(), reduce_motion);
        let frame = self.motion.step(Instant::now(), reduce_motion);
        if frame.should_close {
            self.on_exit_complete = None;
            return (false, self.popup_hwnd_raw);
        }
        self.on_exit_complete = Some(on_exit_complete);
        self.last_synced = None;
        window.refresh();
        cx.notify();
        (true, self.popup_hwnd_raw)
    }

    pub fn step_in_render<V: 'static>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> ModalMotionFrame {
        let frame = self.motion.step(Instant::now(), cx.reduce_motion());
        if frame.should_close {
            let cb = self.on_exit_complete.take();
            window.remove_window();
            if let Some(cb) = cb {
                cb(cx);
            }
            return frame;
        }

        if self.host_attached {
            let y_px = self.target_y_px + (frame.y_offset_px * self.scale_factor).round() as i32;
            let scrim_factor = (frame.phase * 255.0).round().clamp(0.0, 255.0) as u8;
            let key = (y_px, scrim_factor);
            if self.last_synced != Some(key) {
                self.last_synced = Some(key);
                let popup_hwnd = self.popup_hwnd_raw;
                let scrim_hwnd = self.scrim_hwnd_raw;
                let x_px = self.target_x_px;
                let bg_test = self.background_test;
                cx.foreground_executor()
                    .spawn(async move {
                        sync_modal_overlay_hwnds(
                            popup_hwnd,
                            scrim_hwnd,
                            x_px,
                            y_px,
                            scrim_factor,
                            bg_test,
                        );
                    })
                    .detach();
            }
        }

        if frame.animating {
            window.request_animation_frame();
        }
        frame
    }
}

pub struct ModalConfirmDialogView {
    focus_handle: FocusHandle,
    palette: UiPalette,
    spec: ModalConfirmSpec,
    focused_button: usize,
    overlay: ModalOverlayDriver,
}

pub type CloseConfirmDialogView = ModalConfirmDialogView;

impl ModalConfirmDialogView {
    pub fn new(
        palette: UiPalette,
        spec: ModalConfirmSpec,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        let total = 1 + spec.actions.len();
        let focused_button = spec.initial_focus.min(total.saturating_sub(1));
        let overlay = ModalOverlayDriver::new(window, cx.reduce_motion());
        Self {
            focus_handle,
            palette,
            spec,
            focused_button,
            overlay,
        }
    }

    pub fn focus_dialog(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.overlay.can_accept_input() {
            self.focus_handle.focus(window, cx);
        }
    }

    pub fn attach_host_overlay(
        &mut self,
        popup_hwnd_raw: usize,
        scrim_hwnd_raw: usize,
        target_x_px: i32,
        target_y_px: i32,
        scale_factor: f32,
        background_test: bool,
        cx: &mut Context<Self>,
    ) {
        self.overlay.attach_host(
            popup_hwnd_raw,
            scrim_hwnd_raw,
            target_x_px,
            target_y_px,
            scale_factor,
            background_test,
            cx.reduce_motion(),
        );
    }

    pub fn begin_exit_animation(
        &mut self,
        scrim_hwnd_raw: usize,
        on_exit_complete: Rc<dyn Fn(&mut App)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (bool, usize) {
        self.overlay
            .begin_exit(scrim_hwnd_raw, on_exit_complete, window, cx)
    }

    pub fn disarm_exit_callback(&mut self) {
        self.overlay.disarm_exit_callback();
    }
}

impl Render for ModalConfirmDialogView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.overlay.step_in_render(window, cx);
        let closing = !self.overlay.can_accept_input();
        let p = self.palette;
        let total_buttons = 1 + self.spec.actions.len();
        let focused_btn = self.focused_button.min(total_buttons.saturating_sub(1));
        let on_cancel = self.spec.on_cancel.clone();
        let on_cancel_key = on_cancel.clone();
        let key_actions: Vec<Rc<dyn Fn(&mut App)>> = self
            .spec
            .actions
            .iter()
            .map(|a| a.on_confirm.clone())
            .collect();

        let cancel_btn = Button::new(self.spec.cancel_id, self.spec.cancel_label.clone())
            .palette(p)
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Md)
            .focused(focused_btn == 0)
            .on_click(cx.listener(move |this, _, _window, cx| {
                if this.overlay.try_dispatch_action() {
                    on_cancel(cx);
                }
            }));

        let weak_entity = cx.entity().downgrade();
        let mut shell = DialogShell::new(
            self.spec.dialog_id,
            self.focus_handle.clone(),
            self.spec.title.clone(),
        )
        .description(self.spec.message.clone())
        .palette(p)
        .phase(frame.phase)
        .closing(closing)
        .on_key_down(move |event: &KeyDownEvent, _window, cx| {
            let ks = &event.keystroke;
            let has_mods = ks.modifiers.control || ks.modifiers.platform || ks.modifiers.alt;
            let current = weak_entity
                .read_with(cx, |this, _| this.focused_button)
                .unwrap_or(0);
            let Some(outcome) = resolve_modal_confirm_key(
                current,
                total_buttons,
                &ks.key,
                ks.modifiers.shift,
                has_mods,
            ) else {
                return;
            };
            cx.stop_propagation();
            match outcome {
                ModalConfirmKeyOutcome::Focus(next) => {
                    let _ = weak_entity.update(cx, |this, cx| {
                        if this.overlay.can_accept_input() {
                            this.focused_button = next;
                            cx.notify();
                        }
                    });
                }
                ModalConfirmKeyOutcome::Cancel => {
                    let allowed = weak_entity
                        .update(cx, |this, _| this.overlay.try_dispatch_action())
                        .unwrap_or(false);
                    if allowed {
                        on_cancel_key(cx);
                    }
                }
                ModalConfirmKeyOutcome::Trigger(target) => {
                    let allowed = weak_entity
                        .update(cx, |this, _| this.overlay.try_dispatch_action())
                        .unwrap_or(false);
                    if allowed {
                        if target == 0 {
                            on_cancel_key(cx);
                        } else if let Some(cb) = key_actions.get(target - 1) {
                            cb(cx);
                        }
                    }
                }
            }
        })
        .footer_action(cancel_btn);

        for (idx, action) in self.spec.actions.iter().enumerate() {
            let slot = idx + 1;
            let cb = action.on_confirm.clone();
            let btn = Button::new(action.id, action.label.clone())
                .palette(p)
                .variant(action.variant)
                .size(ButtonSize::Md)
                .focused(focused_btn == slot)
                .on_click(cx.listener(move |this, _, _window, cx| {
                    if this.overlay.try_dispatch_action() {
                        cb(cx);
                    }
                }));
            shell = shell.footer_action(btn);
        }

        shell
    }
}

#[cfg(test)]
mod tests {
    use super::{MENU_POPUP_HEIGHT, ModalConfirmKeyOutcome, resolve_modal_confirm_key};
    use crate::widgets::menu_popup_height;

    #[test]
    fn main_menu_popup_height_accounts_for_six_items_and_three_dividers() {
        assert_eq!(MENU_POPUP_HEIGHT, menu_popup_height(6, 3));
    }

    #[test]
    fn modal_confirm_keyboard_navigation_cycles_for_two_and_three_button_dialogs() {
        // 3-button dialog: 0 = Cancel, 1 = Primary/Secondary, 2 = Danger
        assert_eq!(
            resolve_modal_confirm_key(1, 3, "tab", false, false),
            Some(ModalConfirmKeyOutcome::Focus(2))
        );
        assert_eq!(
            resolve_modal_confirm_key(2, 3, "right", false, false),
            Some(ModalConfirmKeyOutcome::Focus(0))
        );
        assert_eq!(
            resolve_modal_confirm_key(0, 3, "tab", true, false),
            Some(ModalConfirmKeyOutcome::Focus(2))
        );
        assert_eq!(
            resolve_modal_confirm_key(0, 3, "left", false, false),
            Some(ModalConfirmKeyOutcome::Focus(2))
        );
        assert_eq!(
            resolve_modal_confirm_key(1, 3, "enter", false, false),
            Some(ModalConfirmKeyOutcome::Trigger(1))
        );

        // 2-button confirmation dialog (Cancel + Danger):
        assert_eq!(
            resolve_modal_confirm_key(1, 2, "tab", false, false),
            Some(ModalConfirmKeyOutcome::Focus(0))
        );
        assert_eq!(
            resolve_modal_confirm_key(0, 2, "left", false, false),
            Some(ModalConfirmKeyOutcome::Focus(1))
        );
        assert_eq!(
            resolve_modal_confirm_key(1, 2, "space", false, false),
            Some(ModalConfirmKeyOutcome::Trigger(1))
        );
        assert_eq!(
            resolve_modal_confirm_key(1, 2, "escape", false, false),
            Some(ModalConfirmKeyOutcome::Cancel)
        );
    }
}
