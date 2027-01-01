mod bar;
mod popovers;
mod scrim;

use gpui::{Bounds, Context, Pixels, Window};

use crate::window::{VetraWindow, is_toolbar_layout_default};

#[cfg(test)]
pub(in crate::window) use popovers::compute_widget_popover_origin;
pub(in crate::window) use scrim::{CustomizeScrimPrepaintSync, CustomizeViewportScrimInput};

#[derive(Clone, Copy)]
pub(super) struct CustomizeParentViewport {
    pub(super) hwnd_raw: usize,
    pub(super) bounds: Bounds<Pixels>,
    pub(super) viewport: gpui::Size<Pixels>,
    pub(super) scale: f32,
    pub(super) client_origin_px: (i32, i32),
    pub(super) chrome_bottom: f32,
    pub(super) real_bottom_top: Option<f32>,
    pub(super) real_left_right: Option<f32>,
    pub(super) real_right_left: Option<f32>,
    pub(super) is_fullscreen: bool,
}

impl VetraWindow {
    pub(in crate::window) fn cancel_customize_toolbar(&mut self, cx: &mut Context<Self>) {
        if let Some(snapshot) = self.toolbar.customize_snapshot.take() {
            let mut next = self.settings.clone();
            if snapshot.apply_to(&mut next) {
                self.apply_loaded_settings(next, cx);
                self.broadcast_settings_to_sibling_windows(cx);
            }
        }
        self.set_customize_toolbar_active(false, cx);
    }

    pub(in crate::window) fn request_reset_toolbar_items(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if is_toolbar_layout_default(&self.settings) {
            return;
        }
        let s = self.settings.language.strings();
        self.open_single_danger_confirm_dialog(
            "reset-toolbar-confirm-dialog",
            s.toolbar_customize_reset_confirm_title,
            s.toolbar_customize_reset_confirm_message,
            "reset-toolbar-confirm-cancel",
            "reset-toolbar-confirm-ok",
            s.toolbar_customize_reset_confirm_action,
            VetraWindow::reset_toolbar_items,
            window,
            cx,
        );
    }

    pub(in crate::window) fn reset_toolbar_items(&mut self, cx: &mut Context<Self>) {
        self.push_customize_undo();
        let mut next = self.settings.clone();
        next.panels = vetra_core::ChromePanelConfig::default_panels();
        next.menu_button_icon = vetra_core::MenuButtonIcon::default();
        next.menu_button_logo_color = false;
        next.menu_button_logo_chevron = true;
        next.bookmarks_bar_visible = true;
        next.hide_bookmarks_bar_when_empty = true;
        next.bookmarks_bar_folder_id = vetra_core::BookmarkId::ROOT;
        next.bookmarks_bar_display = vetra_core::BookmarksBarDisplayMode::default();
        self.apply_loaded_settings(next, cx);
        self.persist_and_sync_settings(cx);
        self.sync_customize_palette_state(cx);
        self.sync_widget_popover_settings(cx);
        cx.notify();
    }
}
