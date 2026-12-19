use gpui::{App, Context, FocusHandle, IntoElement, Render, Window};
use std::rc::Rc;

use crate::widgets::{
    MENU_POPUP_DEFAULT_WIDTH, MenuItem, PopupShell, UiPalette, menu_popup_height,
};

pub const MENU_POPUP_WIDTH: f32 = MENU_POPUP_DEFAULT_WIDTH;
pub const MENU_POPUP_HEIGHT: f32 = menu_popup_height(2, 0);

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
