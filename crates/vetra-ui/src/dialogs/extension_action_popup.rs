use gpui::{
    Context, FocusHandle, IntoElement, KeyDownEvent, Render, Window, canvas, div, prelude::*, px,
};
use std::cell::Cell;
use std::rc::Rc;
use vetra_core::map_key_to_us_qwerty;
use vetra_engine::{ViewportRect, WebEngine};

use super::popup_motion::{PopupAppCallback, PopupWindowMotion};
use crate::widgets::{UiPalette, sync_window_hover_state};

pub const EXTENSION_ACTION_POPUP_WIDTH_PX: f32 = 380.0;
pub const EXTENSION_ACTION_POPUP_HEIGHT_PX: f32 = 520.0;
pub const EXTENSION_ACTION_POPUP_GAP_BELOW_BAR_PX: f32 = 6.0;
pub const EXTENSION_ACTION_POPUP_SLIDE_OFFSET_PX: f32 = 8.0;

pub struct ExtensionActionPopupView {
    focus_handle: FocusHandle,
    palette: UiPalette,
    popup_url: String,
    engine: Rc<dyn WebEngine>,
    browser_attached: Rc<Cell<bool>>,
    on_dismiss: PopupAppCallback,
    motion: PopupWindowMotion,
}

impl ExtensionActionPopupView {
    pub fn new(
        palette: &UiPalette,
        popup_url: String,
        engine: Rc<dyn WebEngine>,
        animations_enabled: bool,
        on_dismiss: PopupAppCallback,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            palette: *palette,
            popup_url,
            engine,
            browser_attached: Rc::new(Cell::new(false)),
            on_dismiss,
            motion: PopupWindowMotion::new(
                animations_enabled,
                EXTENSION_ACTION_POPUP_WIDTH_PX,
                EXTENSION_ACTION_POPUP_HEIGHT_PX,
                EXTENSION_ACTION_POPUP_SLIDE_OFFSET_PX,
            ),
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

    pub fn begin_exit(&mut self, on_done: PopupAppCallback, cx: &mut Context<Self>) -> bool {
        let _ = self.engine.close_extension_popup();
        self.motion.begin_exit(on_done, cx)
    }

    pub fn set_palette(&mut self, palette: &UiPalette, cx: &mut Context<Self>) {
        self.palette = *palette;
        cx.notify();
    }
}

impl Render for ExtensionActionPopupView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        self.motion.step_motion(window, cx);

        let p = self.palette;
        let closing = self.motion.is_closing();
        let opacity = self.motion.opacity();
        let on_dismiss = self.on_dismiss.clone();
        let engine = self.engine.clone();
        let attached = self.browser_attached.clone();
        let popup_url = self.popup_url.clone();

        let host_canvas = canvas(
            |_bounds, _window, _cx| {},
            move |bounds, (), window, _cx| {
                if attached.get() || closing {
                    return;
                }
                let Ok(wh) = raw_window_handle::HasWindowHandle::window_handle(window) else {
                    return;
                };
                let scale = window.scale_factor();
                let rect = ViewportRect {
                    x: vetra_core::num::f32_to_i32((f32::from(bounds.origin.x) * scale).round()),
                    y: vetra_core::num::f32_to_i32((f32::from(bounds.origin.y) * scale).round()),
                    width: vetra_core::num::f32_to_u32(
                        (f32::from(bounds.size.width) * scale).round().max(1.0),
                    ),
                    height: vetra_core::num::f32_to_u32(
                        (f32::from(bounds.size.height) * scale).round().max(1.0),
                    ),
                };
                if engine
                    .open_extension_popup(wh.as_raw(), rect, &popup_url)
                    .is_ok()
                {
                    attached.set(true);
                }
            },
        )
        .size_full();

        div()
            .id("extension-action-popup")
            .track_focus(&self.focus_handle)
            .on_key_down(
                cx.listener(move |_this, event: &KeyDownEvent, _window, cx| {
                    if closing {
                        return;
                    }
                    let key = map_key_to_us_qwerty(&event.keystroke.key);
                    if key
                        .as_deref()
                        .is_some_and(|k| k.eq_ignore_ascii_case("escape"))
                    {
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
            .p(px(1.0))
            .opacity(opacity)
            .child(host_canvas)
    }
}
