use gpui::{
    App, Context, FocusHandle, IntoElement, KeyDownEvent, MouseButton, Render, RenderImage,
    SharedString, Task, TextRun, Window, div, img, prelude::*, px,
};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use vetra_core::{
    BrowserState, Language, ShortcutAction, ShortcutBindings, TabId, TabLifecycle, format_shortcut,
    map_key_to_us_qwerty,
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
pub const MENU_POPUP_HEIGHT: f32 = menu_popup_height(3, 1);

pub const TOOLBAR_CONTEXT_MENU_WIDTH: f32 = 220.0;
pub const TOOLBAR_CONTEXT_MENU_HEIGHT: f32 = menu_popup_height(1, 0);

pub const CUSTOMIZE_TOOLBAR_BAR_HEIGHT: f32 = 38.0;
const CUSTOMIZE_TOOLBAR_BAR_TEXT_SIZE_PX: f32 = 12.0;
// Outer padding (12 + 8) + outer borders (2) + hint-to-buttons gap (10)
// + button gap (6) + two ButtonSize::Sm horizontal padding/borders (22 * 2)
// + 4px rounding slack.
const CUSTOMIZE_TOOLBAR_BAR_CHROME_BUDGET_PX: f32 = 86.0;
const CUSTOMIZE_TOOLBAR_BAR_MIN_WIDTH_PX: f32 = 220.0;
const CUSTOMIZE_TOOLBAR_BAR_MAX_WIDTH_PX: f32 = 640.0;

pub fn measure_customize_toolbar_bar_width(language: Language, window: &Window) -> f32 {
    let strings = language.strings();
    let text_style = window.text_style();
    let mut text_width_px = 0.0_f32;
    for segment in [
        strings.toolbar_customize_hint,
        strings.toolbar_customize_reset,
        strings.toolbar_customize_done,
    ] {
        let text: SharedString = segment.into();
        let run = TextRun {
            len: text.len(),
            font: text_style.font(),
            color: text_style.color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window.text_system().shape_line(
            text,
            px(CUSTOMIZE_TOOLBAR_BAR_TEXT_SIZE_PX),
            &[run],
            None,
        );
        text_width_px += f32::from(line.width).ceil();
    }
    (text_width_px + CUSTOMIZE_TOOLBAR_BAR_CHROME_BUDGET_PX)
        .clamp(CUSTOMIZE_TOOLBAR_BAR_MIN_WIDTH_PX, CUSTOMIZE_TOOLBAR_BAR_MAX_WIDTH_PX)
}

pub const TAB_CONTEXT_MENU_WIDTH: f32 = 260.0;
pub const TAB_CONTEXT_MENU_HEIGHT: f32 = menu_popup_height(9, 2);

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
    settings_hint: Option<SharedString>,
    customizing_toolbar: bool,
    on_toggle_customize_toolbar: Rc<dyn Fn(&mut App)>,
    on_open_settings: Rc<dyn Fn(&mut App)>,
    on_open_about: Rc<dyn Fn(&mut App)>,
}

impl MenuPopupView {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        palette: UiPalette,
        language: Language,
        settings_hint: Option<SharedString>,
        customizing_toolbar: bool,
        on_toggle_customize_toolbar: Rc<dyn Fn(&mut App)>,
        on_open_settings: Rc<dyn Fn(&mut App)>,
        on_open_about: Rc<dyn Fn(&mut App)>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();

        Self {
            focus_handle,
            palette,
            language,
            settings_hint,
            customizing_toolbar,
            on_toggle_customize_toolbar,
            on_open_settings,
            on_open_about,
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

    pub fn set_settings_hint(&mut self, hint: Option<SharedString>, cx: &mut Context<Self>) {
        self.settings_hint = hint;
        cx.notify();
    }

    pub fn set_customizing_toolbar(&mut self, active: bool, cx: &mut Context<Self>) {
        self.customizing_toolbar = active;
        cx.notify();
    }
}

impl Render for MenuPopupView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let strings = self.language.strings();
        let on_customize = self.on_toggle_customize_toolbar.clone();
        let on_settings = self.on_open_settings.clone();
        let on_about = self.on_open_about.clone();
        let customize_label = if self.customizing_toolbar {
            strings.menu_done_customizing
        } else {
            strings.menu_customize_toolbar
        };
        let mut settings_item = MenuItem::new("menu-settings", strings.menu_settings)
            .palette(p)
            .on_click(cx.listener(move |_this, _, window, cx| {
                window.remove_window();
                on_settings(cx);
            }));
        if let Some(ref hint) = self.settings_hint {
            settings_item = settings_item.hint(hint.clone());
        }

        PopupShell::new(self.focus_handle.clone())
            .palette(p)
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
    on_action: Rc<dyn Fn(TabContextAction, &mut App)>,
}

impl TabContextMenuView {
    pub fn new(
        palette: UiPalette,
        language: Language,
        flags: TabContextMenuFlags,
        hints: TabContextMenuHints,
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
}

impl ToolbarContextMenuView {
    pub fn new(
        palette: UiPalette,
        language: Language,
        customizing_toolbar: bool,
        on_toggle_customize: Rc<dyn Fn(&mut App)>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            palette,
            language,
            customizing_toolbar,
            on_toggle_customize,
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

        PopupShell::new(self.focus_handle.clone())
            .palette(p)
            .child(
                MenuItem::new("toolbar-menu-customize", toggle_label)
                    .palette(p)
                    .on_click(cx.listener(move |_this, _, window, cx| {
                        window.remove_window();
                        on_toggle(cx);
                    })),
            )
    }
}

/// Compact floating pill (`WindowKind::PopUp`) with the reorder hint plus `Reset` and `Done`
/// buttons shown while toolbar customization mode is active, so entering/exiting customization
/// never shifts the page.
pub struct CustomizeToolbarBarView {
    focus_handle: FocusHandle,
    palette: UiPalette,
    language: Language,
    is_default_order: bool,
    on_reset: Rc<dyn Fn(&mut App)>,
    on_done: Rc<dyn Fn(&mut App)>,
}

impl CustomizeToolbarBarView {
    pub fn new(
        palette: UiPalette,
        language: Language,
        is_default_order: bool,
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
            on_reset,
            on_done,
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
        let width_px = measure_customize_toolbar_bar_width(language, window);
        cx.notify();
        width_px
    }

    pub fn set_is_default_order(&mut self, is_default_order: bool, cx: &mut Context<Self>) {
        if self.is_default_order == is_default_order {
            return;
        }
        self.is_default_order = is_default_order;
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
            .border_color(p.popup_border)
            .bg(p.popup_bg)
            .pl(px(12.0))
            .pr(px(8.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(CUSTOMIZE_TOOLBAR_BAR_TEXT_SIZE_PX))
                    .text_color(p.text_muted)
                    .whitespace_nowrap()
                    .child(UiLabel::new(strings.toolbar_customize_hint)),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(reset_btn)
                    .child(done_btn),
            )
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
