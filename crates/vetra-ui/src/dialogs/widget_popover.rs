use gpui::{
    App, Context, ElementId, FocusHandle, IntoElement, KeyDownEvent, Render, SharedString, Window,
    div, prelude::*, px,
};
use std::rc::Rc;
use std::time::Instant;
use vetra_core::{Language, MenuButtonIcon, ToolbarItem};

use super::customize::{
    MenuButtonIconConfig, render_logo_option_pill, render_menu_button_content, toolbar_item_icon,
    toolbar_item_label,
};
use super::popup_motion::{PopupAppCallback, PopupWindowMotion};
use crate::motion::{CollapseMotionState, InteractiveMotion, apply_press_tint, lerp_hsla};
use crate::widgets::{
    Checkbox, IconGlyph, UiLabel, UiPalette, VectorIcon, sync_window_hover_state,
};

pub const WIDGET_POPOVER_GAP_BELOW_ITEM_PX: f32 = 6.0;
const WIDGET_POPOVER_SLIDE_OFFSET_PX: f32 = 6.0;

const LOGO_OPTIONS_ROW_HEIGHT_PX: f32 = 32.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarWidgetSettingsState {
    Menu(MenuButtonIconConfig),
    NavHideWhenEmpty(bool),
    TabStrip { auto_hide_tabs: bool },
    None,
}

type MenuIconCallback = Rc<dyn Fn(MenuButtonIcon, &mut App)>;
type BoolCallback = Rc<dyn Fn(bool, &mut App)>;

pub struct ToolbarWidgetPopoverCallbacks {
    pub on_set_menu_icon: Option<MenuIconCallback>,
    pub on_set_menu_logo_color: Option<BoolCallback>,
    pub on_set_menu_logo_chevron: Option<BoolCallback>,
    pub on_toggle_hide_when_empty: Option<PopupAppCallback>,
    pub on_toggle_auto_hide_tabs: Option<PopupAppCallback>,
    pub on_remove: PopupAppCallback,
    pub on_dismiss: PopupAppCallback,
}

pub fn toolbar_widget_popover_width(item: ToolbarItem) -> f32 {
    match item {
        ToolbarItem::Menu => 232.0,
        ToolbarItem::Back | ToolbarItem::Forward => 256.0,
        ToolbarItem::TabStrip => 264.0,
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
        (ToolbarItem::Back | ToolbarItem::Forward, _) => 126.0,
        (ToolbarItem::TabStrip, _) => 126.0,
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
        palette: UiPalette,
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
            palette,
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

    pub fn set_palette(&mut self, palette: UiPalette, cx: &mut Context<Self>) {
        self.palette = palette;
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
        let on_remove = self.callbacks.on_remove.clone();

        let header = div()
            .w_full()
            .h(px(22.0))
            .px(px(4.0))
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
                                        p,
                                        on_color_click,
                                    ))
                                    .child(render_logo_option_pill(
                                        "widget-menu-logo-chevron-row",
                                        "widget-menu-logo-chevron",
                                        cfg.logo_chevron,
                                        strings.toolbar_customize_menu_logo_chevron,
                                        p,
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
                        p,
                        on_click,
                    ))
                    .child(make_divider());
            }
            ToolbarWidgetSettingsState::TabStrip { auto_hide_tabs } => {
                let on_toggle = self.callbacks.on_toggle_auto_hide_tabs.clone();
                let on_click = cx.listener(move |this, _, _window, cx| {
                    if !this.motion.can_accept_input() {
                        return;
                    }
                    if let ToolbarWidgetSettingsState::TabStrip {
                        ref mut auto_hide_tabs,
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
                content = content
                    .child(render_checkbox_setting_row(
                        "widget-tabs-auto-hide-row",
                        "widget-tabs-auto-hide",
                        auto_hide_tabs,
                        strings.settings_auto_hide_tabs_title,
                        p,
                        on_click,
                    ))
                    .child(make_divider());
            }
            ToolbarWidgetSettingsState::None => {}
        }

        let on_remove_click = cx.listener(move |this, _, _window, cx| {
            let cb = on_remove.clone();
            this.motion.dispatch_terminal(move |cx| cb(cx), cx);
        });
        let remove_row = InteractiveMotion::new("widget-popover-remove", move |frame| {
            let hover_bg = p.popup_item_hover_bg.opacity(frame.hover);
            let bg = apply_press_tint(hover_bg, frame.press);
            let fg = lerp_hsla(p.text_primary, p.text_strong, frame.hover);
            div()
                .id("widget-popover-remove")
                .w_full()
                .h(px(28.0))
                .px(px(8.0))
                .rounded(px(6.0))
                .bg(bg)
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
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
                        .child(VectorIcon::new(IconGlyph::Close).size(13.0)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(13.0))
                        .line_height(px(18.0))
                        .truncate()
                        .child(UiLabel::new(strings.menu_remove_toolbar_item)),
                )
        });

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
    p: UiPalette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    InteractiveMotion::new(row_id, move |frame| {
        let hover_bg = p.popup_item_hover_bg.opacity(0.75 * frame.hover);
        let bg = apply_press_tint(hover_bg, frame.press * 0.65);
        let fg = lerp_hsla(p.text_primary, p.text_strong, frame.hover);
        div()
            .id(row_id)
            .w_full()
            .h(px(30.0))
            .px(px(6.0))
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
                    .flex_1()
                    .min_w_0()
                    .text_size(px(13.0))
                    .line_height(px(18.0))
                    .text_color(fg)
                    .truncate()
                    .child(UiLabel::new(label)),
            )
    })
}
