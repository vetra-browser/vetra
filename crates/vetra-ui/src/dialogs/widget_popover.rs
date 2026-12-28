use gpui::{
    App, Context, ElementId, FocusHandle, IntoElement, KeyDownEvent, Render, SharedString, Window,
    div, prelude::*, px,
};
use std::rc::Rc;
use std::time::Instant;
use vetra_core::{
    Language, MenuButtonIcon, TAB_MAX_WIDTH_LOWER_PX, TAB_MAX_WIDTH_UPPER_PX,
    TAB_MIN_WIDTH_LOWER_PX, TAB_MIN_WIDTH_UPPER_PX, TabAudioIconPosition, TabMinWidth, ToolbarItem,
};

use super::customize::{
    MenuButtonIconConfig, render_logo_option_pill, render_menu_button_content, toolbar_item_icon,
    toolbar_item_label,
};
use super::popup_motion::{PopupAppCallback, PopupWindowMotion};
use crate::motion::{CollapseMotionState, InteractiveMotion, apply_press_tint, lerp_hsla};
use crate::pages::tab_audio_icon_position_label;
use crate::widgets::{
    Checkbox, IconButton, IconGlyph, Slider, SliderChangeEvent, UiLabel, UiPalette, VectorIcon,
    format_slider_readout_with_bounds, sync_window_hover_state,
};

pub const WIDGET_POPOVER_GAP_BELOW_ITEM_PX: f32 = 6.0;
const WIDGET_POPOVER_SLIDE_OFFSET_PX: f32 = 6.0;

const LOGO_OPTIONS_ROW_HEIGHT_PX: f32 = 32.0;
const TAB_WIDTH_SLIDER_STEP_PX: u16 = 10;
const TAB_STRIP_POPOVER_WIDTH_PX: f32 = 340.0;
const TAB_STRIP_SLIDER_TRACK_WIDTH_PX: f32 = 310.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarWidgetSettingsState {
    Menu(MenuButtonIconConfig),
    NavHideWhenEmpty(bool),
    DownloadsHideWhenEmpty(bool),
    TabStrip {
        auto_hide_tabs: bool,
        tab_min_width_lower_px: u16,
        tab_min_width: TabMinWidth,
        tab_max_width_px: u16,
        tab_audio_icon_position: TabAudioIconPosition,
    },
    None,
}

type MenuIconCallback = Rc<dyn Fn(MenuButtonIcon, &mut App)>;
type BoolCallback = Rc<dyn Fn(bool, &mut App)>;
type SliderAppCallback = Rc<dyn Fn(u16, bool, &mut App)>;
type AudioIconPosCallback = Rc<dyn Fn(TabAudioIconPosition, &mut App)>;

pub struct ToolbarWidgetPopoverCallbacks {
    pub on_set_menu_icon: Option<MenuIconCallback>,
    pub on_set_menu_logo_color: Option<BoolCallback>,
    pub on_set_menu_logo_chevron: Option<BoolCallback>,
    pub on_toggle_hide_when_empty: Option<PopupAppCallback>,
    pub on_toggle_auto_hide_tabs: Option<PopupAppCallback>,
    pub on_change_tab_min_width: Option<SliderAppCallback>,
    pub on_change_tab_max_width: Option<SliderAppCallback>,
    pub on_set_tab_audio_icon_position: Option<AudioIconPosCallback>,
    pub on_remove: PopupAppCallback,
    pub on_dismiss: PopupAppCallback,
}

pub fn toolbar_widget_popover_width(item: ToolbarItem) -> f32 {
    match item {
        ToolbarItem::Menu => 232.0,
        ToolbarItem::Back | ToolbarItem::Forward | ToolbarItem::Downloads => 256.0,
        ToolbarItem::TabStrip => TAB_STRIP_POPOVER_WIDTH_PX,
        ToolbarItem::Reload
        | ToolbarItem::AddressBar
        | ToolbarItem::History
        | ToolbarItem::Spacer => 200.0,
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
        (ToolbarItem::TabStrip, _) => 286.0,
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
    motion: PopupWindowMotion,
    callbacks: ToolbarWidgetPopoverCallbacks,
}

impl ToolbarWidgetPopoverView {
    #[allow(clippy::too_many_arguments)]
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
        Self {
            focus_handle: cx.focus_handle(),
            palette: *palette,
            language,
            item,
            settings,
            logo_options_collapse: CollapseMotionState::new_fast(logo_open, Instant::now()),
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
        target_x_px: i32,
        target_y_px: i32,
        scale_factor: f32,
        cx: &mut Context<Self>,
    ) {
        self.motion
            .begin_enter(popup_hwnd, target_x_px, target_y_px, scale_factor, cx);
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
}

impl Render for ToolbarWidgetPopoverView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        let now = Instant::now();
        let reduce_motion = cx.reduce_motion();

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

        self.motion.step_motion(window, cx);
        let p = self.palette;
        let strings = self.language.strings();
        let closing = self.motion.is_closing();
        let opacity = self.motion.opacity();
        let accent: gpui::Hsla = gpui::rgba(0x60a5faff).into();
        let on_dismiss = self.callbacks.on_dismiss.clone();
        let on_close_dismiss = on_dismiss.clone();
        let on_remove = self.callbacks.on_remove.clone();

        let header = div()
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
            );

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
            .child(header)
            .child(make_divider());

        match self.settings {
            ToolbarWidgetSettingsState::Menu(cfg) => {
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
                    let on_select = self.callbacks.on_set_menu_icon.clone();
                    let btn_key = icon_opt.config_key();
                    let btn_id =
                        ElementId::Name(SharedString::from(format!("widget-menu-icon-{btn_key}")));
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

                content = content.child(icon_row);

                if let Some(frame) = logo_collapse_frame
                    && frame.should_render
                {
                    let on_color = self.callbacks.on_set_menu_logo_color.clone();
                    let on_chevron = self.callbacks.on_set_menu_logo_chevron.clone();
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
                    let h_px = (LOGO_OPTIONS_ROW_HEIGHT_PX * frame.phase).max(0.0);
                    content = content.child(
                        div()
                            .w_full()
                            .h(px(h_px))
                            .overflow_hidden()
                            .opacity(frame.content_opacity)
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
                            ),
                    );
                }
                content = content.child(make_divider());
            }
            ToolbarWidgetSettingsState::NavHideWhenEmpty(checked) => {
                let on_toggle = self.callbacks.on_toggle_hide_when_empty.clone();
                let on_click = cx.listener(move |this, _, _window, cx| {
                    if !this.motion.can_accept_input() {
                        return;
                    }
                    if let ToolbarWidgetSettingsState::NavHideWhenEmpty(ref mut cur) = this.settings
                    {
                        *cur = !*cur;
                    }
                    cx.notify();
                    if let Some(ref cb) = on_toggle {
                        let cb = cb.clone();
                        this.motion.dispatch_live(move |cx| cb(cx), cx);
                    }
                });
                content = content
                    .child(render_checkbox_setting_row(
                        "widget-nav-hide-empty-row",
                        "widget-nav-hide-empty",
                        checked,
                        strings.nav_menu_hide_when_empty,
                        &p,
                        on_click,
                    ))
                    .child(make_divider());
            }
            ToolbarWidgetSettingsState::DownloadsHideWhenEmpty(checked) => {
                let on_toggle = self.callbacks.on_toggle_hide_when_empty.clone();
                let on_click = cx.listener(move |this, _, _window, cx| {
                    if !this.motion.can_accept_input() {
                        return;
                    }
                    if let ToolbarWidgetSettingsState::DownloadsHideWhenEmpty(ref mut cur) =
                        this.settings
                    {
                        *cur = !*cur;
                    }
                    cx.notify();
                    if let Some(ref cb) = on_toggle {
                        let cb = cb.clone();
                        this.motion.dispatch_live(move |cx| cb(cx), cx);
                    }
                });
                content = content
                    .child(render_checkbox_setting_row(
                        "widget-downloads-hide-empty-row",
                        "widget-downloads-hide-empty",
                        checked,
                        strings.widget_popover_hide_downloads_when_empty,
                        &p,
                        on_click,
                    ))
                    .child(make_divider());
            }
            ToolbarWidgetSettingsState::TabStrip {
                auto_hide_tabs,
                tab_min_width_lower_px,
                tab_min_width,
                tab_max_width_px,
                tab_audio_icon_position,
            } => {
                let on_toggle = self.callbacks.on_toggle_auto_hide_tabs.clone();
                let on_click = cx.listener(move |this, _, _window, cx| {
                    if !this.motion.can_accept_input() {
                        return;
                    }
                    if let ToolbarWidgetSettingsState::TabStrip {
                        ref mut auto_hide_tabs,
                        ..
                    } = this.settings
                    {
                        *auto_hide_tabs = !*auto_hide_tabs;
                    }
                    cx.notify();
                    if let Some(ref cb) = on_toggle {
                        let cb = cb.clone();
                        this.motion.dispatch_live(move |cx| cb(cx), cx);
                    }
                });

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

                let on_min_cb = self.callbacks.on_change_tab_min_width.clone();
                let on_change_min = Rc::new(cx.listener(
                    move |this, event: &SliderChangeEvent, _window, cx| {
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
                    },
                ));

                let on_max_cb = self.callbacks.on_change_tab_max_width.clone();
                let on_change_max = Rc::new(cx.listener(
                    move |this, event: &SliderChangeEvent, _window, cx| {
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
                    },
                ));

                let audio_order = [
                    TabAudioIconPosition::RightOfSiteIcon,
                    TabAudioIconPosition::LeftOfCloseButton,
                ];
                let mut audio_segment_group = div()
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
                    let selected = candidate == tab_audio_icon_position;
                    let on_select = self.callbacks.on_set_tab_audio_icon_position.clone();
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
                    audio_segment_group = audio_segment_group.child(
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

                content = content
                    .child(render_checkbox_setting_row(
                        "widget-tabs-auto-hide-row",
                        "widget-tabs-auto-hide",
                        auto_hide_tabs,
                        strings.settings_auto_hide_tabs_title,
                        &p,
                        on_click,
                    ))
                    .child(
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
                                            .child(UiLabel::new(
                                                strings.settings_tab_max_width_title,
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .line_height(px(16.0))
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .text_color(p.text_strong)
                                            .child(UiLabel::new(max_readout)),
                                    ),
                            )
                            .child(
                                Slider::new(
                                    "widget-tab-max-width-slider",
                                    shown_max_width_px,
                                    max_lower,
                                    TAB_MAX_WIDTH_UPPER_PX,
                                )
                                .step(TAB_WIDTH_SLIDER_STEP_PX)
                                .track_width(TAB_STRIP_SLIDER_TRACK_WIDTH_PX)
                                .hide_readout(true)
                                .palette(p)
                                .on_change(on_change_max),
                            ),
                    )
                    .child(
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
                                            .child(UiLabel::new(
                                                strings.settings_tab_min_width_title,
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .line_height(px(16.0))
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .text_color(p.text_strong)
                                            .child(UiLabel::new(min_readout)),
                                    ),
                            )
                            .child(
                                Slider::new(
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
                                .on_change(on_change_min),
                            ),
                    )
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
                            .child(audio_segment_group),
                    )
                    .child(make_divider());
            }
            ToolbarWidgetSettingsState::None => {}
        }

        let on_remove_click = cx.listener(move |this, _, _window, cx| {
            let cb = on_remove.clone();
            this.motion.dispatch_terminal(move |cx| cb(cx), cx);
        });
        let remove_row = div()
            .w_full()
            .flex()
            .justify_start()
            .child(InteractiveMotion::new(
                "widget-popover-remove",
                move |frame| {
                    let hover_bg = p.danger_bg.opacity(0.85 * frame.hover);
                    let bg = apply_press_tint(hover_bg, frame.press);
                    let fg = lerp_hsla(p.text_primary, p.text_strong, frame.hover);
                    #[cfg_attr(not(test), allow(unused_mut))]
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
            ));

        div()
            .size_full()
            .opacity(opacity)
            .child(content.child(remove_row))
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
            #[cfg_attr(not(test), allow(unused_mut))]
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
