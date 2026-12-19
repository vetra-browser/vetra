use gpui::{App, Context, FocusHandle, IntoElement, Render, Window, div, prelude::*, px};
use std::rc::Rc;

use crate::widgets::{
    Button, CaptionText, DialogShell, Divider, KeyValueRow, MENU_POPUP_DEFAULT_WIDTH, MenuItem,
    PopupShell, SectionHeader, SettingToggleRow, UiPalette, menu_popup_height,
};

pub const MENU_POPUP_WIDTH: f32 = MENU_POPUP_DEFAULT_WIDTH;
pub const MENU_POPUP_HEIGHT: f32 = menu_popup_height(2, 1);

pub struct MenuPopupView {
    focus_handle: FocusHandle,
    was_active: bool,
    palette: UiPalette,
    on_open_settings: Rc<dyn Fn(&mut App)>,
    on_open_about: Rc<dyn Fn(&mut App)>,
}

impl MenuPopupView {
    pub fn new(
        palette: UiPalette,
        on_open_settings: Rc<dyn Fn(&mut App)>,
        on_open_about: Rc<dyn Fn(&mut App)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        let was_active = window.is_window_active();

        cx.observe_window_activation(window, |this, window, _cx| {
            if window.is_window_active() {
                this.was_active = true;
            } else if this.was_active {
                window.remove_window();
            }
        })
        .detach();

        Self {
            focus_handle,
            was_active,
            palette,
            on_open_settings,
            on_open_about,
        }
    }

    pub fn set_palette(&mut self, palette: UiPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }
}

impl Render for MenuPopupView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let on_settings = self.on_open_settings.clone();
        let on_about = self.on_open_about.clone();

        PopupShell::new(self.focus_handle.clone())
            .palette(p)
            .child(
                MenuItem::new("menu-settings", "Настройки")
                    .palette(p)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.was_active = false;
                        window.remove_window();
                        on_settings(cx);
                    })),
            )
            .child(Divider::menu().palette(p))
            .child(
                MenuItem::new("menu-about", "О программе")
                    .palette(p)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.was_active = false;
                        window.remove_window();
                        on_about(cx);
                    })),
            )
    }
}

pub struct SettingsView {
    focus_handle: FocusHandle,
    auto_hide_tabs: bool,
    settings_path: String,
    palette: UiPalette,
    on_toggle_auto_hide: Rc<dyn Fn(bool, &mut App)>,
}

impl SettingsView {
    pub fn new(
        palette: UiPalette,
        auto_hide_tabs: bool,
        settings_path: String,
        on_toggle_auto_hide: Rc<dyn Fn(bool, &mut App)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        Self {
            focus_handle,
            auto_hide_tabs,
            settings_path,
            palette,
            on_toggle_auto_hide,
        }
    }

    pub fn set_palette(&mut self, palette: UiPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    fn toggle_auto_hide(&mut self, cx: &mut Context<Self>) {
        let next = !self.auto_hide_tabs;
        self.auto_hide_tabs = next;
        let cb = self.on_toggle_auto_hide.clone();
        cb(next, cx);
        cx.notify();
    }
}

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;

        DialogShell::new(self.focus_handle.clone(), "Настройки")
            .palette(p)
            .child(SectionHeader::new("Вкладки и панели").palette(p))
            .child(
                SettingToggleRow::new(
                    "setting-auto-hide-tabs",
                    "Автосворачивание панели вкладок",
                    self.auto_hide_tabs,
                )
                .description(
                    "Скрывает панель вкладок, когда курсор уходит от верхнего края окна",
                )
                .palette(p)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.toggle_auto_hide(cx);
                })),
            )
            .child(CaptionText::new(format!("Файл настроек: {}", self.settings_path)).palette(p))
            .footer_action(
                Button::new("settings-close-btn", "Закрыть")
                    .palette(p)
                    .on_click(|_, window, _| window.remove_window()),
            )
    }
}

pub struct AboutView {
    focus_handle: FocusHandle,
    app_name: String,
    version: String,
    engine_name: String,
    profile_dir: String,
    palette: UiPalette,
}

impl AboutView {
    pub fn new(
        palette: UiPalette,
        app_name: String,
        version: String,
        engine_name: String,
        profile_dir: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        Self {
            focus_handle,
            app_name,
            version,
            engine_name,
            profile_dir,
            palette,
        }
    }

    pub fn set_palette(&mut self, palette: UiPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }
}

impl Render for AboutView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;

        DialogShell::new(self.focus_handle.clone(), self.app_name.clone())
            .subtitle("Нативный браузер на Rust и GPUI")
            .title_size(22.0)
            .body_gap(12.0)
            .palette(p)
            .child(Divider::dialog().palette(p))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(KeyValueRow::new("Версия:", self.version.clone()).palette(p))
                    .child(KeyValueRow::new("Движок:", self.engine_name.clone()).palette(p))
                    .child(KeyValueRow::new("Лицензия:", "MIT OR Apache-2.0").palette(p))
                    .child(KeyValueRow::new("Профиль:", self.profile_dir.clone()).palette(p)),
            )
            .footer_action(
                Button::new("about-close-btn", "Закрыть")
                    .palette(p)
                    .on_click(|_, window, _| window.remove_window()),
            )
    }
}
