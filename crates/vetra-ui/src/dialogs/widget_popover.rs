use gpui::{
    App, Context, ElementId, FocusHandle, IntoElement, KeyDownEvent, Render, ScrollHandle,
    SharedString, Window, div, prelude::*, px,
};
use std::rc::Rc;
use std::time::Instant;
use vetra_core::{
    BookmarkFolderOption, BookmarkId, BookmarksBarDisplayMode, Language, MenuButtonIcon,
    TAB_MAX_WIDTH_LOWER_PX, TAB_MAX_WIDTH_UPPER_PX, TAB_MIN_WIDTH_LOWER_PX, TAB_MIN_WIDTH_UPPER_PX,
    TabAudioIconPosition, TabMinWidth, ToolbarItem,
};

use super::customize::{
    MenuButtonIconConfig, render_logo_option_pill, render_menu_button_content, toolbar_item_icon,
    toolbar_item_label,
};
use super::popup_motion::{PopupAppCallback, PopupWindowMotion};
use crate::motion::{CollapseMotionState, InteractiveMotion, apply_press_tint, lerp_hsla};
use crate::pages::tab_audio_icon_position_label;
use crate::widgets::{
    Checkbox, FLUENT_SCROLLBAR_THICKNESS_PX, IconButton, IconGlyph, Slider, SliderChangeEvent,
    SmoothScrollHandle, UiLabel, UiPalette, VectorIcon, VerticalScrollbar,
    format_slider_readout_with_bounds, new_smooth_scroll_handle, sync_window_hover_state,
    system_prefers_overlay_scrollbars,
};

pub const WIDGET_POPOVER_GAP_BELOW_ITEM_PX: f32 = 6.0;
const WIDGET_POPOVER_SLIDE_OFFSET_PX: f32 = 6.0;

const LOGO_OPTIONS_ROW_HEIGHT_PX: f32 = 32.0;
const TAB_WIDTH_SLIDER_STEP_PX: u16 = 10;
const TAB_STRIP_POPOVER_WIDTH_PX: f32 = 340.0;
const TAB_STRIP_SLIDER_TRACK_WIDTH_PX: f32 = 310.0;
const BOOKMARKS_BAR_POPOVER_WIDTH_PX: f32 = 288.0;
const BOOKMARKS_BAR_POPOVER_BASE_HEIGHT_PX: f32 = 248.0;
const BOOKMARKS_FOLDER_ROW_HEIGHT_PX: f32 = 26.0;
const BOOKMARKS_FOLDER_MAX_VISIBLE_ROWS: usize = 5;
const BOOKMARKS_FOLDER_LIST_CHROME_PX: f32 = 12.0;

type SliderChangeHandler = Rc<dyn Fn(&SliderChangeEvent, &mut Window, &mut App)>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolbarWidgetSettingsState {
    Menu(MenuButtonIconConfig),
    NavHideWhenEmpty(bool),
    DownloadsHideWhenEmpty(bool),
    BookmarksBar {
        folder_id: BookmarkId,
        folders: Vec<BookmarkFolderOption>,
        display_mode: BookmarksBarDisplayMode,
        hide_when_empty: bool,
    },
    TabStrip {
        is_vertical: bool,
        tab_min_width_lower_px: u16,
        tab_min_width: TabMinWidth,
        tab_max_width_px: u16,
        tab_audio_icon_position: TabAudioIconPosition,
        show_new_tab_label: bool,
    },
    None,
}

type MenuIconCallback = Rc<dyn Fn(MenuButtonIcon, &mut App)>;
type BoolCallback = Rc<dyn Fn(bool, &mut App)>;
type SliderAppCallback = Rc<dyn Fn(u16, bool, &mut App)>;
type AudioIconPosCallback = Rc<dyn Fn(TabAudioIconPosition, &mut App)>;
type BookmarkFolderCallback = Rc<dyn Fn(BookmarkId, &mut App)>;
type BookmarksBarDisplayCallback = Rc<dyn Fn(BookmarksBarDisplayMode, &mut App)>;

pub struct ToolbarWidgetPopoverCallbacks {
    pub set_menu_icon: Option<MenuIconCallback>,
    pub set_menu_logo_color: Option<BoolCallback>,
    pub set_menu_logo_chevron: Option<BoolCallback>,
    pub toggle_hide_when_empty: Option<PopupAppCallback>,
    pub set_bookmarks_bar_folder: Option<BookmarkFolderCallback>,
    pub set_bookmarks_bar_display: Option<BookmarksBarDisplayCallback>,
    pub change_tab_min_width: Option<SliderAppCallback>,
    pub change_tab_max_width: Option<SliderAppCallback>,
    pub set_tab_audio_icon_position: Option<AudioIconPosCallback>,
    pub toggle_new_tab_show_label: Option<PopupAppCallback>,
    pub remove: PopupAppCallback,
    pub dismiss: PopupAppCallback,
}

pub fn toolbar_widget_popover_width(item: ToolbarItem) -> f32 {
    match item {
        ToolbarItem::Menu => 232.0,
        ToolbarItem::Back | ToolbarItem::Forward | ToolbarItem::Downloads => 256.0,
        ToolbarItem::BookmarksBar => BOOKMARKS_BAR_POPOVER_WIDTH_PX,
        ToolbarItem::TabStrip => TAB_STRIP_POPOVER_WIDTH_PX,
        ToolbarItem::Reload
        | ToolbarItem::AddressBar
        | ToolbarItem::Extensions
        | ToolbarItem::History
        | ToolbarItem::WindowControls
        | ToolbarItem::Separator
        | ToolbarItem::Spacer
        | ToolbarItem::FlexibleSpacer => 200.0,
    }
}

pub fn toolbar_widget_popover_height(
    item: ToolbarItem,
    settings: &ToolbarWidgetSettingsState,
) -> f32 {
    match (item, settings) {
        (ToolbarItem::Menu, ToolbarWidgetSettingsState::Menu(cfg)) => {
            let base = 128.0;
            if cfg.icon == MenuButtonIcon::Logo {
                base + LOGO_OPTIONS_ROW_HEIGHT_PX
            } else {
                base
            }
        }
        (ToolbarItem::Back | ToolbarItem::Forward | ToolbarItem::Downloads, _) => 126.0,
        (ToolbarItem::BookmarksBar, _) => BOOKMARKS_BAR_POPOVER_BASE_HEIGHT_PX,
        (
            ToolbarItem::TabStrip,
            ToolbarWidgetSettingsState::TabStrip {
                is_vertical: true, ..
            },
        ) => 290.0,
        (ToolbarItem::TabStrip, _) => 252.0,
        _ => 84.0,
    }
}

pub struct ToolbarWidgetPopoverView {
    focus_handle: FocusHandle,
    palette: UiPalette,
    language: Language,
    item: ToolbarItem,
    settings: ToolbarWidgetSettingsState,
    logo_options_collapse: CollapseMotionState,
    bookmarks_folder_open: bool,
    bookmarks_folder_collapse: CollapseMotionState,
    bookmarks_folder_scroll: ScrollHandle,
    bookmarks_folder_smooth_scroll: SmoothScrollHandle,
    animations_enabled: bool,
    motion: PopupWindowMotion,
    callbacks: ToolbarWidgetPopoverCallbacks,
}

impl ToolbarWidgetPopoverView {
    #[expect(
        clippy::too_many_arguments,
        reason = "widget popover constructor receives flat widget state, palette, and callbacks"
    )]
    pub fn new(
        palette: &UiPalette,
        language: Language,
        item: ToolbarItem,
        settings: ToolbarWidgetSettingsState,
        animations_enabled: bool,
        width_logical: f32,
        height_logical: f32,
        callbacks: ToolbarWidgetPopoverCallbacks,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let logo_open = matches!(
            settings,
            ToolbarWidgetSettingsState::Menu(cfg) if cfg.icon == MenuButtonIcon::Logo
        );
        let now = Instant::now();
        Self {
            focus_handle: cx.focus_handle(),
            palette: *palette,
            language,
            item,
            settings,
            logo_options_collapse: CollapseMotionState::new_fast(logo_open, now),
            bookmarks_folder_open: false,
            bookmarks_folder_collapse: CollapseMotionState::new_fast(false, now),
            bookmarks_folder_scroll: ScrollHandle::new(),
            bookmarks_folder_smooth_scroll: new_smooth_scroll_handle(),
            animations_enabled,
            motion: PopupWindowMotion::new(
                animations_enabled,
                width_logical,
                height_logical,
                WIDGET_POPOVER_SLIDE_OFFSET_PX,
            ),
            callbacks,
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

    pub fn begin_exit(&mut self, on_complete: PopupAppCallback, cx: &mut Context<Self>) -> bool {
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

    pub fn set_settings(&mut self, settings: ToolbarWidgetSettingsState, cx: &mut Context<Self>) {
        if self.settings == settings {
            return;
        }
        self.settings = settings;
        cx.notify();
    }
    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let strings = self.language.strings();
        let on_close_dismiss = self.callbacks.dismiss.clone();

        div()
            .w_full()
            .h(px(22.0))
            .pl(px(4.0))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .text_color(p.text_strong)
            .child(
                div()
                    .w(px(16.0))
                    .h(px(16.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(p.text_muted)
                    .child(VectorIcon::new(toolbar_item_icon(self.item)).size(14.0)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(12.0))
                    .line_height(px(16.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(p.text_strong)
                    .truncate()
                    .child(UiLabel::new(toolbar_item_label(self.item, self.language))),
            )
            .child(
                IconButton::new("widget-popover-close", IconGlyph::Close)
                    .palette(p)
                    .box_size(22.0)
                    .icon_size(14.0)
                    .ghost()
                    .tooltip(strings.tooltip_close)
                    .on_click(cx.listener(move |this, _, _window, cx| {
                        let cb = on_close_dismiss.clone();
                        this.motion.dispatch_terminal(move |cx| cb(cx), cx);
                    })),
            )
    }

    fn render_menu_icon_picker(
        &self,
        cfg: MenuButtonIconConfig,
        accent: gpui::Hsla,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = self.palette;
        let mut icon_row = div()
            .w_full()
            .h(px(32.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(6.0));
        for icon_opt in MenuButtonIcon::ALL {
            let selected = cfg.icon == icon_opt;
            let on_select = self.callbacks.set_menu_icon.clone();
            let btn_key = icon_opt.config_key();
            let btn_id = ElementId::Name(SharedString::from(format!("widget-menu-icon-{btn_key}")));
            let preview_id = SharedString::from(format!("widget-picker-{btn_key}"));
            let preview_cfg = MenuButtonIconConfig {
                icon: icon_opt,
                logo_color: cfg.logo_color,
                logo_chevron: false,
            };
            let on_click_opt = (!selected).then(|| {
                cx.listener(move |this, _, _window, cx| {
                    if !this.motion.can_accept_input() {
                        return;
                    }
                    if let ToolbarWidgetSettingsState::Menu(ref mut cur) = this.settings {
                        cur.icon = icon_opt;
                    }
                    cx.notify();
                    if let Some(ref cb) = on_select {
                        let cb = cb.clone();
                        this.motion.dispatch_live(move |cx| cb(icon_opt, cx), cx);
                    }
                })
            });
            icon_row = icon_row.child(
                InteractiveMotion::new(btn_id.clone(), move |frame| {
                    let rest_bg = lerp_hsla(p.popup_bg, p.text_strong, 0.055);
                    let hover_bg = lerp_hsla(rest_bg, p.popup_item_hover_bg, frame.hover);
                    let active_bg = p.accent_bg.opacity(0.22);
                    let bg = lerp_hsla(hover_bg, active_bg, frame.active);
                    let rest_border = lerp_hsla(p.popup_border, p.text_strong, 0.12);
                    let hover_border = lerp_hsla(rest_border, accent, frame.hover * 0.5);
                    let border = lerp_hsla(hover_border, accent, frame.active);
                    let fg = lerp_hsla(
                        lerp_hsla(p.text_primary, p.text_strong, frame.hover),
                        p.text_strong,
                        frame.active,
                    );
                    #[cfg(test)]
                    let btn_debug_sel = format!("widget-menu-icon-{btn_key}");
                    let mut el = div()
                        .id(btn_id)
                        .flex_1()
                        .h(px(30.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(border)
                        .bg(bg)
                        .text_color(fg)
                        .cursor_default()
                        .child(render_menu_button_content(preview_id, preview_cfg, 15.0));
                    #[cfg(test)]
                    {
                        el = el.debug_selector(move || btn_debug_sel.clone());
                    }
                    if let Some(on_click) = on_click_opt {
                        el = el.on_click(on_click);
                    }
                    el
                })
                .active(selected)
                .pressable(false),
            );
        }
        icon_row
    }

    fn render_menu_logo_options(
        &self,
        cfg: MenuButtonIconConfig,
        phase: f32,
        content_opacity: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = self.palette;
        let strings = self.language.strings();
        let on_color = self.callbacks.set_menu_logo_color.clone();
        let on_chevron = self.callbacks.set_menu_logo_chevron.clone();
        let on_color_click = cx.listener(move |this, _, _window, cx| {
            if !this.motion.can_accept_input() {
                return;
            }
            if let ToolbarWidgetSettingsState::Menu(ref mut cur) = this.settings {
                let next = !cur.logo_color;
                cur.logo_color = next;
                cx.notify();
                if let Some(ref cb) = on_color {
                    let cb = cb.clone();
                    this.motion.dispatch_live(move |cx| cb(next, cx), cx);
                }
            }
        });
        let on_chevron_click = cx.listener(move |this, _, _window, cx| {
            if !this.motion.can_accept_input() {
                return;
            }
            if let ToolbarWidgetSettingsState::Menu(ref mut cur) = this.settings {
                let next = !cur.logo_chevron;
                cur.logo_chevron = next;
                cx.notify();
                if let Some(ref cb) = on_chevron {
                    let cb = cb.clone();
                    this.motion.dispatch_live(move |cx| cb(next, cx), cx);
                }
            }
        });
        let h_px = (LOGO_OPTIONS_ROW_HEIGHT_PX * phase).max(0.0);
        div()
            .w_full()
            .h(px(h_px))
            .overflow_hidden()
            .opacity(content_opacity)
            .child(
                div()
                    .w_full()
                    .pt(px(8.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .child(render_logo_option_pill(
                        "widget-menu-logo-color-row",
                        "widget-menu-logo-color",
                        cfg.logo_color,
                        strings.toolbar_customize_menu_logo_color,
                        &p,
                        on_color_click,
                    ))
                    .child(render_logo_option_pill(
                        "widget-menu-logo-chevron-row",
                        "widget-menu-logo-chevron",
                        cfg.logo_chevron,
                        strings.toolbar_customize_menu_logo_chevron,
                        &p,
                        on_chevron_click,
                    )),
            )
    }

    fn render_hide_when_empty_row(
        &self,
        is_downloads: bool,
        checked: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let strings = self.language.strings();
        let on_toggle = self.callbacks.toggle_hide_when_empty.clone();
        let (row_id, checkbox_id, label) = if is_downloads {
            (
                "widget-downloads-hide-empty-row",
                "widget-downloads-hide-empty",
                strings.widget_popover_hide_downloads_when_empty,
            )
        } else {
            (
                "widget-nav-hide-empty-row",
                "widget-nav-hide-empty",
                strings.nav_menu_hide_when_empty,
            )
        };
        let on_click = cx.listener(move |this, _, _window, cx| {
            if !this.motion.can_accept_input() {
                return;
            }
            match this.settings {
                ToolbarWidgetSettingsState::NavHideWhenEmpty(ref mut cur)
                | ToolbarWidgetSettingsState::DownloadsHideWhenEmpty(ref mut cur) => {
                    *cur = !*cur;
                }
                _ => {}
            }
            cx.notify();
            if let Some(ref cb) = on_toggle {
                let cb = cb.clone();
                this.motion.dispatch_live(move |cx| cb(cx), cx);
            }
        });
        render_checkbox_setting_row(row_id, checkbox_id, checked, label, &self.palette, on_click)
    }

    fn render_tab_audio_position_group(
        &self,
        selected_pos: TabAudioIconPosition,
        accent: gpui::Hsla,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = self.palette;
        let audio_order = [
            TabAudioIconPosition::RightOfSiteIcon,
            TabAudioIconPosition::LeftOfCloseButton,
        ];
        let mut group = div()
            .w_full()
            .p(px(2.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(lerp_hsla(p.popup_border, p.text_strong, 0.10))
            .bg(lerp_hsla(p.popup_bg, p.text_strong, 0.04))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(2.0));
        for candidate in audio_order {
            let selected = candidate == selected_pos;
            let on_select = self.callbacks.set_tab_audio_icon_position.clone();
            let opt_id = ElementId::Name(SharedString::from(format!(
                "widget-tab-audio-pos-{}",
                candidate.config_key()
            )));
            let label = tab_audio_icon_position_label(candidate, self.language);
            let on_click_opt = (!selected).then(|| {
                cx.listener(move |this, _, _window, cx| {
                    if !this.motion.can_accept_input() {
                        return;
                    }
                    if let ToolbarWidgetSettingsState::TabStrip {
                        ref mut tab_audio_icon_position,
                        ..
                    } = this.settings
                    {
                        *tab_audio_icon_position = candidate;
                    }
                    cx.notify();
                    if let Some(ref cb) = on_select {
                        let cb = cb.clone();
                        this.motion.dispatch_live(move |cx| cb(candidate, cx), cx);
                    }
                })
            });
            group = group.child(
                InteractiveMotion::new(opt_id.clone(), move |frame| {
                    let hover_bg = p.popup_item_hover_bg.opacity(0.65 * frame.hover);
                    let active_bg = p.accent_bg.opacity(0.24);
                    let bg = lerp_hsla(hover_bg, active_bg, frame.active);
                    let border = accent.opacity(0.75 * frame.active);
                    let fg = lerp_hsla(
                        lerp_hsla(p.text_muted, p.text_strong, frame.hover),
                        p.text_strong,
                        frame.active,
                    );
                    let mut el = div()
                        .id(opt_id)
                        .flex_1()
                        .min_w_0()
                        .h(px(26.0))
                        .px(px(6.0))
                        .rounded(px(4.0))
                        .border_1()
                        .border_color(border)
                        .bg(bg)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(12.0))
                        .line_height(px(16.0))
                        .text_color(fg)
                        .cursor_default()
                        .child(div().min_w_0().truncate().child(UiLabel::new(label)));
                    if let Some(on_click) = on_click_opt {
                        el = el.on_click(on_click);
                    }
                    el
                })
                .active(selected)
                .pressable(false),
            );
        }
        group
    }

    fn make_tab_min_width_handler(
        &self,
        min_lower: u16,
        min_upper: u16,
        cx: &mut Context<Self>,
    ) -> SliderChangeHandler {
        let on_min_cb = self.callbacks.change_tab_min_width.clone();
        Rc::new(
            cx.listener(move |this, event: &SliderChangeEvent, _window, cx| {
                if !this.motion.can_accept_input() {
                    return;
                }
                let val = event.value.clamp(min_lower, min_upper);
                let is_dragging = event.is_dragging;
                if let ToolbarWidgetSettingsState::TabStrip {
                    ref mut tab_min_width,
                    ..
                } = this.settings
                {
                    *tab_min_width = if val <= min_lower {
                        TabMinWidth::Auto
                    } else if val >= min_upper {
                        TabMinWidth::Fixed
                    } else {
                        TabMinWidth::Px(val)
                    };
                }
                cx.notify();
                if let Some(ref cb) = on_min_cb {
                    let cb = cb.clone();
                    this.motion
                        .dispatch_live(move |cx| cb(val, is_dragging, cx), cx);
                }
            }),
        )
    }

    fn make_tab_max_width_handler(
        &self,
        min_lower: u16,
        max_lower: u16,
        cx: &mut Context<Self>,
    ) -> SliderChangeHandler {
        let on_max_cb = self.callbacks.change_tab_max_width.clone();
        Rc::new(
            cx.listener(move |this, event: &SliderChangeEvent, _window, cx| {
                if !this.motion.can_accept_input() {
                    return;
                }
                let val = event.value;
                let is_dragging = event.is_dragging;
                if let ToolbarWidgetSettingsState::TabStrip {
                    ref mut tab_min_width,
                    ref mut tab_max_width_px,
                    ..
                } = this.settings
                {
                    let clamped = val.clamp(max_lower, TAB_MAX_WIDTH_UPPER_PX);
                    *tab_max_width_px = clamped;
                    if let TabMinWidth::Px(cur_min) = *tab_min_width
                        && cur_min > clamped
                    {
                        *tab_min_width = if clamped <= min_lower {
                            TabMinWidth::Auto
                        } else {
                            TabMinWidth::Px(clamped)
                        };
                    }
                }
                cx.notify();
                if let Some(ref cb) = on_max_cb {
                    let cb = cb.clone();
                    this.motion
                        .dispatch_live(move |cx| cb(val, is_dragging, cx), cx);
                }
            }),
        )
    }

    fn render_tab_width_slider_section(
        &self,
        title: &'static str,
        readout: String,
        slider: Slider,
    ) -> impl IntoElement {
        let p = self.palette;
        div()
            .w_full()
            .pt(px(6.0))
            .px(px(6.0))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .line_height(px(16.0))
                            .text_color(p.text_muted)
                            .child(UiLabel::new(title)),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .line_height(px(16.0))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(p.text_strong)
                            .child(UiLabel::new(readout)),
                    ),
            )
            .child(slider)
    }

    fn render_tab_width_sliders(
        &self,
        tab_min_width_lower_px: u16,
        tab_min_width: TabMinWidth,
        tab_max_width_px: u16,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = self.palette;
        let strings = self.language.strings();
        let min_lower =
            tab_min_width_lower_px.clamp(TAB_MIN_WIDTH_LOWER_PX, TAB_MAX_WIDTH_UPPER_PX);
        let max_lower = min_lower.max(TAB_MAX_WIDTH_LOWER_PX);
        let shown_max_width_px = tab_max_width_px.clamp(max_lower, TAB_MAX_WIDTH_UPPER_PX);
        let min_upper = shown_max_width_px.clamp(min_lower, TAB_MIN_WIDTH_UPPER_PX);
        let shown_min_width_px = tab_min_width
            .resolve_px(min_lower, shown_max_width_px)
            .clamp(min_lower, min_upper);

        let max_readout = format_slider_readout_with_bounds(
            shown_max_width_px,
            max_lower,
            TAB_MAX_WIDTH_UPPER_PX,
            Some(strings.settings_px_unit),
            Some(strings.settings_tab_min_width_auto),
            None,
        );
        let min_readout = if min_upper <= min_lower || tab_min_width == TabMinWidth::Auto {
            strings.settings_tab_min_width_auto.to_string()
        } else if tab_min_width == TabMinWidth::Fixed {
            strings.settings_tab_min_width_fixed.to_string()
        } else {
            format!("{shown_min_width_px} {}", strings.settings_px_unit)
        };

        let max_slider = Slider::new(
            "widget-tab-max-width-slider",
            shown_max_width_px,
            max_lower,
            TAB_MAX_WIDTH_UPPER_PX,
        )
        .step(TAB_WIDTH_SLIDER_STEP_PX)
        .track_width(TAB_STRIP_SLIDER_TRACK_WIDTH_PX)
        .hide_readout(true)
        .palette(p)
        .on_change(self.make_tab_max_width_handler(min_lower, max_lower, cx));

        let min_slider = Slider::new(
            "widget-tab-min-width-slider",
            shown_min_width_px,
            min_lower,
            min_upper,
        )
        .step(TAB_WIDTH_SLIDER_STEP_PX)
        .track_width(TAB_STRIP_SLIDER_TRACK_WIDTH_PX)
        .hide_readout(true)
        .disabled(min_upper <= min_lower)
        .palette(p)
        .on_change(self.make_tab_min_width_handler(min_lower, min_upper, cx));

        div()
            .w_full()
            .flex()
            .flex_col()
            .child(self.render_tab_width_slider_section(
                strings.settings_tab_max_width_title,
                max_readout,
                max_slider,
            ))
            .child(self.render_tab_width_slider_section(
                strings.settings_tab_min_width_title,
                min_readout,
                min_slider,
            ))
    }

    fn render_tab_new_button_label_row(
        &self,
        checked: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let strings = self.language.strings();
        let on_toggle = self.callbacks.toggle_new_tab_show_label.clone();
        let on_click = cx.listener(move |this, _, _window, cx| {
            if !this.motion.can_accept_input() {
                return;
            }
            if let ToolbarWidgetSettingsState::TabStrip {
                ref mut show_new_tab_label,
                ..
            } = this.settings
            {
                *show_new_tab_label = !*show_new_tab_label;
            }
            cx.notify();
            if let Some(ref cb) = on_toggle {
                let cb = cb.clone();
                this.motion.dispatch_live(move |cx| cb(cx), cx);
            }
        });
        div()
            .w_full()
            .pt(px(8.0))
            .child(render_checkbox_setting_row(
                "widget-tab-new-tab-label-row",
                "widget-tab-new-tab-label",
                checked,
                strings.widget_popover_new_tab_show_label,
                &self.palette,
                on_click,
            ))
    }

    fn bookmarks_folder_picker_target_height(&self) -> f32 {
        let ToolbarWidgetSettingsState::BookmarksBar { ref folders, .. } = self.settings else {
            return 0.0;
        };
        let rows = folders.len().clamp(1, BOOKMARKS_FOLDER_MAX_VISIBLE_ROWS);
        let rows_f = vetra_core::num::usize_to_f32(rows);
        rows_f * BOOKMARKS_FOLDER_ROW_HEIGHT_PX + BOOKMARKS_FOLDER_LIST_CHROME_PX
    }

    fn render_bookmarks_bar_display_group(
        &self,
        selected_mode: BookmarksBarDisplayMode,
        accent: gpui::Hsla,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = self.palette;
        let strings = self.language.strings();
        let mut group = div()
            .w_full()
            .p(px(2.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(lerp_hsla(p.popup_border, p.text_strong, 0.10))
            .bg(lerp_hsla(p.popup_bg, p.text_strong, 0.04))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(2.0));
        for candidate in BookmarksBarDisplayMode::ALL {
            let selected = candidate == selected_mode;
            let on_select = self.callbacks.set_bookmarks_bar_display.clone();
            let opt_id = ElementId::Name(SharedString::from(format!(
                "widget-bookmarks-display-{}",
                candidate.config_key()
            )));
            let label = match candidate {
                BookmarksBarDisplayMode::IconAndTitle => {
                    strings.bookmarks_bar_display_icon_and_title
                }
                BookmarksBarDisplayMode::IconOnly => strings.bookmarks_bar_display_icon_only,
            };
            let on_click_opt = (!selected).then(|| {
                cx.listener(move |this, _, _window, cx| {
                    if !this.motion.can_accept_input() {
                        return;
                    }
                    if let ToolbarWidgetSettingsState::BookmarksBar {
                        ref mut display_mode,
                        ..
                    } = this.settings
                    {
                        *display_mode = candidate;
                    }
                    cx.notify();
                    if let Some(ref cb) = on_select {
                        let cb = cb.clone();
                        this.motion.dispatch_live(move |cx| cb(candidate, cx), cx);
                    }
                })
            });
            group = group.child(
                InteractiveMotion::new(opt_id.clone(), move |frame| {
                    let hover_bg = p.popup_item_hover_bg.opacity(0.65 * frame.hover);
                    let active_bg = p.accent_bg.opacity(0.24);
                    let bg = lerp_hsla(hover_bg, active_bg, frame.active);
                    let border = accent.opacity(0.75 * frame.active);
                    let fg = lerp_hsla(
                        lerp_hsla(p.text_muted, p.text_strong, frame.hover),
                        p.text_strong,
                        frame.active,
                    );
                    let opt_sel = format!("widget-bookmarks-display-{}", candidate.config_key());
                    let mut el = div()
                        .id(opt_id)
                        .flex_1()
                        .min_w_0()
                        .h(px(26.0))
                        .px(px(6.0))
                        .rounded(px(4.0))
                        .border_1()
                        .border_color(border)
                        .bg(bg)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(12.0))
                        .line_height(px(16.0))
                        .text_color(fg)
                        .cursor_default()
                        .child(div().min_w_0().truncate().child(UiLabel::new(label)));
                    #[cfg(test)]
                    {
                        el = el.debug_selector(move || opt_sel.clone());
                    }
                    #[cfg(not(test))]
                    let _ = opt_sel;
                    if let Some(on_click) = on_click_opt {
                        el = el.on_click(on_click);
                    }
                    el
                })
                .active(selected)
                .pressable(false),
            );
        }
        group
    }

    fn select_bookmarks_folder_option(&mut self, opt_id: BookmarkId, cx: &mut Context<Self>) {
        if !self.motion.can_accept_input() {
            return;
        }
        if let ToolbarWidgetSettingsState::BookmarksBar {
            ref mut folder_id, ..
        } = self.settings
        {
            *folder_id = opt_id;
        }
        self.bookmarks_folder_open = false;
        cx.notify();
        if let Some(ref cb) = self.callbacks.set_bookmarks_bar_folder {
            let cb = cb.clone();
            self.motion.dispatch_live(move |cx| cb(opt_id, cx), cx);
        }
    }

    fn render_bookmarks_folder_option_row(
        &self,
        opt: &BookmarkFolderOption,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = self.palette;
        let opt_id = opt.id;
        let indent = vetra_core::num::usize_to_f32(opt.depth.min(6)) * 12.0;
        let title = opt.title.clone();
        let row_id = ElementId::Name(SharedString::from(format!(
            "widget-bookmarks-folder-opt-{}",
            opt_id.0
        )));
        let on_click = cx.listener(move |this, _, _window, cx| {
            this.select_bookmarks_folder_option(opt_id, cx);
        });
        let opt_sel = format!("widget-bookmarks-folder-opt-{}", opt_id.0);
        InteractiveMotion::new(row_id.clone(), move |frame| {
            let hover_bg = p.popup_item_hover_bg.opacity(0.8 * frame.hover);
            let active_bg = p.accent_bg.opacity(0.22);
            let bg = apply_press_tint(
                lerp_hsla(hover_bg, active_bg, frame.active),
                frame.press * 0.6,
            );
            let fg = lerp_hsla(
                lerp_hsla(p.text_primary, p.text_strong, frame.hover),
                p.text_strong,
                frame.active,
            );
            #[cfg_attr(
                not(test),
                expect(
                    unused_mut,
                    reason = "mutated only in #[cfg(test)] to attach debug selectors"
                )
            )]
            let mut row = div()
                .id(row_id)
                .w_full()
                .h(px(BOOKMARKS_FOLDER_ROW_HEIGHT_PX))
                .pl(px(6.0 + indent))
                .pr(px(6.0))
                .rounded(px(5.0))
                .bg(bg)
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .text_color(fg)
                .cursor_default()
                .on_click(on_click)
                .child(
                    div()
                        .w(px(14.0))
                        .h(px(14.0))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(p.text_muted)
                        .child(VectorIcon::new(IconGlyph::Folder).size(13.0)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.0))
                        .line_height(px(16.0))
                        .truncate()
                        .child(UiLabel::new(title)),
                )
                .when(selected, |el| {
                    el.child(
                        div()
                            .w(px(14.0))
                            .h(px(14.0))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(p.accent_border)
                            .child(VectorIcon::new(IconGlyph::Check).size(12.0)),
                    )
                });
            #[cfg(test)]
            {
                row = row.debug_selector(move || opt_sel.clone());
            }
            #[cfg(not(test))]
            let _ = opt_sel;
            row
        })
        .active(selected)
    }

    fn render_bookmarks_bar_folder_picker(
        &self,
        folder_id: BookmarkId,
        folders: &[BookmarkFolderOption],
        phase: f32,
        content_opacity: f32,
        target_height: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = self.palette;
        let overlay = system_prefers_overlay_scrollbars();
        let needs_scroll = folders.len() > BOOKMARKS_FOLDER_MAX_VISIBLE_ROWS;
        let inner_max_h = (target_height - 6.0).max(BOOKMARKS_FOLDER_ROW_HEIGHT_PX);
        let mut list = div()
            .id("widget-bookmarks-folder-list")
            .w_full()
            .max_h(px(inner_max_h))
            .overflow_y_scroll()
            .track_scroll(&self.bookmarks_folder_scroll)
            .p(px(3.0))
            .when(needs_scroll && !overlay, |el| {
                el.pr(px(FLUENT_SCROLLBAR_THICKNESS_PX + 3.0))
            })
            .flex()
            .flex_col()
            .gap(px(1.0));
        for opt in folders {
            list =
                list.child(self.render_bookmarks_folder_option_row(opt, opt.id == folder_id, cx));
        }

        let current_h = (target_height * phase).max(0.0);
        div()
            .w_full()
            .h(px(current_h))
            .overflow_hidden()
            .opacity(content_opacity)
            .child(
                div().w_full().pt(px(4.0)).child(
                    div()
                        .relative()
                        .w_full()
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(lerp_hsla(p.popup_border, p.text_strong, 0.10))
                        .bg(lerp_hsla(p.popup_bg, p.text_strong, 0.035))
                        .overflow_hidden()
                        .child(list)
                        .when(needs_scroll, |el| {
                            el.child(
                                VerticalScrollbar::new(
                                    "widget-bookmarks-folder-scrollbar",
                                    self.bookmarks_folder_scroll.clone(),
                                )
                                .smooth_scroll(self.bookmarks_folder_smooth_scroll.clone())
                                .palette(p)
                                .overlay(overlay),
                            )
                        }),
                ),
            )
    }

    fn render_bookmarks_folder_trigger(
        &self,
        selected_label: String,
        accent: gpui::Hsla,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = self.palette;
        let folder_open = self.bookmarks_folder_open;
        let on_toggle_picker = cx.listener(|this, _, _window, cx| {
            if !this.motion.can_accept_input() {
                return;
            }
            this.bookmarks_folder_open = !this.bookmarks_folder_open;
            cx.notify();
        });
        InteractiveMotion::new("widget-bookmarks-folder-trigger", move |frame| {
            let base_bg = lerp_hsla(p.popup_bg, p.text_strong, 0.045);
            let hover_bg = lerp_hsla(base_bg, p.popup_item_hover_bg, 0.65 * frame.hover);
            let bg = apply_press_tint(hover_bg, frame.press * 0.5);
            let border = lerp_hsla(
                lerp_hsla(p.popup_border, p.text_strong, 0.12),
                accent,
                0.65 * frame.active,
            );
            #[cfg_attr(
                not(test),
                expect(
                    unused_mut,
                    reason = "mutated only in #[cfg(test)] to attach debug selectors"
                )
            )]
            let mut trigger = div()
                .id("widget-bookmarks-folder-trigger")
                .w_full()
                .h(px(28.0))
                .px(px(8.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(border)
                .bg(bg)
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .text_color(p.text_strong)
                .cursor_default()
                .on_click(on_toggle_picker)
                .child(
                    div()
                        .w(px(14.0))
                        .h(px(14.0))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(p.text_muted)
                        .child(VectorIcon::new(IconGlyph::Folder).size(13.0)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.0))
                        .line_height(px(16.0))
                        .truncate()
                        .child(UiLabel::new(selected_label)),
                )
                .child(
                    div()
                        .w(px(14.0))
                        .h(px(14.0))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(p.text_muted)
                        .child(
                            VectorIcon::new(if folder_open {
                                IconGlyph::ChevronUp
                            } else {
                                IconGlyph::ChevronDown
                            })
                            .size(13.0),
                        ),
                );
            #[cfg(test)]
            {
                trigger = trigger.debug_selector(|| "widget-bookmarks-folder-trigger".to_string());
            }
            trigger
        })
        .active(folder_open)
    }

    fn render_bookmarks_bar_settings(
        &self,
        accent: gpui::Hsla,
        folder_frame: Option<crate::motion::CollapseFrame>,
        folder_target_h: f32,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let ToolbarWidgetSettingsState::BookmarksBar {
            folder_id,
            ref folders,
            display_mode,
            hide_when_empty,
        } = self.settings
        else {
            return None;
        };
        let p = self.palette;
        let strings = self.language.strings();
        let selected_label = folders.iter().find(|f| f.id == folder_id).map_or_else(
            || strings.bookmarks_root_folder.to_string(),
            |f| f.title.clone(),
        );
        let on_toggle_empty = self.callbacks.toggle_hide_when_empty.clone();
        let on_hide_empty_click = cx.listener(move |this, _, _window, cx| {
            if !this.motion.can_accept_input() {
                return;
            }
            if let ToolbarWidgetSettingsState::BookmarksBar {
                ref mut hide_when_empty,
                ..
            } = this.settings
            {
                *hide_when_empty = !*hide_when_empty;
            }
            cx.notify();
            if let Some(ref cb) = on_toggle_empty {
                let cb = cb.clone();
                this.motion.dispatch_live(move |cx| cb(cx), cx);
            }
        });

        let mut section = div().w_full().flex().flex_col().child(
            div()
                .w_full()
                .px(px(6.0))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .line_height(px(16.0))
                        .text_color(p.text_muted)
                        .child(UiLabel::new(strings.bookmarks_bar_widget_folder)),
                )
                .child(self.render_bookmarks_folder_trigger(selected_label, accent, cx)),
        );
        if let Some(frame) = folder_frame
            && frame.should_render
        {
            section = section.child(div().w_full().px(px(6.0)).child(
                self.render_bookmarks_bar_folder_picker(
                    folder_id,
                    folders,
                    frame.phase,
                    frame.content_opacity,
                    folder_target_h,
                    cx,
                ),
            ));
        }
        section = section
            .child(
                div()
                    .w_full()
                    .pt(px(8.0))
                    .px(px(6.0))
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .line_height(px(16.0))
                            .text_color(p.text_muted)
                            .child(UiLabel::new(strings.bookmarks_bar_widget_display)),
                    )
                    .child(self.render_bookmarks_bar_display_group(display_mode, accent, cx)),
            )
            .child(
                div()
                    .w_full()
                    .pt(px(8.0))
                    .child(render_checkbox_setting_row(
                        "widget-bookmarks-hide-empty-row",
                        "widget-bookmarks-hide-empty",
                        hide_when_empty,
                        strings.bookmarks_bar_hide_when_empty,
                        &p,
                        on_hide_empty_click,
                    )),
            );
        Some(section)
    }

    fn render_tab_strip_settings(
        &self,
        accent: gpui::Hsla,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let ToolbarWidgetSettingsState::TabStrip {
            is_vertical,
            tab_min_width_lower_px,
            tab_min_width,
            tab_max_width_px,
            tab_audio_icon_position,
            show_new_tab_label,
        } = self.settings
        else {
            return None;
        };
        let p = self.palette;
        let strings = self.language.strings();

        Some(
            div()
                .w_full()
                .flex()
                .flex_col()
                .child(self.render_tab_width_sliders(
                    tab_min_width_lower_px,
                    tab_min_width,
                    tab_max_width_px,
                    cx,
                ))
                .child(
                    div()
                        .w_full()
                        .pt(px(8.0))
                        .px(px(6.0))
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .line_height(px(16.0))
                                .text_color(p.text_muted)
                                .child(UiLabel::new(
                                    strings.settings_tab_audio_icon_position_title,
                                )),
                        )
                        .child(self.render_tab_audio_position_group(
                            tab_audio_icon_position,
                            accent,
                            cx,
                        )),
                )
                .when(is_vertical, |el| {
                    el.child(self.render_tab_new_button_label_row(show_new_tab_label, cx))
                }),
        )
    }

    fn render_remove_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let strings = self.language.strings();
        let on_remove = self.callbacks.remove.clone();
        let on_remove_click = cx.listener(move |this, _, _window, cx| {
            let cb = on_remove.clone();
            this.motion.dispatch_terminal(move |cx| cb(cx), cx);
        });
        div()
            .w_full()
            .flex()
            .justify_start()
            .child(InteractiveMotion::new(
                "widget-popover-remove",
                move |frame| {
                    let hover_bg = p.danger_bg.opacity(0.85 * frame.hover);
                    let bg = apply_press_tint(hover_bg, frame.press);
                    let fg = lerp_hsla(p.text_primary, p.text_strong, frame.hover);
                    #[cfg_attr(
                        not(test),
                        expect(
                            unused_mut,
                            reason = "mutated only in #[cfg(test)] to attach debug selectors"
                        )
                    )]
                    let mut remove_el = div()
                        .id("widget-popover-remove")
                        .h(px(28.0))
                        .px(px(10.0))
                        .rounded(px(6.0))
                        .bg(bg)
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(7.0))
                        .text_color(fg)
                        .cursor_default()
                        .on_click(on_remove_click)
                        .child(
                            div()
                                .w(px(14.0))
                                .h(px(14.0))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(VectorIcon::new(IconGlyph::Trash2).size(13.0)),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .line_height(px(18.0))
                                .whitespace_nowrap()
                                .child(UiLabel::new(strings.menu_remove_toolbar_item)),
                        );
                    #[cfg(test)]
                    {
                        remove_el =
                            remove_el.debug_selector(|| "widget-popover-remove".to_string());
                    }
                    remove_el
                },
            ))
    }
    fn step_popover_collapse_animations(
        &mut self,
        now: Instant,
        reduce_motion: bool,
        window: &mut Window,
    ) -> (
        Option<crate::motion::CollapseFrame>,
        Option<crate::motion::CollapseFrame>,
        f32,
    ) {
        let logo_collapse_frame = if let ToolbarWidgetSettingsState::Menu(cfg) = self.settings {
            let open = cfg.icon == MenuButtonIcon::Logo;
            let frame = self.logo_options_collapse.step(
                open,
                Some(LOGO_OPTIONS_ROW_HEIGHT_PX),
                now,
                reduce_motion,
            );
            let width = toolbar_widget_popover_width(self.item);
            let current_h = (128.0 + LOGO_OPTIONS_ROW_HEIGHT_PX * frame.phase).round();
            self.motion.set_logical_size(width, current_h);
            if !frame.settled {
                window.request_animation_frame();
            }
            Some(frame)
        } else {
            None
        };

        let bookmarks_folder_target_h = self.bookmarks_folder_picker_target_height();
        let bookmarks_folder_frame = if matches!(
            self.settings,
            ToolbarWidgetSettingsState::BookmarksBar { .. }
        ) {
            let frame = self.bookmarks_folder_collapse.step(
                self.bookmarks_folder_open,
                Some(bookmarks_folder_target_h),
                now,
                reduce_motion,
            );
            let width = toolbar_widget_popover_width(self.item);
            let current_h = (BOOKMARKS_BAR_POPOVER_BASE_HEIGHT_PX
                + bookmarks_folder_target_h * frame.phase)
                .round();
            self.motion.set_logical_size(width, current_h);
            if !frame.settled {
                window.request_animation_frame();
            }
            Some(frame)
        } else {
            None
        };
        (
            logo_collapse_frame,
            bookmarks_folder_frame,
            bookmarks_folder_target_h,
        )
    }
}

impl Render for ToolbarWidgetPopoverView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        let now = Instant::now();
        let reduce_motion = !self.animations_enabled || cx.reduce_motion();
        let (logo_collapse_frame, bookmarks_folder_frame, bookmarks_folder_target_h) =
            self.step_popover_collapse_animations(now, reduce_motion, window);

        self.motion.step_motion(window, cx);
        let p = self.palette;
        let closing = self.motion.is_closing();
        let opacity = self.motion.opacity();
        let accent: gpui::Hsla = gpui::rgba(0x60_a5_fa_ff).into();
        let on_dismiss = self.callbacks.dismiss.clone();
        let make_divider = || div().w_full().h(px(1.0)).my(px(6.0)).bg(p.popup_border);

        let mut content = div()
            .id("toolbar-widget-popover")
            .track_focus(&self.focus_handle)
            .on_key_down(
                cx.listener(move |_this, event: &KeyDownEvent, _window, cx| {
                    if !closing && event.keystroke.key.eq_ignore_ascii_case("escape") {
                        on_dismiss(cx);
                        cx.stop_propagation();
                    }
                }),
            )
            .size_full()
            .rounded(px(8.0))
            .border_1()
            .border_color(p.popup_border)
            .bg(p.popup_bg)
            .p(px(8.0))
            .flex()
            .flex_col()
            .child(self.render_header(cx))
            .child(make_divider());

        match &self.settings {
            ToolbarWidgetSettingsState::Menu(cfg) => {
                let cfg = *cfg;
                content = content.child(self.render_menu_icon_picker(cfg, accent, cx));
                if let Some(frame) = logo_collapse_frame
                    && frame.should_render
                {
                    content = content.child(self.render_menu_logo_options(
                        cfg,
                        frame.phase,
                        frame.content_opacity,
                        cx,
                    ));
                }
                content = content.child(make_divider());
            }
            ToolbarWidgetSettingsState::NavHideWhenEmpty(checked) => {
                content = content
                    .child(self.render_hide_when_empty_row(false, *checked, cx))
                    .child(make_divider());
            }
            ToolbarWidgetSettingsState::DownloadsHideWhenEmpty(checked) => {
                content = content
                    .child(self.render_hide_when_empty_row(true, *checked, cx))
                    .child(make_divider());
            }
            ToolbarWidgetSettingsState::BookmarksBar { .. } => {
                if let Some(section) = self.render_bookmarks_bar_settings(
                    accent,
                    bookmarks_folder_frame,
                    bookmarks_folder_target_h,
                    cx,
                ) {
                    content = content.child(section).child(make_divider());
                }
            }
            ToolbarWidgetSettingsState::TabStrip { .. } => {
                if let Some(section) = self.render_tab_strip_settings(accent, cx) {
                    content = content.child(section).child(make_divider());
                }
            }
            ToolbarWidgetSettingsState::None => {}
        }

        div()
            .size_full()
            .opacity(opacity)
            .child(content.child(self.render_remove_row(cx)))
    }
}

fn render_checkbox_setting_row(
    row_id: &'static str,
    checkbox_id: &'static str,
    checked: bool,
    label: &'static str,
    p: &UiPalette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let p = *p;
    div()
        .w_full()
        .min_w_0()
        .flex()
        .justify_start()
        .child(InteractiveMotion::new(row_id, move |frame| {
            let hover_bg = p.popup_item_hover_bg.opacity(0.75 * frame.hover);
            let bg = apply_press_tint(hover_bg, frame.press * 0.65);
            let fg = lerp_hsla(p.text_primary, p.text_strong, frame.hover);
            #[cfg_attr(
                not(test),
                expect(
                    unused_mut,
                    reason = "mutated only in #[cfg(test)] to attach debug selectors"
                )
            )]
            let mut row_el = div()
                .id(row_id)
                .max_w_full()
                .h(px(30.0))
                .pl(px(6.0))
                .pr(px(10.0))
                .rounded(px(6.0))
                .bg(bg)
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .cursor_default()
                .on_click(on_click)
                .child(Checkbox::new(checkbox_id, checked).palette(p))
                .child(
                    div()
                        .min_w_0()
                        .text_size(px(13.0))
                        .line_height(px(18.0))
                        .text_color(fg)
                        .truncate()
                        .child(UiLabel::new(label)),
                );
            #[cfg(test)]
            {
                row_el = row_el.debug_selector(move || row_id.to_string());
            }
            row_el
        }))
}
