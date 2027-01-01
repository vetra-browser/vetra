use gpui::{
    App, Context, FocusHandle, IntoElement, Render, RenderImage, SharedString, Window, div,
    prelude::*,
};
use std::rc::Rc;
use std::sync::Arc;
use vetra_core::Language;

use super::MENU_POPUP_SLIDE_OFFSET_PX;
use crate::dialogs::popup_motion::{PopupAppCallback, PopupWindowMotion};
use crate::widgets::{
    IconGlyph, MenuItem, PopupShell, UiPalette, measure_menu_popup_width, menu_popup_height,
    sync_window_hover_state,
};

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
type MenuPopupCallback = PopupAppCallback;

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
