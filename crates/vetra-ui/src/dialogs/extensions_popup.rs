use gpui::{
    App, Context, FocusHandle, Hsla, IntoElement, KeyDownEvent, MouseButton, Render, RenderImage,
    SharedString, Window, div, img, prelude::*, px,
};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use vetra_core::{ExtensionActionState, ExtensionInfo, Language, map_key_to_us_qwerty};

use super::popup_motion::{PopupAppCallback, PopupWindowMotion};
use crate::widgets::{
    AnimatedCollapse, IconButton, IconGlyph, UiLabel, UiPalette, VectorIcon,
    sync_window_hover_state,
};

pub const EXTENSIONS_POPUP_WIDTH_PX: f32 = 316.0;
pub const EXTENSIONS_POPUP_GAP_BELOW_BAR_PX: f32 = 6.0;
pub const EXTENSIONS_POPUP_SLIDE_OFFSET_PX: f32 = 8.0;
pub const EXTENSIONS_POPUP_MAX_VISIBLE_ITEMS: usize = 8;

const HEADER_HEIGHT_PX: f32 = 34.0;
const FOOTER_HEIGHT_PX: f32 = 36.0;
const ROW_HEIGHT_PX: f32 = 38.0;
const ROW_GAP_PX: f32 = 2.0;
const EMPTY_BODY_HEIGHT_PX: f32 = 60.0;
const OUTER_PADDING_Y_PX: f32 = 16.0;
const DIVIDERS_HEIGHT_PX: f32 = 18.0;

#[must_use]
pub fn extensions_popup_height(visible_count: usize) -> f32 {
    let clamped = visible_count.min(EXTENSIONS_POPUP_MAX_VISIBLE_ITEMS);
    let body_h = if clamped == 0 {
        EMPTY_BODY_HEIGHT_PX
    } else {
        vetra_core::num::usize_to_f32(clamped) * ROW_HEIGHT_PX
            + vetra_core::num::usize_to_f32(clamped.saturating_sub(1)) * ROW_GAP_PX
    };
    (OUTER_PADDING_Y_PX + HEADER_HEIGHT_PX + DIVIDERS_HEIGHT_PX + body_h + FOOTER_HEIGHT_PX).ceil()
}

#[must_use]
pub fn argb_to_hsla(argb: u32) -> Hsla {
    let [a_u8, r_u8, g_u8, b_u8] = argb.to_be_bytes();
    let a = f32::from(a_u8) / 255.0;
    let r = f32::from(r_u8) / 255.0;
    let g = f32::from(g_u8) / 255.0;
    let b = f32::from(b_u8) / 255.0;
    gpui::Rgba { r, g, b, a }.into()
}

pub type ExtensionIdAppCallback = Rc<dyn Fn(String, &mut App)>;

pub struct ExtensionsPopupCallbacks {
    pub click_extension: ExtensionIdAppCallback,
    pub toggle_pin: ExtensionIdAppCallback,
    pub open_manage: PopupAppCallback,
    pub dismiss: PopupAppCallback,
}

pub struct ExtensionsPopupView {
    focus_handle: FocusHandle,
    palette: UiPalette,
    language: Language,
    extensions: Vec<ExtensionInfo>,
    actions: HashMap<String, ExtensionActionState>,
    pinned_ids: Vec<String>,
    icons: HashMap<String, Arc<RenderImage>>,
    callbacks: ExtensionsPopupCallbacks,
    motion: PopupWindowMotion,
}

impl ExtensionsPopupView {
    #[expect(
        clippy::too_many_arguments,
        reason = "initial popup view snapshot from VetraWindow"
    )]
    pub fn new(
        palette: &UiPalette,
        language: Language,
        extensions: Vec<ExtensionInfo>,
        actions: HashMap<String, ExtensionActionState>,
        pinned_ids: Vec<String>,
        icons: HashMap<String, Arc<RenderImage>>,
        animations_enabled: bool,
        callbacks: ExtensionsPopupCallbacks,
        cx: &mut Context<Self>,
    ) -> Self {
        let enabled_count = extensions.iter().filter(|e| e.enabled).count();
        let height = extensions_popup_height(enabled_count);
        Self {
            focus_handle: cx.focus_handle(),
            palette: *palette,
            language,
            extensions,
            actions,
            pinned_ids,
            icons,
            callbacks,
            motion: PopupWindowMotion::new(
                animations_enabled,
                EXTENSIONS_POPUP_WIDTH_PX,
                height,
                EXTENSIONS_POPUP_SLIDE_OFFSET_PX,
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
        self.motion.begin_exit(on_done, cx)
    }

    pub fn set_palette(&mut self, palette: &UiPalette, cx: &mut Context<Self>) {
        self.palette = *palette;
        cx.notify();
    }

    pub fn update_state(
        &mut self,
        extensions: Vec<ExtensionInfo>,
        actions: HashMap<String, ExtensionActionState>,
        pinned_ids: Vec<String>,
        icons: HashMap<String, Arc<RenderImage>>,
        cx: &mut Context<Self>,
    ) {
        let enabled_count = extensions.iter().filter(|e| e.enabled).count();
        self.motion.set_logical_size(
            EXTENSIONS_POPUP_WIDTH_PX,
            extensions_popup_height(enabled_count),
        );
        self.extensions = extensions;
        self.actions = actions;
        self.pinned_ids = pinned_ids;
        self.icons = icons;
        cx.notify();
    }

    fn render_row_icon(
        palette: &UiPalette,
        icon_img: Option<Arc<RenderImage>>,
        action: Option<&ExtensionActionState>,
    ) -> impl IntoElement {
        let badge_text = action.map_or_default(|a| a.badge_text.trim().to_string());
        let badge_fill = action
            .and_then(|a| a.badge_bg_color)
            .map_or(palette.accent_bg, argb_to_hsla);
        let badge_text_color = action
            .and_then(|a| a.badge_text_color)
            .map_or(gpui::white(), argb_to_hsla);

        div()
            .relative()
            .w(px(22.0))
            .h(px(22.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .child(if let Some(render_img) = icon_img {
                img(render_img).w(px(18.0)).h(px(18.0)).into_any_element()
            } else {
                VectorIcon::new(IconGlyph::Puzzle)
                    .size(16.0)
                    .color(palette.text_primary)
                    .into_any_element()
            })
            .when(!badge_text.is_empty(), |el| {
                el.child(
                    div()
                        .absolute()
                        .right(px(-3.0))
                        .bottom(px(-2.0))
                        .px(px(3.0))
                        .rounded(px(3.0))
                        .bg(badge_fill)
                        .text_size(px(9.0))
                        .line_height(px(11.0))
                        .text_color(badge_text_color)
                        .child(SharedString::from(badge_text)),
                )
            })
    }

    fn render_row(&self, ext: &ExtensionInfo, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let s = self.language.strings();
        let closing = self.motion.is_closing();
        let ext_id = ext.id.clone();
        let is_pinned = self.pinned_ids.iter().any(|id| id == &ext_id);
        let action = self.actions.get(&ext_id);
        let icon_img = self.icons.get(&ext_id).cloned();

        let on_click_ext = self.callbacks.click_extension.clone();
        let click_id = ext_id.clone();
        let on_pin = self.callbacks.toggle_pin.clone();
        let pin_id = ext_id.clone();

        let row = div()
            .id(SharedString::from(format!("ext-popup-row-{ext_id}")))
            .w_full()
            .h(px(ROW_HEIGHT_PX))
            .px(px(8.0))
            .rounded(px(6.0))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .hover(move |style| style.bg(p.card_hover_bg))
            .on_click(cx.listener(move |this, _, _, cx| {
                if closing {
                    return;
                }
                let cb = on_click_ext.clone();
                let id = click_id.clone();
                this.motion.dispatch_terminal(move |cx| cb(id, cx), cx);
            }))
            .child(Self::render_row_icon(&p, icon_img, action))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(13.0))
                    .text_color(p.text_primary)
                    .child(UiLabel::new(ext.name.clone())),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        IconButton::new(
                            SharedString::from(format!("ext-popup-pin-{ext_id}")),
                            if is_pinned {
                                IconGlyph::PinOff
                            } else {
                                IconGlyph::Pin
                            },
                        )
                        .box_size(26.0)
                        .icon_size(14.0)
                        .tooltip(if is_pinned {
                            s.extensions_popup_unpin
                        } else {
                            s.extensions_popup_pin
                        })
                        .palette(p)
                        .on_click(move |_, _, cx| {
                            if !closing {
                                on_pin(pin_id.clone(), cx);
                            }
                        }),
                    ),
            );
        #[cfg(test)]
        let row = {
            let sel = format!("ext-popup-row-{ext_id}");
            row.debug_selector(move || sel.clone())
        };
        row
    }

    fn render_footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let s = self.language.strings();
        let closing = self.motion.is_closing();
        let on_manage = self.callbacks.open_manage.clone();

        let footer = div()
            .id("ext-popup-manage-extensions")
            .w_full()
            .h(px(FOOTER_HEIGHT_PX))
            .px(px(10.0))
            .rounded(px(6.0))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .hover(move |style| style.bg(p.card_hover_bg))
            .on_click(cx.listener(move |this, _, _, cx| {
                if closing {
                    return;
                }
                let cb = on_manage.clone();
                this.motion.dispatch_terminal(move |cx| cb(cx), cx);
            }))
            .child(
                VectorIcon::new(IconGlyph::Settings)
                    .size(15.0)
                    .color(p.text_muted),
            )
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(p.text_primary)
                    .child(UiLabel::new(s.extensions_popup_manage)),
            );
        #[cfg(test)]
        let footer = footer.debug_selector(|| "ext-popup-manage-extensions".to_string());
        footer
    }
}

impl Render for ExtensionsPopupView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        self.motion.step_motion(window, cx);

        let p = self.palette;
        let s = self.language.strings();
        let closing = self.motion.is_closing();
        let opacity = self.motion.opacity();
        let on_dismiss = self.callbacks.dismiss.clone();

        let enabled: Vec<ExtensionInfo> = self
            .extensions
            .iter()
            .filter(|e| e.enabled)
            .take(EXTENSIONS_POPUP_MAX_VISIBLE_ITEMS)
            .cloned()
            .collect();
        let is_empty = enabled.is_empty();

        let mut list_col = div().w_full().flex().flex_col().gap(px(ROW_GAP_PX)).child(
            AnimatedCollapse::new("ext-popup-empty-state", is_empty, move || {
                div()
                    .w_full()
                    .h(px(EMPTY_BODY_HEIGHT_PX))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(6.0))
                    .text_color(p.text_muted)
                    .child(VectorIcon::new(IconGlyph::Puzzle).size(20.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .child(UiLabel::new(s.extensions_popup_empty)),
                    )
            })
            .fast(true),
        );

        for ext in &enabled {
            list_col = list_col.child(self.render_row(ext, cx));
        }

        div()
            .id("extensions-popup")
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
            .p(px(8.0))
            .flex()
            .flex_col()
            .opacity(opacity)
            .child(
                div()
                    .w_full()
                    .h(px(HEADER_HEIGHT_PX))
                    .px(px(8.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(14.0))
                            .text_color(p.text_strong)
                            .child(UiLabel::new(s.extensions_popup_heading)),
                    ),
            )
            .child(div().w_full().h(px(1.0)).my(px(4.0)).bg(p.popup_border))
            .child(list_col)
            .child(div().w_full().h(px(1.0)).my(px(4.0)).bg(p.popup_border))
            .child(self.render_footer(cx))
    }
}
