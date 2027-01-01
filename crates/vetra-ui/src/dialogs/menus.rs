use gpui::{
    App, Context, FocusHandle, IntoElement, Render, RenderImage, SharedString, TextRun, Window,
    div, prelude::*, px,
};
use std::rc::Rc;
use std::sync::Arc;
use vetra_core::{
    BrowserState, Language, ShortcutAction, ShortcutBindings, TabId, TabLifecycle,
    can_step_page_zoom_in, can_step_page_zoom_out, format_zoom_percent,
};

use super::popup_motion::{PopupAppCallback, PopupWindowMotion};
use crate::motion::{InteractiveMotion, apply_press_tint, effects_fast_spring, lerp_optional_hsla};
use crate::widgets::{
    IconButton, IconGlyph, MENU_DIVIDER_HEIGHT_PX, MENU_DIVIDER_MARGIN_Y_PX, MENU_ITEM_GAP_PX,
    MENU_ITEM_HEIGHT_PX, MENU_ITEM_HORIZONTAL_PADDING_PX, MENU_ITEM_ICON_SIZE_PX,
    MENU_ITEM_LEADING_SLOT_PX, MENU_POPUP_BORDER_PX, MENU_POPUP_DEFAULT_MAX_WIDTH,
    MENU_POPUP_PADDING_PX, MenuItem, MenuItemSubtitle, MenuRowMeasure, PopupShell, UiLabel,
    UiPalette, VectorIcon, measure_menu_popup_width, measure_menu_popup_width_with_submenus,
    measure_menu_rows_width, menu_popup_height, menu_popup_height_with_two_line,
    sync_window_hover_state,
};

pub const MENU_POPUP_HEIGHT: f32 = menu_popup_height(14, 4);
pub const MENU_POPUP_SLIDE_OFFSET_PX: f32 = 8.0;

#[must_use]
pub const fn main_menu_popup_height(show_bookmarks_bar_toggle: bool) -> f32 {
    if show_bookmarks_bar_toggle {
        menu_popup_height(15, 4)
    } else {
        MENU_POPUP_HEIGHT
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MainMenuActionRow {
    NewWindow,
    NewAnonymousWindow,
    OpenFile,
    FindInPage,
    CustomizeToolbar,
    Bookmarks,
    History,
    Downloads,
    Settings,
    About,
    CloseWindow,
    Restart,
    Exit,
}

impl MainMenuActionRow {
    #[cfg(test)]
    pub const ALL: [Self; 13] = [
        Self::NewWindow,
        Self::NewAnonymousWindow,
        Self::OpenFile,
        Self::FindInPage,
        Self::CustomizeToolbar,
        Self::Bookmarks,
        Self::History,
        Self::Downloads,
        Self::Settings,
        Self::About,
        Self::CloseWindow,
        Self::Restart,
        Self::Exit,
    ];

    pub const fn icon(self, customizing_toolbar: bool) -> IconGlyph {
        match self {
            Self::NewWindow => IconGlyph::AppWindow,
            Self::NewAnonymousWindow => IconGlyph::HatGlasses,
            Self::OpenFile => IconGlyph::FolderOpen,
            Self::FindInPage => IconGlyph::Search,
            Self::CustomizeToolbar => {
                if customizing_toolbar {
                    IconGlyph::Check
                } else {
                    IconGlyph::SlidersHorizontal
                }
            }
            Self::Bookmarks => IconGlyph::Bookmark,
            Self::History => IconGlyph::History,
            Self::Downloads => IconGlyph::Download,
            Self::Settings => IconGlyph::Settings,
            Self::About => IconGlyph::Info,
            Self::CloseWindow => IconGlyph::Close,
            Self::Restart => IconGlyph::RotateCw,
            Self::Exit => IconGlyph::LogOut,
        }
    }
}

pub(crate) const MAIN_MENU_HAS_LEADING_ICONS: bool = true;

pub(crate) const fn main_menu_zoom_icon() -> IconGlyph {
    IconGlyph::ZoomIn
}

pub(crate) fn build_main_menu_item(
    row: MainMenuActionRow,
    id: &'static str,
    label: &'static str,
    hint: Option<&SharedString>,
    customizing_toolbar: bool,
    palette: &UiPalette,
) -> MenuItem {
    let mut item = MenuItem::new(id, label)
        .palette(*palette)
        .icon(row.icon(customizing_toolbar));
    if let Some(h) = hint {
        item = item.hint(h.clone());
    }
    item
}

pub(crate) fn compute_main_menu_zoom_row_width(zoom_label_w: f32) -> f32 {
    // Zoom controls width: 22px minus + 4px + 50px pill + 4px + 22px plus = 102px,
    // + 18px gap + leading icon slot (14px + 8px) + 2*(border+pad+10).
    let leading_px = MENU_ITEM_LEADING_SLOT_PX + MENU_ITEM_GAP_PX;
    (leading_px
        + zoom_label_w
        + 18.0
        + 102.0
        + 2.0 * (MENU_POPUP_BORDER_PX + MENU_POPUP_PADDING_PX + MENU_ITEM_HORIZONTAL_PADDING_PX))
        .ceil()
        .min(MENU_POPUP_DEFAULT_MAX_WIDTH)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuZoomState {
    pub zoom_percent: u16,
    pub default_zoom_percent: u16,
    pub can_zoom: bool,
    pub can_reset: bool,
}

impl Default for MenuZoomState {
    fn default() -> Self {
        Self {
            zoom_percent: 100,
            default_zoom_percent: 100,
            can_zoom: false,
            can_reset: false,
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "menu view and placement helpers receive flat items, geometry, and callbacks"
)]
pub fn measure_main_menu_width(
    language: Language,
    customizing_toolbar: bool,
    show_bookmarks_bar_toggle: bool,
    new_window_hint: Option<&str>,
    new_anonymous_window_hint: Option<&str>,
    open_file_hint: Option<&str>,
    find_in_page_hint: Option<&str>,
    close_window_hint: Option<&str>,
    bookmarks_hint: Option<&str>,
    bookmarks_bar_hint: Option<&str>,
    history_hint: Option<&str>,
    downloads_hint: Option<&str>,
    settings_hint: Option<&str>,
    restart_hint: Option<&str>,
    exit_hint: Option<&str>,
    window: &Window,
) -> f32 {
    let strings = language.strings();
    let customize_label = if customizing_toolbar {
        strings.menu_done_customizing
    } else {
        strings.menu_customize_toolbar
    };
    let mut rows = vec![
        (strings.menu_new_window, new_window_hint),
        (strings.menu_new_anonymous_window, new_anonymous_window_hint),
        (strings.menu_open_file, open_file_hint),
        (strings.menu_find_in_page, find_in_page_hint),
        (customize_label, None),
        (strings.menu_bookmarks, bookmarks_hint),
        (strings.menu_history, history_hint),
        (strings.menu_downloads, downloads_hint),
        (strings.menu_settings, settings_hint),
        (strings.menu_about, None),
        (strings.menu_close_window, close_window_hint),
        (strings.menu_restart, restart_hint),
        (strings.menu_exit, exit_hint),
    ];
    if show_bookmarks_bar_toggle {
        rows.push((strings.menu_bookmarks_bar, bookmarks_bar_hint));
    }
    let base_w = measure_menu_popup_width(
        &rows,
        MAIN_MENU_HAS_LEADING_ICONS,
        MENU_POPUP_DEFAULT_MAX_WIDTH,
        window,
    );
    let text_style = window.text_style();
    let zoom_label: SharedString = strings.menu_zoom.into();
    let zoom_run = TextRun {
        len: zoom_label.len(),
        font: text_style.font(),
        color: text_style.color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let zoom_label_w = f32::from(
        window
            .text_system()
            .shape_line(zoom_label, px(13.0), &[zoom_run], None)
            .width,
    )
    .ceil();
    let zoom_row_w = compute_main_menu_zoom_row_width(zoom_label_w);
    base_w.max(zoom_row_w)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarContextMenuKind {
    Default,
    ReloadIgnoreCache,
    Panel {
        has_move_to_other_edge: bool,
        is_vertical: bool,
    },
}

pub fn toolbar_context_menu_height(kind: ToolbarContextMenuKind) -> f32 {
    match kind {
        ToolbarContextMenuKind::Panel {
            has_move_to_other_edge,
            is_vertical,
        } => {
            let rows = 4 + usize::from(has_move_to_other_edge) + usize::from(is_vertical);
            menu_popup_height(rows, 2)
        }
        ToolbarContextMenuKind::ReloadIgnoreCache => menu_popup_height(2, 1),
        ToolbarContextMenuKind::Default => menu_popup_height(1, 0),
    }
}

pub fn measure_toolbar_context_menu_width(
    language: Language,
    customizing_toolbar: bool,
    has_reload_ignore_cache: bool,
    reload_ignore_cache_hint: Option<&str>,
    panel_other_edge_label: Option<&'static str>,
    has_panel_actions: bool,
    window: &Window,
) -> f32 {
    let strings = language.strings();
    let toggle_label = if customizing_toolbar {
        strings.menu_done_customizing
    } else {
        strings.menu_customize_toolbar
    };
    let mut rows = Vec::with_capacity(7);
    if has_panel_actions {
        rows.push((strings.toolbar_panel_auto_hide, None));
        rows.push((strings.toolbar_panel_full_height, None));
        rows.push((strings.toolbar_panel_move_up, None));
        rows.push((strings.toolbar_panel_move_down, None));
        if let Some(edge_label) = panel_other_edge_label {
            rows.push((edge_label, None));
        }
    } else if has_reload_ignore_cache {
        rows.push((
            strings.toolbar_menu_reload_ignore_cache,
            reload_ignore_cache_hint,
        ));
    }
    rows.push((toggle_label, None));
    measure_menu_popup_width(
        &rows,
        has_panel_actions,
        MENU_POPUP_DEFAULT_MAX_WIDTH,
        window,
    )
}

#[cfg(test)]
pub const TAB_CONTEXT_MENU_WIDTH: f32 = 308.0;

pub const fn tab_context_menu_height(show_mute_tab: bool) -> f32 {
    if show_mute_tab {
        menu_popup_height(16, 4)
    } else {
        menu_popup_height(15, 4)
    }
}

/// Logical Y offset (from the top of the tab context menu popup) of the "Move" row.
pub const fn tab_context_menu_move_row_top_y(show_mute_tab: bool) -> f32 {
    let rows_above = if show_mute_tab { 4 } else { 3 };
    MENU_POPUP_BORDER_PX
        + MENU_POPUP_PADDING_PX
        + vetra_core::num::i32_to_f32(rows_above) * MENU_ITEM_HEIGHT_PX
}

pub fn measure_tab_context_menu_width(
    language: Language,
    flags: TabContextMenuFlags,
    hints: &TabContextMenuHints,
    customizing_toolbar: bool,
    window: &Window,
) -> f32 {
    let strings = language.strings();
    let customize_label = if customizing_toolbar {
        strings.menu_done_customizing
    } else {
        strings.menu_customize_toolbar
    };
    let mut rows = Vec::with_capacity(15);
    if flags.show_mute_tab {
        rows.push((strings.tab_menu_mute, hints.mute_tab.as_deref()));
    }
    rows.extend_from_slice(&[
        (strings.tab_menu_reload, hints.reload.as_deref()),
        (strings.tab_menu_duplicate, hints.duplicate.as_deref()),
        (strings.tab_menu_copy_url, hints.copy_address.as_deref()),
        (strings.tab_menu_move, None),
        (strings.tab_menu_unload, hints.unload_tab.as_deref()),
        (
            strings.tab_menu_unload_others,
            hints.unload_others.as_deref(),
        ),
        (
            if flags.is_vertical_tabs {
                strings.tab_menu_new_tab_above
            } else {
                strings.tab_menu_new_tab_left
            },
            hints.new_tab_left.as_deref(),
        ),
        (
            if flags.is_vertical_tabs {
                strings.tab_menu_new_tab_below
            } else {
                strings.tab_menu_new_tab_right
            },
            hints.new_tab_right.as_deref(),
        ),
        (strings.menu_new_window, hints.new_window.as_deref()),
        (
            strings.menu_new_anonymous_window,
            hints.new_anonymous_window.as_deref(),
        ),
        (strings.tab_menu_close, hints.close_tab.as_deref()),
        (strings.tab_menu_close_others, hints.close_others.as_deref()),
        (
            if flags.is_vertical_tabs {
                strings.tab_menu_close_below
            } else {
                strings.tab_menu_close_right
            },
            hints.close_right.as_deref(),
        ),
        (
            strings.tab_menu_reopen_closed,
            hints.reopen_closed.as_deref(),
        ),
        (customize_label, None),
    ]);
    measure_menu_popup_width_with_submenus(
        &rows,
        flags.show_mute_tab,
        true,
        MENU_POPUP_DEFAULT_MAX_WIDTH,
        window,
    )
}

pub const NAV_HISTORY_MENU_MAX_WIDTH: f32 = 360.0;
pub const NAV_HISTORY_MENU_MAX_ITEMS: usize = 12;

pub fn measure_nav_history_menu_width(
    language: Language,
    entries: &[NavHistoryMenuEntry],
    window: &Window,
) -> f32 {
    let strings = language.strings();
    let has_entries = !entries.is_empty();
    let mut rows: Vec<(&str, Option<&str>)> =
        Vec::with_capacity(entries.len().clamp(1, NAV_HISTORY_MENU_MAX_ITEMS) + 1);
    if has_entries {
        for entry in entries.iter().take(NAV_HISTORY_MENU_MAX_ITEMS) {
            rows.push((entry.title.as_ref(), None));
        }
    } else {
        rows.push((strings.nav_menu_empty, None));
    }
    rows.push((strings.menu_customize_toolbar, None));
    measure_menu_popup_width(&rows, has_entries, NAV_HISTORY_MENU_MAX_WIDTH, window)
}

pub fn compute_nav_history_menu_height(entry_count: usize) -> f32 {
    let history_rows = if entry_count == 0 {
        1
    } else {
        entry_count.min(NAV_HISTORY_MENU_MAX_ITEMS)
    };
    // History rows (or 1 muted "No pages" row) + 1 divider + 1 customize row.
    menu_popup_height(history_rows + 1, 1)
}

type MenuPopupCallback = PopupAppCallback;

#[expect(
    clippy::struct_excessive_bools,
    reason = "main menu view tracks independent feature, customize, and toggle flags"
)]
pub struct MenuPopupView {
    focus_handle: FocusHandle,
    palette: UiPalette,
    language: Language,
    zoom: MenuZoomState,
    can_find_in_page: bool,
    new_window_hint: Option<SharedString>,
    new_anonymous_window_hint: Option<SharedString>,
    open_file_hint: Option<SharedString>,
    find_in_page_hint: Option<SharedString>,
    close_window_hint: Option<SharedString>,
    bookmarks_hint: Option<SharedString>,
    bookmarks_bar_hint: Option<SharedString>,
    history_hint: Option<SharedString>,
    downloads_hint: Option<SharedString>,
    settings_hint: Option<SharedString>,
    restart_hint: Option<SharedString>,
    exit_hint: Option<SharedString>,
    customizing_toolbar: bool,
    show_bookmarks_bar_toggle: bool,
    bookmarks_bar_visible: bool,
    motion: PopupWindowMotion,
    on_new_window: MenuPopupCallback,
    on_new_anonymous_window: MenuPopupCallback,
    on_open_file: MenuPopupCallback,
    on_find_in_page: MenuPopupCallback,
    on_zoom_out: MenuPopupCallback,
    on_zoom_in: MenuPopupCallback,
    on_zoom_reset: MenuPopupCallback,
    on_close_window: MenuPopupCallback,
    on_toggle_customize_toolbar: MenuPopupCallback,
    on_open_bookmarks: MenuPopupCallback,
    on_toggle_bookmarks_bar: MenuPopupCallback,
    on_open_history: MenuPopupCallback,
    on_open_downloads: MenuPopupCallback,
    on_open_settings: MenuPopupCallback,
    on_open_about: MenuPopupCallback,
    on_restart: MenuPopupCallback,
    on_exit: MenuPopupCallback,
    on_dismiss: MenuPopupCallback,
}

pub struct MenuPopupHints {
    pub new_window: Option<SharedString>,
    pub new_anonymous_window: Option<SharedString>,
    pub open_file: Option<SharedString>,
    pub find_in_page: Option<SharedString>,
    pub close_window: Option<SharedString>,
    pub bookmarks: Option<SharedString>,
    pub bookmarks_bar: Option<SharedString>,
    pub history: Option<SharedString>,
    pub downloads: Option<SharedString>,
    pub settings: Option<SharedString>,
    pub restart: Option<SharedString>,
    pub exit: Option<SharedString>,
}

pub struct MenuPopupCallbacks {
    pub new_window: MenuPopupCallback,
    pub new_anonymous_window: MenuPopupCallback,
    pub open_file: MenuPopupCallback,
    pub find_in_page: MenuPopupCallback,
    pub zoom_out: MenuPopupCallback,
    pub zoom_in: MenuPopupCallback,
    pub zoom_reset: MenuPopupCallback,
    pub close_window: MenuPopupCallback,
    pub toggle_customize_toolbar: MenuPopupCallback,
    pub open_bookmarks: MenuPopupCallback,
    pub toggle_bookmarks_bar: MenuPopupCallback,
    pub open_history: MenuPopupCallback,
    pub open_downloads: MenuPopupCallback,
    pub open_settings: MenuPopupCallback,
    pub open_about: MenuPopupCallback,
    pub restart: MenuPopupCallback,
    pub exit: MenuPopupCallback,
    pub dismiss: MenuPopupCallback,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "main menu open props bundle independent display and animation flags"
)]
pub struct MenuPopupProps {
    pub palette: UiPalette,
    pub language: Language,
    pub zoom: MenuZoomState,
    pub can_find_in_page: bool,
    pub hints: MenuPopupHints,
    pub customizing_toolbar: bool,
    pub show_bookmarks_bar_toggle: bool,
    pub bookmarks_bar_visible: bool,
    pub animations_enabled: bool,
    pub size_logical: (f32, f32),
}

impl MenuPopupView {
    pub fn new(
        props: MenuPopupProps,
        callbacks: MenuPopupCallbacks,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        let (width_logical, height_logical) = props.size_logical;

        Self {
            focus_handle,
            palette: props.palette,
            language: props.language,
            zoom: props.zoom,
            can_find_in_page: props.can_find_in_page,
            new_window_hint: props.hints.new_window,
            new_anonymous_window_hint: props.hints.new_anonymous_window,
            open_file_hint: props.hints.open_file,
            find_in_page_hint: props.hints.find_in_page,
            close_window_hint: props.hints.close_window,
            bookmarks_hint: props.hints.bookmarks,
            bookmarks_bar_hint: props.hints.bookmarks_bar,
            history_hint: props.hints.history,
            downloads_hint: props.hints.downloads,
            settings_hint: props.hints.settings,
            restart_hint: props.hints.restart,
            exit_hint: props.hints.exit,
            customizing_toolbar: props.customizing_toolbar,
            show_bookmarks_bar_toggle: props.show_bookmarks_bar_toggle,
            bookmarks_bar_visible: props.bookmarks_bar_visible,
            motion: PopupWindowMotion::new(
                props.animations_enabled,
                width_logical,
                height_logical,
                MENU_POPUP_SLIDE_OFFSET_PX,
            ),
            on_new_window: callbacks.new_window,
            on_new_anonymous_window: callbacks.new_anonymous_window,
            on_open_file: callbacks.open_file,
            on_find_in_page: callbacks.find_in_page,
            on_zoom_out: callbacks.zoom_out,
            on_zoom_in: callbacks.zoom_in,
            on_zoom_reset: callbacks.zoom_reset,
            on_close_window: callbacks.close_window,
            on_toggle_customize_toolbar: callbacks.toggle_customize_toolbar,
            on_open_bookmarks: callbacks.open_bookmarks,
            on_toggle_bookmarks_bar: callbacks.toggle_bookmarks_bar,
            on_open_history: callbacks.open_history,
            on_open_downloads: callbacks.open_downloads,
            on_open_settings: callbacks.open_settings,
            on_open_about: callbacks.open_about,
            on_restart: callbacks.restart,
            on_exit: callbacks.exit,
            on_dismiss: callbacks.dismiss,
        }
    }

    pub fn begin_enter(
        &mut self,
        popup_hwnd: usize,
        target_left_px: i32,
        target_top_px: i32,
        scale_factor: f32,
        cx: &mut Context<Self>,
    ) {
        self.motion
            .begin_enter(popup_hwnd, target_left_px, target_top_px, scale_factor, cx);
    }

    pub fn begin_exit(&mut self, on_complete: MenuPopupCallback, cx: &mut Context<Self>) -> bool {
        self.motion.begin_exit(on_complete, cx)
    }

    fn dispatch_terminal(&mut self, cb: &MenuPopupCallback, cx: &mut Context<Self>) {
        let cb = cb.clone();
        self.motion.dispatch_terminal(move |cx| cb(cx), cx);
    }

    fn step_motion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.motion.step_motion(window, cx);
    }

    pub fn set_zoom_state(&mut self, zoom: MenuZoomState, cx: &mut Context<Self>) {
        if self.zoom != zoom {
            self.zoom = zoom;
            cx.notify();
        }
    }

    pub fn set_palette(&mut self, palette: &UiPalette, cx: &mut Context<Self>) {
        self.palette = *palette;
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

    pub fn set_new_anonymous_window_hint(
        &mut self,
        hint: Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.new_anonymous_window_hint = hint;
        cx.notify();
    }

    pub fn set_open_file_hint(&mut self, hint: Option<SharedString>, cx: &mut Context<Self>) {
        self.open_file_hint = hint;
        cx.notify();
    }

    pub fn set_find_in_page_hint(&mut self, hint: Option<SharedString>, cx: &mut Context<Self>) {
        self.find_in_page_hint = hint;
        cx.notify();
    }

    pub fn set_close_window_hint(&mut self, hint: Option<SharedString>, cx: &mut Context<Self>) {
        self.close_window_hint = hint;
        cx.notify();
    }

    pub fn set_bookmarks_hint(&mut self, hint: Option<SharedString>, cx: &mut Context<Self>) {
        self.bookmarks_hint = hint;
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

    pub fn set_restart_hint(&mut self, hint: Option<SharedString>, cx: &mut Context<Self>) {
        self.restart_hint = hint;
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

    fn render_zoom_percent_pill(&self, can_zoom: bool, can_reset: bool) -> impl IntoElement {
        let p = self.palette;
        let pct_label = SharedString::from(format_zoom_percent(self.zoom.zoom_percent));
        let on_reset = self.on_zoom_reset.clone();

        InteractiveMotion::new("menu-zoom-reset", move |frame| {
            let bg = lerp_optional_hsla(
                can_reset.then_some(p.control_bg),
                Some(p.popup_item_hover_bg),
                frame.hover,
            )
            .map(|c| apply_press_tint(c, frame.press));
            let mut pill = div()
                .id("menu-zoom-reset")
                .w(px(50.0))
                .h(px(22.0))
                .rounded(px(5.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.0))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(if can_zoom {
                    p.text_strong
                } else {
                    p.text_muted
                })
                .whitespace_nowrap()
                .when_some(bg, gpui::Styled::bg)
                .child(pct_label.clone());
            if can_reset {
                let cb = on_reset.clone();
                pill = pill.on_click(move |_, _win, cx| cb(cx));
            } else if !can_zoom {
                pill = pill.opacity(0.5);
            }
            pill
        })
        .hover_spring(Some(effects_fast_spring()))
        .disabled(!can_reset)
    }

    fn render_zoom_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let strings = self.language.strings();
        let can_zoom = self.zoom.can_zoom;
        let can_out = can_zoom && can_step_page_zoom_out(self.zoom.zoom_percent);
        let can_in = can_zoom && can_step_page_zoom_in(self.zoom.zoom_percent);
        let can_reset = can_zoom && self.zoom.can_reset;
        let on_out = self.on_zoom_out.clone();
        let on_in = self.on_zoom_in.clone();

        let label_fg = if can_zoom {
            p.text_primary
        } else {
            p.text_muted
        };
        let zoom_glyph = main_menu_zoom_icon();

        div()
            .id("menu-zoom-row")
            .w_full()
            .h(px(MENU_ITEM_HEIGHT_PX))
            .px(px(MENU_ITEM_HORIZONTAL_PADDING_PX))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(MENU_ITEM_GAP_PX))
            .child(
                div()
                    .w(px(MENU_ITEM_LEADING_SLOT_PX))
                    .h(px(MENU_ITEM_LEADING_SLOT_PX))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(label_fg)
                    .when(!can_zoom, |el| el.opacity(0.55))
                    .child(VectorIcon::new(zoom_glyph).size(MENU_ITEM_ICON_SIZE_PX)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .text_size(px(13.0))
                    .line_height(px(18.0))
                    .text_color(label_fg)
                    .when(!can_zoom, |el| el.opacity(0.55))
                    .truncate()
                    .child(UiLabel::new(strings.menu_zoom)),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .ml(px(2.0))
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        IconButton::new("menu-zoom-out", IconGlyph::Minus)
                            .palette(p)
                            .box_size(22.0)
                            .icon_size(12.5)
                            .ghost()
                            .disabled(!can_out)
                            .tooltip(strings.shortcut_zoom_out)
                            .on_click(cx.listener(move |_this, _, _win, cx| {
                                on_out(cx);
                            })),
                    )
                    .child(self.render_zoom_percent_pill(can_zoom, can_reset))
                    .child(
                        IconButton::new("menu-zoom-in", IconGlyph::Plus)
                            .palette(p)
                            .box_size(22.0)
                            .icon_size(12.5)
                            .ghost()
                            .disabled(!can_in)
                            .tooltip(strings.shortcut_zoom_in)
                            .on_click(cx.listener(move |_this, _, _win, cx| {
                                on_in(cx);
                            })),
                    ),
            )
    }

    fn build_action_item(
        &self,
        row: MainMenuActionRow,
        id: &'static str,
        label: &'static str,
        hint: Option<&SharedString>,
        callback: &MenuPopupCallback,
        cx: &mut Context<Self>,
    ) -> MenuItem {
        let cb = callback.clone();
        build_main_menu_item(
            row,
            id,
            label,
            hint,
            self.customizing_toolbar,
            &self.palette,
        )
        .on_click(cx.listener(move |this, _, _window, cx| {
            this.dispatch_terminal(&cb, cx);
        }))
    }
    fn append_navigation_and_lifecycle_items(
        &self,
        shell: PopupShell,
        cx: &mut Context<Self>,
    ) -> PopupShell {
        let strings = self.language.strings();
        let mut shell = shell.item(self.build_action_item(
            MainMenuActionRow::Bookmarks,
            "menu-bookmarks",
            strings.menu_bookmarks,
            self.bookmarks_hint.as_ref(),
            &self.on_open_bookmarks,
            cx,
        ));
        if self.show_bookmarks_bar_toggle {
            let cb = self.on_toggle_bookmarks_bar.clone();
            let mut bar_item = MenuItem::new("menu-bookmarks-bar", strings.menu_bookmarks_bar)
                .palette(self.palette)
                .checked(self.bookmarks_bar_visible)
                .on_click(cx.listener(move |this, _, _window, cx| {
                    this.dispatch_terminal(&cb, cx);
                }));
            if let Some(ref hint) = self.bookmarks_bar_hint {
                bar_item = bar_item.hint(hint.clone());
            }
            shell = shell.item(bar_item);
        }
        shell
            .item(self.build_action_item(
                MainMenuActionRow::History,
                "menu-history",
                strings.menu_history,
                self.history_hint.as_ref(),
                &self.on_open_history,
                cx,
            ))
            .item(self.build_action_item(
                MainMenuActionRow::Downloads,
                "menu-downloads",
                strings.menu_downloads,
                self.downloads_hint.as_ref(),
                &self.on_open_downloads,
                cx,
            ))
            .item(self.build_action_item(
                MainMenuActionRow::Settings,
                "menu-settings",
                strings.menu_settings,
                self.settings_hint.as_ref(),
                &self.on_open_settings,
                cx,
            ))
            .item(self.build_action_item(
                MainMenuActionRow::About,
                "menu-about",
                strings.menu_about,
                None,
                &self.on_open_about,
                cx,
            ))
            .divider()
            .item(self.build_action_item(
                MainMenuActionRow::CloseWindow,
                "menu-close-window",
                strings.menu_close_window,
                self.close_window_hint.as_ref(),
                &self.on_close_window,
                cx,
            ))
            .item(self.build_action_item(
                MainMenuActionRow::Restart,
                "menu-restart",
                strings.menu_restart,
                self.restart_hint.as_ref(),
                &self.on_restart,
                cx,
            ))
            .item(self.build_action_item(
                MainMenuActionRow::Exit,
                "menu-exit",
                strings.menu_exit,
                self.exit_hint.as_ref(),
                &self.on_exit,
                cx,
            ))
    }
}

impl Render for MenuPopupView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        self.step_motion(window, cx);
        let p = self.palette;
        let strings = self.language.strings();
        let closing = self.motion.is_closing();
        let opacity = self.motion.opacity();
        let on_dismiss = self.on_dismiss.clone();
        let customize_label = if self.customizing_toolbar {
            strings.menu_done_customizing
        } else {
            strings.menu_customize_toolbar
        };

        let shell = PopupShell::new(self.focus_handle.clone())
            .palette(p)
            .animate(false)
            .closing(closing)
            .close_on_escape(false)
            .on_key_down(move |event, _window, cx| {
                if !closing && event.keystroke.key.eq_ignore_ascii_case("escape") {
                    on_dismiss(cx);
                }
            })
            .item(self.build_action_item(
                MainMenuActionRow::NewWindow,
                "menu-new-window",
                strings.menu_new_window,
                self.new_window_hint.as_ref(),
                &self.on_new_window,
                cx,
            ))
            .item(self.build_action_item(
                MainMenuActionRow::NewAnonymousWindow,
                "menu-new-anonymous-window",
                strings.menu_new_anonymous_window,
                self.new_anonymous_window_hint.as_ref(),
                &self.on_new_anonymous_window,
                cx,
            ))
            .item(self.build_action_item(
                MainMenuActionRow::OpenFile,
                "menu-open-file",
                strings.menu_open_file,
                self.open_file_hint.as_ref(),
                &self.on_open_file,
                cx,
            ))
            .divider()
            .child(self.render_zoom_row(cx))
            .item(
                self.build_action_item(
                    MainMenuActionRow::FindInPage,
                    "menu-find-in-page",
                    strings.menu_find_in_page,
                    self.find_in_page_hint.as_ref(),
                    &self.on_find_in_page,
                    cx,
                )
                .disabled(!self.can_find_in_page),
            )
            .divider()
            .item(self.build_action_item(
                MainMenuActionRow::CustomizeToolbar,
                "menu-customize-toolbar",
                customize_label,
                None,
                &self.on_toggle_customize_toolbar,
                cx,
            ))
            .divider();

        div()
            .size_full()
            .opacity(opacity)
            .child(self.append_navigation_and_lifecycle_items(shell, cx))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabContextAction {
    ToggleMute,
    Reload,
    Duplicate,
    CopyAddress,
    MoveLeft,
    MoveRight,
    MoveToBeginning,
    MoveToEnd,
    MoveToWindow(u64),
    MoveToNewWindow,
    UnloadTab,
    UnloadOtherTabs,
    NewTabLeft,
    NewTabRight,
    NewWindow,
    NewAnonymousWindow,
    CloseTab,
    CloseOtherTabs,
    CloseTabsToRight,
    ReopenClosedTab,
    CustomizeToolbar,
}

#[derive(Clone)]
pub struct TabMoveWindowTarget {
    pub host_id: u64,
    pub window_label: SharedString,
    pub active_tab_title: SharedString,
    pub favicon: Option<Arc<RenderImage>>,
    pub icon: Option<IconGlyph>,
}

#[derive(Clone)]
pub struct SubmenuItemSpec {
    pub id: SharedString,
    pub label: SharedString,
    pub hint: Option<SharedString>,
    pub subtitle: Option<MenuItemSubtitle>,
    pub icon: Option<IconGlyph>,
    pub image: Option<Arc<RenderImage>>,
    pub disabled: bool,
    pub on_click: Rc<dyn Fn(&mut App)>,
}

#[derive(Clone)]
pub enum SubmenuEntry {
    Item(SubmenuItemSpec),
    Divider,
}

pub fn submenu_popup_height(entries: &[SubmenuEntry]) -> f32 {
    let mut one_line_items = 0usize;
    let mut two_line_items = 0usize;
    let mut dividers = 0usize;
    for entry in entries {
        match entry {
            SubmenuEntry::Item(spec) if spec.subtitle.is_some() => two_line_items += 1,
            SubmenuEntry::Item(_) => one_line_items += 1,
            SubmenuEntry::Divider => dividers += 1,
        }
    }
    menu_popup_height_with_two_line(one_line_items, two_line_items, dividers)
}

pub(crate) fn collect_submenu_measurement_rows(
    entries: &[SubmenuEntry],
) -> (Vec<MenuRowMeasure<'_>>, bool) {
    let has_leading = entries.iter().any(|entry| match entry {
        SubmenuEntry::Item(spec) => spec.icon.is_some() || spec.image.is_some(),
        SubmenuEntry::Divider => false,
    });
    let rows: Vec<MenuRowMeasure<'_>> = entries
        .iter()
        .filter_map(|entry| match entry {
            SubmenuEntry::Item(spec) => Some(MenuRowMeasure {
                label: spec.label.as_ref(),
                hint: spec.hint.as_deref(),
                subtitle: spec.subtitle.as_ref().map(|s| s.text.as_ref()),
                subtitle_has_leading: spec.subtitle.as_ref().is_some_and(|s| s.leading.is_some()),
            }),
            SubmenuEntry::Divider => None,
        })
        .collect();
    (rows, has_leading)
}

pub fn measure_submenu_popup_width(
    entries: &[SubmenuEntry],
    max_width: f32,
    window: &Window,
) -> f32 {
    let (rows, has_leading) = collect_submenu_measurement_rows(entries);
    measure_menu_rows_width(&rows, has_leading, false, max_width, window)
}

/// Computes the screen-space origin `(x, y, opened_left)` for a nested submenu popup
/// anchored to a parent menu row. Opens to the right by default with a small overlap
/// matching `MENU_POPUP_PADDING_PX`; flips to the left if there is not enough room.
#[expect(
    clippy::too_many_arguments,
    reason = "menu view and placement helpers receive flat items, geometry, and callbacks"
)]
pub fn clamp_submenu_origin(
    parent_left: f32,
    parent_right: f32,
    row_top: f32,
    submenu_w: f32,
    submenu_h: f32,
    area_left: f32,
    area_top: f32,
    area_right: f32,
    area_bottom: f32,
) -> (f32, f32, bool) {
    const EDGE_MARGIN_PX: f32 = 4.0;
    const SUBMENU_OVERLAP_PX: f32 = 4.0;
    let right_x = parent_right - SUBMENU_OVERLAP_PX;
    let (x, opened_left) = if right_x + submenu_w <= area_right - EDGE_MARGIN_PX {
        (right_x.max(area_left + EDGE_MARGIN_PX), false)
    } else {
        let left_x = parent_left - submenu_w + SUBMENU_OVERLAP_PX;
        if left_x >= area_left + EDGE_MARGIN_PX {
            (left_x, true)
        } else {
            (
                (area_right - EDGE_MARGIN_PX - submenu_w).max(area_left + EDGE_MARGIN_PX),
                false,
            )
        }
    };
    let align_y = row_top - MENU_POPUP_PADDING_PX - MENU_POPUP_BORDER_PX;
    let max_y = (area_bottom - EDGE_MARGIN_PX - submenu_h).max(area_top + EDGE_MARGIN_PX);
    let y = align_y.clamp(area_top + EDGE_MARGIN_PX, max_y);
    (x, y, opened_left)
}

pub struct SubmenuPopupView {
    focus_handle: FocusHandle,
    palette: UiPalette,
    entries: Vec<SubmenuEntry>,
    enter_offset_x: f32,
    closing: bool,
    on_dismiss_self: Option<AppCallback>,
}

impl SubmenuPopupView {
    pub fn new(
        palette: &UiPalette,
        entries: Vec<SubmenuEntry>,
        opened_left: bool,
        on_dismiss_self: Option<AppCallback>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let enter_offset_x = if opened_left { 4.0 } else { -4.0 };
        Self {
            focus_handle: cx.focus_handle(),
            palette: *palette,
            entries,
            enter_offset_x,
            closing: false,
            on_dismiss_self,
        }
    }

    pub fn begin_close(&mut self, cx: &mut Context<Self>) -> bool {
        if self.closing {
            return false;
        }
        self.closing = true;
        cx.notify();
        true
    }

    pub fn set_palette(&mut self, palette: &UiPalette, cx: &mut Context<Self>) {
        self.palette = *palette;
        cx.notify();
    }

    pub fn set_move_submenu_hints(&mut self, hints: &TabMoveSubmenuHints, cx: &mut Context<Self>) {
        let mut changed = false;
        for entry in &mut self.entries {
            if let SubmenuEntry::Item(spec) = entry {
                let next_hint = match spec.id.as_ref() {
                    "tab-move-left" => hints.left.clone(),
                    "tab-move-right" => hints.right.clone(),
                    "tab-move-beginning" => hints.to_beginning.clone(),
                    "tab-move-end" => hints.to_end.clone(),
                    "tab-move-new-window" => hints.to_new_window.clone(),
                    _ => continue,
                };
                if spec.hint != next_hint {
                    spec.hint = next_hint;
                    changed = true;
                }
            }
        }
        if changed {
            cx.notify();
        }
    }
}

impl Render for SubmenuPopupView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let closing = self.closing;
        let on_dismiss = self.on_dismiss_self.clone();
        let mut shell = PopupShell::new(self.focus_handle.clone())
            .palette(p)
            .closing(closing)
            .enter_offset(self.enter_offset_x, 0.0)
            .close_on_escape(false)
            .on_key_down(move |event, window, cx| {
                if closing {
                    return;
                }
                let is_esc = event.keystroke.key.eq_ignore_ascii_case("escape");
                let is_left = event.keystroke.key.eq_ignore_ascii_case("left");
                if is_esc || is_left {
                    if let Some(ref cb) = on_dismiss {
                        cb(cx);
                    } else {
                        crate::platform::remove_gpui_window_cleanly(window);
                    }
                }
            });

        for entry in &self.entries {
            match entry {
                SubmenuEntry::Divider => {
                    shell = shell.divider();
                }
                SubmenuEntry::Item(spec) => {
                    let cb = spec.on_click.clone();
                    let mut item =
                        MenuItem::new(gpui::ElementId::Name(spec.id.clone()), spec.label.clone())
                            .palette(p)
                            .disabled(spec.disabled || closing)
                            .on_click(cx.listener(move |this, _, _window, cx| {
                                if !this.closing {
                                    cb(cx);
                                }
                            }));
                    if let Some(ref hint) = spec.hint {
                        item = item.hint(hint.clone());
                    }
                    if let Some(ref sub) = spec.subtitle {
                        item = item.subtitle_with_leading(sub.text.clone(), sub.leading.clone());
                    }
                    if let Some(ref img) = spec.image {
                        item = item.image(img.clone());
                    } else if let Some(icon) = spec.icon {
                        item = item.icon(icon);
                    }
                    shell = shell.item(item);
                }
            }
        }

        let _ = MENU_DIVIDER_HEIGHT_PX + MENU_DIVIDER_MARGIN_Y_PX;
        shell
    }
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "flat capability and visibility flags for tab context menu items"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabContextMenuFlags {
    pub show_mute_tab: bool,
    pub is_audio_muted: bool,
    pub can_reload: bool,
    pub can_copy_address: bool,
    pub can_move_left: bool,
    pub can_move_right: bool,
    pub can_move_to_new_window: bool,
    pub has_other_windows: bool,
    pub can_unload_tab: bool,
    pub can_unload_others: bool,
    pub can_close_others: bool,
    pub can_close_right: bool,
    pub can_reopen_closed: bool,
    pub is_vertical_tabs: bool,
}

impl TabContextMenuFlags {
    pub const fn can_move(self) -> bool {
        self.can_move_left
            || self.can_move_right
            || self.can_move_to_new_window
            || self.has_other_windows
    }
}

pub fn resolve_tab_context_menu_flags(
    state: &BrowserState,
    tab_id: TabId,
) -> Option<TabContextMenuFlags> {
    let idx = state.tabs.iter().position(|t| t.id == tab_id)?;
    let tab = &state.tabs[idx];
    let is_internal = tab.is_internal();
    let show_mute_tab = tab.shows_audio_indicator();
    Some(TabContextMenuFlags {
        show_mute_tab,
        is_audio_muted: show_mute_tab && tab.is_audio_muted,
        can_reload: !is_internal,
        can_copy_address: !tab.url.trim().is_empty(),
        can_move_left: idx > 0,
        can_move_right: idx + 1 < state.tabs.len(),
        can_move_to_new_window: state.tabs.len() > 1,
        has_other_windows: false,
        can_unload_tab: !is_internal && tab.lifecycle != TabLifecycle::Unloaded,
        can_unload_others: state.can_unload_other_tabs(tab_id),
        can_close_others: state.tabs.len() > 1,
        can_close_right: idx + 1 < state.tabs.len(),
        can_reopen_closed: state.can_reopen_closed_tab(),
        is_vertical_tabs: false,
    })
}

#[expect(
    clippy::too_many_arguments,
    reason = "menu view and placement helpers receive flat items, geometry, and callbacks"
)]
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
    let y = if cursor_y + popup_h <= max_bottom {
        cursor_y.max(min_y)
    } else if cursor_y - popup_h >= min_y {
        cursor_y - popup_h
    } else {
        (max_bottom - popup_h).max(min_y)
    };
    (x, y)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TabMoveSubmenuHints {
    pub left: Option<SharedString>,
    pub right: Option<SharedString>,
    pub to_beginning: Option<SharedString>,
    pub to_end: Option<SharedString>,
    pub to_new_window: Option<SharedString>,
}

pub fn resolve_tab_move_submenu_hints(shortcuts: &ShortcutBindings) -> TabMoveSubmenuHints {
    TabMoveSubmenuHints {
        left: shortcuts
            .primary_display(ShortcutAction::MoveTabLeft)
            .map(SharedString::from),
        right: shortcuts
            .primary_display(ShortcutAction::MoveTabRight)
            .map(SharedString::from),
        to_beginning: shortcuts
            .primary_display(ShortcutAction::MoveTabToBeginning)
            .map(SharedString::from),
        to_end: shortcuts
            .primary_display(ShortcutAction::MoveTabToEnd)
            .map(SharedString::from),
        to_new_window: shortcuts
            .primary_display(ShortcutAction::MoveTabToNewWindow)
            .map(SharedString::from),
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TabContextMenuHints {
    pub mute_tab: Option<SharedString>,
    pub reload: Option<SharedString>,
    pub duplicate: Option<SharedString>,
    pub copy_address: Option<SharedString>,
    pub unload_tab: Option<SharedString>,
    pub unload_others: Option<SharedString>,
    pub new_tab_left: Option<SharedString>,
    pub new_tab_right: Option<SharedString>,
    pub new_window: Option<SharedString>,
    pub new_anonymous_window: Option<SharedString>,
    pub close_tab: Option<SharedString>,
    pub close_others: Option<SharedString>,
    pub close_right: Option<SharedString>,
    pub reopen_closed: Option<SharedString>,
}

pub fn resolve_tab_context_menu_hints(shortcuts: &ShortcutBindings) -> TabContextMenuHints {
    TabContextMenuHints {
        mute_tab: shortcuts
            .primary_display(ShortcutAction::MuteTab)
            .map(SharedString::from),
        reload: shortcuts
            .primary_display(ShortcutAction::ReloadTab)
            .map(SharedString::from),
        duplicate: shortcuts
            .primary_display(ShortcutAction::DuplicateTab)
            .map(SharedString::from),
        copy_address: shortcuts
            .primary_display(ShortcutAction::CopyTabAddress)
            .map(SharedString::from),
        unload_tab: shortcuts
            .primary_display(ShortcutAction::UnloadTab)
            .map(SharedString::from),
        unload_others: shortcuts
            .primary_display(ShortcutAction::UnloadOtherTabs)
            .map(SharedString::from),
        new_tab_left: shortcuts
            .primary_display(ShortcutAction::NewTabLeft)
            .map(SharedString::from),
        new_tab_right: shortcuts
            .primary_display(ShortcutAction::NewTabRight)
            .map(SharedString::from),
        new_window: shortcuts
            .primary_display(ShortcutAction::NewWindow)
            .map(SharedString::from),
        new_anonymous_window: shortcuts
            .primary_display(ShortcutAction::NewAnonymousWindow)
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
        reopen_closed: shortcuts
            .primary_display(ShortcutAction::ReopenClosedTab)
            .map(SharedString::from),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabSubmenuEvent {
    HoverEnter,
    HoverLeave,
    Click,
}

type TabContextCallback = Rc<dyn Fn(TabContextAction, &mut App)>;
type TabSubmenuEventCallback = Rc<dyn Fn(TabSubmenuEvent, &mut App)>;

pub struct TabContextMenuView {
    focus_handle: FocusHandle,
    palette: UiPalette,
    language: Language,
    flags: TabContextMenuFlags,
    hints: TabContextMenuHints,
    customizing_toolbar: bool,
    move_submenu_open: bool,
    motion: PopupWindowMotion,
    on_action: TabContextCallback,
    on_move_submenu: TabSubmenuEventCallback,
    on_dismiss: MenuPopupCallback,
}

impl TabContextMenuView {
    #[expect(
        clippy::too_many_arguments,
        reason = "menu view and placement helpers receive flat items, geometry, and callbacks"
    )]
    pub fn new(
        palette: &UiPalette,
        language: Language,
        flags: TabContextMenuFlags,
        hints: TabContextMenuHints,
        customizing_toolbar: bool,
        animations_enabled: bool,
        width_logical: f32,
        height_logical: f32,
        on_action: TabContextCallback,
        on_move_submenu: TabSubmenuEventCallback,
        on_dismiss: MenuPopupCallback,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();

        Self {
            focus_handle,
            palette: *palette,
            language,
            flags,
            hints,
            customizing_toolbar,
            move_submenu_open: false,
            motion: PopupWindowMotion::new(
                animations_enabled,
                width_logical,
                height_logical,
                MENU_POPUP_SLIDE_OFFSET_PX,
            ),
            on_action,
            on_move_submenu,
            on_dismiss,
        }
    }

    pub fn begin_enter(
        &mut self,
        popup_hwnd: usize,
        target_left_px: i32,
        target_top_px: i32,
        scale_factor: f32,
        cx: &mut Context<Self>,
    ) {
        self.motion
            .begin_enter(popup_hwnd, target_left_px, target_top_px, scale_factor, cx);
    }

    pub fn begin_exit(&mut self, on_complete: MenuPopupCallback, cx: &mut Context<Self>) -> bool {
        self.motion.begin_exit(on_complete, cx)
    }

    pub fn set_move_submenu_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.move_submenu_open != open {
            self.move_submenu_open = open;
            cx.notify();
        }
    }

    pub fn set_palette(&mut self, palette: &UiPalette, cx: &mut Context<Self>) {
        self.palette = *palette;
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
    fn build_context_item(
        &self,
        id: &'static str,
        label: &'static str,
        hint: Option<SharedString>,
        enabled: bool,
        action: TabContextAction,
        cx: &mut Context<Self>,
    ) -> MenuItem {
        let cb = self.on_action.clone();
        let on_leave_move = self.on_move_submenu.clone();
        let mut item = MenuItem::new(id, label)
            .palette(self.palette)
            .disabled(!enabled)
            .on_hover(move |hovered, _window, cx| {
                if hovered {
                    on_leave_move(TabSubmenuEvent::HoverLeave, cx);
                }
            })
            .on_click(cx.listener(move |this, _, _window, cx| {
                let cb = cb.clone();
                this.motion.dispatch_terminal(move |cx| cb(action, cx), cx);
            }));
        if let Some(h) = hint {
            item = item.hint(h);
        }
        item
    }

    fn build_move_submenu_item(&self) -> MenuItem {
        let strings = self.language.strings();
        let can_move = self.flags.can_move();
        let mut move_item = MenuItem::new("tab-ctx-move", strings.tab_menu_move)
            .palette(self.palette)
            .submenu(true)
            .submenu_open(self.move_submenu_open && can_move)
            .disabled(!can_move);
        if can_move {
            let on_move_hover = self.on_move_submenu.clone();
            let on_move_click = self.on_move_submenu.clone();
            move_item = move_item
                .on_hover(move |hovered, _window, cx| {
                    if hovered {
                        on_move_hover(TabSubmenuEvent::HoverEnter, cx);
                    }
                })
                .on_click(move |_, _window, cx| {
                    on_move_click(TabSubmenuEvent::Click, cx);
                });
        } else {
            let on_leave_move = self.on_move_submenu.clone();
            move_item = move_item.on_hover(move |hovered, _window, cx| {
                if hovered {
                    on_leave_move(TabSubmenuEvent::HoverLeave, cx);
                }
            });
        }
        move_item
    }

    fn append_tab_state_items(
        &self,
        mut shell: PopupShell,
        hints: &TabContextMenuHints,
        cx: &mut Context<Self>,
    ) -> PopupShell {
        let strings = self.language.strings();
        let flags = self.flags;
        if flags.show_mute_tab {
            shell = shell.item(
                self.build_context_item(
                    "tab-ctx-mute",
                    strings.tab_menu_mute,
                    hints.mute_tab.clone(),
                    true,
                    TabContextAction::ToggleMute,
                    cx,
                )
                .checked(flags.is_audio_muted),
            );
        }
        shell
            .item(self.build_context_item(
                "tab-ctx-reload",
                strings.tab_menu_reload,
                hints.reload.clone(),
                flags.can_reload,
                TabContextAction::Reload,
                cx,
            ))
            .item(self.build_context_item(
                "tab-ctx-duplicate",
                strings.tab_menu_duplicate,
                hints.duplicate.clone(),
                true,
                TabContextAction::Duplicate,
                cx,
            ))
            .item(self.build_context_item(
                "tab-ctx-copy-url",
                strings.tab_menu_copy_url,
                hints.copy_address.clone(),
                flags.can_copy_address,
                TabContextAction::CopyAddress,
                cx,
            ))
            .item(self.build_move_submenu_item())
            .divider()
            .item(self.build_context_item(
                "tab-ctx-unload",
                strings.tab_menu_unload,
                hints.unload_tab.clone(),
                flags.can_unload_tab,
                TabContextAction::UnloadTab,
                cx,
            ))
            .item(self.build_context_item(
                "tab-ctx-unload-others",
                strings.tab_menu_unload_others,
                hints.unload_others.clone(),
                flags.can_unload_others,
                TabContextAction::UnloadOtherTabs,
                cx,
            ))
    }

    fn append_tab_lifecycle_items(
        &self,
        shell: PopupShell,
        hints: &TabContextMenuHints,
        cx: &mut Context<Self>,
    ) -> PopupShell {
        let strings = self.language.strings();
        let flags = self.flags;
        shell
            .divider()
            .item(self.build_context_item(
                "tab-ctx-new-left",
                if flags.is_vertical_tabs {
                    strings.tab_menu_new_tab_above
                } else {
                    strings.tab_menu_new_tab_left
                },
                hints.new_tab_left.clone(),
                true,
                TabContextAction::NewTabLeft,
                cx,
            ))
            .item(self.build_context_item(
                "tab-ctx-new-right",
                if flags.is_vertical_tabs {
                    strings.tab_menu_new_tab_below
                } else {
                    strings.tab_menu_new_tab_right
                },
                hints.new_tab_right.clone(),
                true,
                TabContextAction::NewTabRight,
                cx,
            ))
            .item(self.build_context_item(
                "tab-ctx-new-window",
                strings.menu_new_window,
                hints.new_window.clone(),
                true,
                TabContextAction::NewWindow,
                cx,
            ))
            .item(self.build_context_item(
                "tab-ctx-new-anonymous-window",
                strings.menu_new_anonymous_window,
                hints.new_anonymous_window.clone(),
                true,
                TabContextAction::NewAnonymousWindow,
                cx,
            ))
            .divider()
            .item(self.build_context_item(
                "tab-ctx-close",
                strings.tab_menu_close,
                hints.close_tab.clone(),
                true,
                TabContextAction::CloseTab,
                cx,
            ))
            .item(self.build_context_item(
                "tab-ctx-close-others",
                strings.tab_menu_close_others,
                hints.close_others.clone(),
                flags.can_close_others,
                TabContextAction::CloseOtherTabs,
                cx,
            ))
            .item(self.build_context_item(
                "tab-ctx-close-right",
                if flags.is_vertical_tabs {
                    strings.tab_menu_close_below
                } else {
                    strings.tab_menu_close_right
                },
                hints.close_right.clone(),
                flags.can_close_right,
                TabContextAction::CloseTabsToRight,
                cx,
            ))
            .item(self.build_context_item(
                "tab-ctx-reopen-closed",
                strings.tab_menu_reopen_closed,
                hints.reopen_closed.clone(),
                flags.can_reopen_closed,
                TabContextAction::ReopenClosedTab,
                cx,
            ))
            .divider()
            .item(self.build_context_item(
                "tab-ctx-customize-toolbar",
                if self.customizing_toolbar {
                    strings.menu_done_customizing
                } else {
                    strings.menu_customize_toolbar
                },
                None,
                true,
                TabContextAction::CustomizeToolbar,
                cx,
            ))
    }
}

impl Render for TabContextMenuView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        self.motion.step_motion(window, cx);
        let closing = self.motion.is_closing();
        let opacity = self.motion.opacity();
        let on_dismiss = self.on_dismiss.clone();
        let hints = self.hints.clone();

        let shell = PopupShell::new(self.focus_handle.clone())
            .palette(self.palette)
            .animate(false)
            .closing(closing)
            .close_on_escape(false)
            .on_key_down(move |event, _window, cx| {
                if !closing && event.keystroke.key.eq_ignore_ascii_case("escape") {
                    on_dismiss(cx);
                }
            });
        let shell = self.append_tab_state_items(shell, &hints, cx);
        let shell = self.append_tab_lifecycle_items(shell, &hints, cx);

        div().size_full().opacity(opacity).child(shell)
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

type NavHistoryCallback = Rc<dyn Fn(NavHistoryMenuAction, &mut App)>;

pub struct NavHistoryMenuView {
    focus_handle: FocusHandle,
    palette: UiPalette,
    language: Language,
    direction: NavHistoryDirection,
    entries: Vec<NavHistoryMenuEntry>,
    motion: PopupWindowMotion,
    on_action: NavHistoryCallback,
    on_dismiss: MenuPopupCallback,
}

impl NavHistoryMenuView {
    #[expect(
        clippy::too_many_arguments,
        reason = "menu view and placement helpers receive flat items, geometry, and callbacks"
    )]
    pub fn new(
        palette: &UiPalette,
        language: Language,
        direction: NavHistoryDirection,
        entries: Vec<NavHistoryMenuEntry>,
        animations_enabled: bool,
        width_logical: f32,
        height_logical: f32,
        on_action: NavHistoryCallback,
        on_dismiss: MenuPopupCallback,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();

        Self {
            focus_handle,
            palette: *palette,
            language,
            direction,
            entries,
            motion: PopupWindowMotion::new(
                animations_enabled,
                width_logical,
                height_logical,
                MENU_POPUP_SLIDE_OFFSET_PX,
            ),
            on_action,
            on_dismiss,
        }
    }

    pub fn begin_enter(
        &mut self,
        popup_hwnd: usize,
        target_left_px: i32,
        target_top_px: i32,
        scale_factor: f32,
        cx: &mut Context<Self>,
    ) {
        self.motion
            .begin_enter(popup_hwnd, target_left_px, target_top_px, scale_factor, cx);
    }

    pub fn begin_exit(&mut self, on_complete: MenuPopupCallback, cx: &mut Context<Self>) -> bool {
        self.motion.begin_exit(on_complete, cx)
    }

    pub fn set_logical_size(&mut self, width_logical: f32, height_logical: f32) {
        self.motion.set_logical_size(width_logical, height_logical);
    }

    pub fn set_palette(&mut self, palette: &UiPalette, cx: &mut Context<Self>) {
        self.palette = *palette;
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
        self.motion.step_motion(window, cx);
        let p = self.palette;
        let strings = self.language.strings();
        let closing = self.motion.is_closing();
        let opacity = self.motion.opacity();
        let on_dismiss = self.on_dismiss.clone();
        let dir_tag = match self.direction {
            NavHistoryDirection::Back => "back",
            NavHistoryDirection::Forward => "forward",
        };
        let mut shell = PopupShell::new(self.focus_handle.clone())
            .palette(p)
            .animate(false)
            .closing(closing)
            .close_on_escape(false)
            .on_key_down(move |event, _window, cx| {
                if !closing && event.keystroke.key.eq_ignore_ascii_case("escape") {
                    on_dismiss(cx);
                }
            });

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
                let on_click = cx.listener(move |this, _, _window, cx| {
                    let cb = cb.clone();
                    this.motion.dispatch_terminal(
                        move |cx| cb(NavHistoryMenuAction::GoToDelta(delta), cx),
                        cx,
                    );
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
        let on_customize = cx.listener(move |this, _, _window, cx| {
            let cb = customize_cb.clone();
            this.motion
                .dispatch_terminal(move |cx| cb(NavHistoryMenuAction::CustomizeToolbar, cx), cx);
        });

        div().size_full().opacity(opacity).child(
            shell.divider().item(
                MenuItem::new(customize_id, strings.menu_customize_toolbar)
                    .palette(p)
                    .on_click(on_customize),
            ),
        )
    }
}

type AppCallback = Rc<dyn Fn(&mut App)>;

#[derive(Clone)]
pub struct ToolbarReloadActionSpec {
    pub enabled: bool,
    pub hint: Option<SharedString>,
    pub on_trigger: AppCallback,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "captures independent panel orientation, auto-hide, and reorder capability flags"
)]
#[derive(Clone)]
pub struct ToolbarPanelMenuSpec {
    pub is_vertical: bool,
    pub auto_hide: bool,
    pub full_height: bool,
    pub can_move_up: bool,
    pub can_move_down: bool,
    pub move_to_other_edge_label: Option<&'static str>,
    pub on_toggle_auto_hide: AppCallback,
    pub on_toggle_full_height: AppCallback,
    pub on_move_up: AppCallback,
    pub on_move_down: AppCallback,
    pub on_move_to_other_edge: AppCallback,
}

pub struct ToolbarContextMenuView {
    focus_handle: FocusHandle,
    palette: UiPalette,
    language: Language,
    customizing_toolbar: bool,
    reload_ignore_cache: Option<ToolbarReloadActionSpec>,
    panel_actions: Option<ToolbarPanelMenuSpec>,
    motion: PopupWindowMotion,
    on_toggle_customize: AppCallback,
    on_dismiss: MenuPopupCallback,
}

impl ToolbarContextMenuView {
    #[expect(
        clippy::too_many_arguments,
        reason = "menu view and placement helpers receive flat items, geometry, and callbacks"
    )]
    pub fn new(
        palette: &UiPalette,
        language: Language,
        customizing_toolbar: bool,
        reload_ignore_cache: Option<ToolbarReloadActionSpec>,
        panel_actions: Option<ToolbarPanelMenuSpec>,
        animations_enabled: bool,
        width_logical: f32,
        height_logical: f32,
        on_toggle_customize: AppCallback,
        on_dismiss: MenuPopupCallback,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            palette: *palette,
            language,
            customizing_toolbar,
            reload_ignore_cache,
            panel_actions,
            motion: PopupWindowMotion::new(
                animations_enabled,
                width_logical,
                height_logical,
                MENU_POPUP_SLIDE_OFFSET_PX,
            ),
            on_toggle_customize,
            on_dismiss,
        }
    }

    pub fn begin_enter(
        &mut self,
        popup_hwnd: usize,
        target_left_px: i32,
        target_top_px: i32,
        scale_factor: f32,
        cx: &mut Context<Self>,
    ) {
        self.motion
            .begin_enter(popup_hwnd, target_left_px, target_top_px, scale_factor, cx);
    }

    pub fn begin_exit(&mut self, on_complete: MenuPopupCallback, cx: &mut Context<Self>) -> bool {
        self.motion.begin_exit(on_complete, cx)
    }

    pub fn set_palette(&mut self, palette: &UiPalette, cx: &mut Context<Self>) {
        self.palette = *palette;
        cx.notify();
    }

    pub fn set_language(&mut self, language: Language, cx: &mut Context<Self>) {
        self.language = language;
        cx.notify();
    }

    pub fn set_reload_ignore_cache_hint(
        &mut self,
        hint: Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        if let Some(ref mut spec) = self.reload_ignore_cache {
            spec.hint = hint;
            cx.notify();
        }
    }

    pub fn set_customizing_toolbar(&mut self, customizing_toolbar: bool, cx: &mut Context<Self>) {
        self.customizing_toolbar = customizing_toolbar;
        if customizing_toolbar {
            self.reload_ignore_cache = None;
        }
        cx.notify();
    }
}

impl ToolbarContextMenuView {
    fn append_panel_actions_section(
        &self,
        mut shell: PopupShell,
        spec: ToolbarPanelMenuSpec,
        cx: &mut Context<Self>,
    ) -> PopupShell {
        let p = self.palette;
        let strings = self.language.strings();
        let on_auto_hide = spec.on_toggle_auto_hide;
        let on_full_height = spec.on_toggle_full_height;
        let on_up = spec.on_move_up;
        let on_down = spec.on_move_down;
        let on_edge = spec.on_move_to_other_edge;
        let (move_prev_label, move_next_label) = if spec.is_vertical {
            (
                strings.toolbar_panel_move_left,
                strings.toolbar_panel_move_right,
            )
        } else {
            (
                strings.toolbar_panel_move_up,
                strings.toolbar_panel_move_down,
            )
        };
        shell = shell.item(
            MenuItem::new("toolbar-panel-auto-hide", strings.toolbar_panel_auto_hide)
                .palette(p)
                .checked(spec.auto_hide)
                .on_click(cx.listener(move |this, _, _window, cx| {
                    let cb = on_auto_hide.clone();
                    this.motion.dispatch_terminal(move |cx| cb(cx), cx);
                })),
        );
        if spec.is_vertical {
            shell = shell.item(
                MenuItem::new(
                    "toolbar-panel-full-height",
                    strings.toolbar_panel_full_height,
                )
                .palette(p)
                .checked(spec.full_height)
                .on_click(cx.listener(move |this, _, _window, cx| {
                    let cb = on_full_height.clone();
                    this.motion.dispatch_terminal(move |cx| cb(cx), cx);
                })),
            );
        }
        shell = shell
            .divider()
            .item(
                MenuItem::new("toolbar-panel-move-up", move_prev_label)
                    .palette(p)
                    .disabled(!spec.can_move_up)
                    .on_click(cx.listener(move |this, _, _window, cx| {
                        let cb = on_up.clone();
                        this.motion.dispatch_terminal(move |cx| cb(cx), cx);
                    })),
            )
            .item(
                MenuItem::new("toolbar-panel-move-down", move_next_label)
                    .palette(p)
                    .disabled(!spec.can_move_down)
                    .on_click(cx.listener(move |this, _, _window, cx| {
                        let cb = on_down.clone();
                        this.motion.dispatch_terminal(move |cx| cb(cx), cx);
                    })),
            );
        if let Some(edge_label) = spec.move_to_other_edge_label {
            shell = shell.item(
                MenuItem::new("toolbar-panel-move-edge", edge_label)
                    .palette(p)
                    .on_click(cx.listener(move |this, _, _window, cx| {
                        let cb = on_edge.clone();
                        this.motion.dispatch_terminal(move |cx| cb(cx), cx);
                    })),
            );
        }
        shell.divider()
    }
}

impl Render for ToolbarContextMenuView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        self.motion.step_motion(window, cx);
        let p = self.palette;
        let strings = self.language.strings();
        let closing = self.motion.is_closing();
        let opacity = self.motion.opacity();
        let on_dismiss = self.on_dismiss.clone();
        let on_toggle = self.on_toggle_customize.clone();
        let toggle_label = if self.customizing_toolbar {
            strings.menu_done_customizing
        } else {
            strings.menu_customize_toolbar
        };

        let mut shell = PopupShell::new(self.focus_handle.clone())
            .palette(p)
            .animate(false)
            .closing(closing)
            .close_on_escape(false)
            .on_key_down(move |event, _window, cx| {
                if !closing && event.keystroke.key.eq_ignore_ascii_case("escape") {
                    on_dismiss(cx);
                }
            });
        if self.customizing_toolbar
            && let Some(spec) = self.panel_actions.clone()
        {
            shell = self.append_panel_actions_section(shell, spec, cx);
        } else if !self.customizing_toolbar
            && let Some(spec) = self.reload_ignore_cache.clone()
        {
            let on_reload_no_cache = spec.on_trigger;
            let mut item = MenuItem::new(
                "toolbar-menu-reload-ignore-cache",
                strings.toolbar_menu_reload_ignore_cache,
            )
            .palette(p)
            .disabled(!spec.enabled)
            .on_click(cx.listener(move |this, _, _window, cx| {
                let cb = on_reload_no_cache.clone();
                this.motion.dispatch_terminal(move |cx| cb(cx), cx);
            }));
            if let Some(hint) = spec.hint {
                item = item.hint(hint);
            }
            shell = shell.item(item).divider();
        }

        div().size_full().opacity(opacity).child(
            shell.item(
                MenuItem::new("toolbar-menu-customize", toggle_label)
                    .palette(p)
                    .on_click(cx.listener(move |this, _, _window, cx| {
                        let cb = on_toggle.clone();
                        this.motion.dispatch_terminal(move |cx| cb(cx), cx);
                    })),
            ),
        )
    }
}
