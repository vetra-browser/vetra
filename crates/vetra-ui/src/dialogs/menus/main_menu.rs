use gpui::{
    Context, FocusHandle, IntoElement, Render, SharedString, TextRun, Window, div, prelude::*, px,
};
use vetra_core::{Language, can_step_page_zoom_in, can_step_page_zoom_out, format_zoom_percent};

use super::MENU_POPUP_SLIDE_OFFSET_PX;
use crate::dialogs::popup_motion::{PopupAppCallback, PopupWindowMotion};
use crate::motion::{InteractiveMotion, apply_press_tint, effects_fast_spring, lerp_optional_hsla};
use crate::widgets::{
    IconButton, IconGlyph, MENU_ITEM_GAP_PX, MENU_ITEM_HEIGHT_PX, MENU_ITEM_HORIZONTAL_PADDING_PX,
    MENU_ITEM_ICON_SIZE_PX, MENU_ITEM_LEADING_SLOT_PX, MENU_POPUP_BORDER_PX,
    MENU_POPUP_DEFAULT_MAX_WIDTH, MENU_POPUP_PADDING_PX, MenuItem, PopupShell, UiLabel, UiPalette,
    VectorIcon, measure_menu_popup_width, menu_popup_height, sync_window_hover_state,
};

pub const MENU_POPUP_HEIGHT: f32 = menu_popup_height(14, 4);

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
