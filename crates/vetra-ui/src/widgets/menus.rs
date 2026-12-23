use gpui::{
    Animation, AnimationExt, AnyElement, App, ClickEvent, ElementId, FocusHandle, IntoElement,
    KeyDownEvent, RenderImage, RenderOnce, SharedString, TextRun, Window, div, img, prelude::*, px,
};
use std::sync::Arc;

use super::{
    ClickHandler, Divider, IconGlyph, KeyDownHandler, MENU_ITEM_HEIGHT_PX, MENU_POPUP_BORDER_PX,
    MENU_POPUP_PADDING_PX, UiLabel, UiPalette, VectorIcon, sync_window_hover_state,
};
use crate::motion::{
    InteractiveMotion, POPUP_ENTER_DURATION, apply_press_tint, lerp_hsla, lerp_optional_hsla,
    m3_emphasized_decelerate,
};

const MENU_ITEM_LEADING_SLOT_PX: f32 = 14.0;
const MENU_ITEM_HORIZONTAL_PADDING_PX: f32 = 10.0;
const MENU_ITEM_GAP_PX: f32 = 8.0;
const MENU_ITEM_LABEL_TEXT_SIZE_PX: f32 = 13.0;
const MENU_ITEM_HINT_TEXT_SIZE_PX: f32 = 11.0;
const MENU_ITEM_HINT_MIN_GAP_PX: f32 = 24.0;

/// Measures the outer logical pixel width required to fit a `PopupShell` menu's rows
/// (`(label, optional_hint)`) without truncating labels or colliding with shortcut hints.
pub fn measure_menu_popup_width(
    rows: &[(&str, Option<&str>)],
    has_leading_slot: bool,
    max_width: f32,
    window: &Window,
) -> f32 {
    let text_style = window.text_style();
    let font = text_style.font();
    let color = text_style.color;
    let text_system = window.text_system();
    let mut widest_content_px = 0.0_f32;

    for &(label, hint) in rows {
        let label_text: SharedString = label.to_string().into();
        let label_run = TextRun {
            len: label_text.len(),
            font: font.clone(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let label_w = f32::from(
            text_system
                .shape_line(
                    label_text,
                    px(MENU_ITEM_LABEL_TEXT_SIZE_PX),
                    &[label_run],
                    None,
                )
                .width,
        )
        .ceil();

        let hint_w = match hint {
            Some(h) if !h.is_empty() => {
                let hint_text: SharedString = h.to_string().into();
                let hint_run = TextRun {
                    len: hint_text.len(),
                    font: font.clone(),
                    color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                MENU_ITEM_HINT_MIN_GAP_PX
                    + f32::from(
                        text_system
                            .shape_line(
                                hint_text,
                                px(MENU_ITEM_HINT_TEXT_SIZE_PX),
                                &[hint_run],
                                None,
                            )
                            .width,
                    )
                    .ceil()
            }
            _ => 0.0,
        };

        widest_content_px = widest_content_px.max(label_w + hint_w);
    }

    let leading_px = if has_leading_slot {
        MENU_ITEM_LEADING_SLOT_PX + MENU_ITEM_GAP_PX
    } else {
        0.0
    };
    let chrome_px =
        2.0 * (MENU_POPUP_BORDER_PX + MENU_POPUP_PADDING_PX + MENU_ITEM_HORIZONTAL_PADDING_PX);
    (widest_content_px + leading_px + chrome_px)
        .ceil()
        .min(max_width)
}

#[derive(Clone)]
pub enum MenuItemLeading {
    Icon(IconGlyph),
    Image(Arc<RenderImage>),
    Check(bool),
}

#[derive(IntoElement)]
pub struct MenuItem {
    id: ElementId,
    label: SharedString,
    hint: Option<SharedString>,
    leading: Option<MenuItemLeading>,
    reserve_leading_slot: bool,
    danger: bool,
    disabled: bool,
    palette: UiPalette,
    on_click: Option<ClickHandler>,
}

impl MenuItem {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            hint: None,
            leading: None,
            reserve_leading_slot: false,
            danger: false,
            disabled: false,
            palette: UiPalette::default(),
            on_click: None,
        }
    }

    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn icon(mut self, icon: IconGlyph) -> Self {
        self.leading = Some(MenuItemLeading::Icon(icon));
        self
    }

    pub fn image(mut self, image: Arc<RenderImage>) -> Self {
        self.leading = Some(MenuItemLeading::Image(image));
        self
    }

    /// Marks this item as a checkable toggle item so the containing `PopupShell`
    /// automatically aligns all items in the menu with a shared leading gutter.
    pub fn checked(mut self, checked: bool) -> Self {
        self.leading = Some(MenuItemLeading::Check(checked));
        self
    }

    pub fn has_leading_slot(&self) -> bool {
        self.leading.is_some()
    }

    pub fn reserve_leading_slot(mut self, reserve: bool) -> Self {
        self.reserve_leading_slot = reserve;
        self
    }

    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for MenuItem {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let p = self.palette;
        let fg = if self.danger {
            p.danger_text
        } else {
            p.text_primary
        };
        let hover_bg = if self.danger {
            p.danger_bg
        } else {
            p.popup_item_hover_bg
        };
        let hover_fg = p.text_strong;
        let id = self.id;
        let leading = self.leading;
        let reserve_leading_slot = self.reserve_leading_slot;
        let label = self.label;
        let hint = self.hint;
        let disabled = self.disabled;
        let on_click = self.on_click;

        InteractiveMotion::new(id.clone(), move |frame| {
            let cur_fg = lerp_hsla(fg, hover_fg, frame.hover);
            let cur_bg = lerp_optional_hsla(None, Some(hover_bg), frame.hover)
                .map(|c| apply_press_tint(c, frame.press));

            let mut row = div()
                .id(id)
                .w_full()
                .h(px(MENU_ITEM_HEIGHT_PX))
                .px(px(MENU_ITEM_HORIZONTAL_PADDING_PX))
                .flex_shrink_0()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(MENU_ITEM_GAP_PX))
                .rounded(px(5.0))
                .text_size(px(MENU_ITEM_LABEL_TEXT_SIZE_PX))
                .line_height(px(18.0))
                .text_color(cur_fg);

            if let Some(bg_c) = cur_bg {
                row = row.bg(bg_c);
            }

            if leading.is_some() || reserve_leading_slot {
                let mut slot = div()
                    .w(px(MENU_ITEM_LEADING_SLOT_PX))
                    .h(px(MENU_ITEM_LEADING_SLOT_PX))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center();
                match leading.clone() {
                    Some(MenuItemLeading::Icon(glyph)) => {
                        slot = slot.child(VectorIcon::new(glyph).size(13.0));
                    }
                    Some(MenuItemLeading::Image(image)) => {
                        slot = slot.child(
                            img(image)
                                .w(px(MENU_ITEM_LEADING_SLOT_PX))
                                .h(px(MENU_ITEM_LEADING_SLOT_PX))
                                .rounded(px(2.0)),
                        );
                    }
                    Some(MenuItemLeading::Check(true)) => {
                        slot = slot.child(VectorIcon::new(IconGlyph::Check).size(13.0));
                    }
                    Some(MenuItemLeading::Check(false)) | None => {}
                }
                row = row.child(slot);
            }

            row = row.child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .truncate()
                    .child(UiLabel::new(label)),
            );

            if let Some(hint_str) = hint {
                row = row.child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(MENU_ITEM_HINT_TEXT_SIZE_PX))
                        .text_color(p.text_subtle)
                        .child(UiLabel::new(hint_str)),
                );
            }

            if disabled {
                row.opacity(0.45)
            } else if let Some(handler) = on_click {
                row.on_click(handler)
            } else {
                row
            }
        })
        .disabled(disabled)
    }
}

/// Framed outer container for `WindowKind::PopUp` menus.
enum PopupShellEntry {
    Item(Box<MenuItem>),
    Divider,
    Custom(AnyElement),
}

/// Returns true when any `MenuItem` in the slice has a leading slot (check, icon, or image),
/// so all sibling items can reserve the same gutter column for clean vertical label alignment.
pub fn menu_should_reserve_leading_slot(items: &[MenuItem]) -> bool {
    items.iter().any(MenuItem::has_leading_slot)
}

#[derive(IntoElement)]
pub struct PopupShell {
    focus_handle: FocusHandle,
    close_on_escape: bool,
    palette: UiPalette,
    on_key_down: Option<KeyDownHandler>,
    entries: Vec<PopupShellEntry>,
}

impl PopupShell {
    pub fn new(focus_handle: FocusHandle) -> Self {
        Self {
            focus_handle,
            close_on_escape: true,
            palette: UiPalette::default(),
            on_key_down: None,
            entries: Vec::new(),
        }
    }

    pub fn close_on_escape(mut self, enabled: bool) -> Self {
        self.close_on_escape = enabled;
        self
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }

    pub fn on_key_down(
        mut self,
        handler: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_key_down = Some(Box::new(handler));
        self
    }

    pub fn item(mut self, item: MenuItem) -> Self {
        self.entries.push(PopupShellEntry::Item(Box::new(item)));
        self
    }

    pub fn divider(mut self) -> Self {
        self.entries.push(PopupShellEntry::Divider);
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.entries
            .push(PopupShellEntry::Custom(child.into_any_element()));
        self
    }
}

impl RenderOnce for PopupShell {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        let p = self.palette;
        let close_on_escape = self.close_on_escape;
        let extra_handler = self.on_key_down;
        let reserve_leading = self.entries.iter().any(|entry| match entry {
            PopupShellEntry::Item(item) => item.has_leading_slot(),
            PopupShellEntry::Divider | PopupShellEntry::Custom(_) => false,
        });
        let children: Vec<AnyElement> = self
            .entries
            .into_iter()
            .map(|entry| match entry {
                PopupShellEntry::Item(item) => item
                    .reserve_leading_slot(reserve_leading)
                    .into_any_element(),
                PopupShellEntry::Divider => Divider::menu().palette(p).into_any_element(),
                PopupShellEntry::Custom(el) => el,
            })
            .collect();

        let content = div()
            .w_full()
            .flex()
            .flex_col()
            .children(children)
            .with_animation(
                "popup-shell-content-enter",
                Animation::new(POPUP_ENTER_DURATION).with_easing(m3_emphasized_decelerate),
                |el, t| el.mt(px(-4.0 * (1.0 - t))),
            );

        div()
            .size_full()
            .p(px(MENU_POPUP_PADDING_PX))
            .flex()
            .flex_col()
            .bg(p.popup_bg)
            .border_1()
            .border_color(p.popup_border)
            .rounded(px(8.0))
            .overflow_hidden()
            .track_focus(&self.focus_handle)
            .on_key_down(move |event, window, cx| {
                if close_on_escape && event.keystroke.key.eq_ignore_ascii_case("escape") {
                    window.remove_window();
                    return;
                }
                if let Some(ref handler) = extra_handler {
                    handler(event, window, cx);
                }
            })
            .child(content)
            .with_animation(
                "popup-shell-enter",
                Animation::new(POPUP_ENTER_DURATION).with_easing(m3_emphasized_decelerate),
                |el, t| el.opacity(t),
            )
    }
}

/// Shared 1:1 `WindowKind::PopUp` container for modal dialogs, providing consistent rounded card
/// framing, typography, hover tracking, entrance/exit opacity driven by `ModalMotionState`, and
/// automatic keyboard lockout while the dialog is animating closed.
#[derive(IntoElement)]
pub struct DialogShell {
    id: ElementId,
    focus_handle: FocusHandle,
    title: SharedString,
    description: Option<SharedString>,
    title_size_px: f32,
    body_gap_px: f32,
    phase: f32,
    closing: bool,
    close_on_escape: bool,
    palette: UiPalette,
    on_key_down: Option<KeyDownHandler>,
    body: Vec<AnyElement>,
    footer: Vec<AnyElement>,
}

impl DialogShell {
    pub fn new(
        id: impl Into<ElementId>,
        focus_handle: FocusHandle,
        title: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            focus_handle,
            title: title.into(),
            description: None,
            title_size_px: 16.0,
            body_gap_px: 8.0,
            phase: 1.0,
            closing: false,
            close_on_escape: false,
            palette: UiPalette::default(),
            on_key_down: None,
            body: Vec::new(),
            footer: Vec::new(),
        }
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn subtitle(self, subtitle: impl Into<SharedString>) -> Self {
        self.description(subtitle)
    }

    pub fn title_size(mut self, title_size_px: f32) -> Self {
        self.title_size_px = title_size_px;
        self
    }

    pub fn body_gap(mut self, body_gap_px: f32) -> Self {
        self.body_gap_px = body_gap_px;
        self
    }

    pub fn phase(mut self, phase: f32) -> Self {
        self.phase = phase.clamp(0.0, 1.0);
        self
    }

    pub fn closing(mut self, closing: bool) -> Self {
        self.closing = closing;
        self
    }

    pub fn close_on_escape(mut self, enabled: bool) -> Self {
        self.close_on_escape = enabled;
        self
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }

    pub fn on_key_down(
        mut self,
        handler: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_key_down = Some(Box::new(handler));
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.body.push(child.into_any_element());
        self
    }

    pub fn footer_action(mut self, action: impl IntoElement) -> Self {
        self.footer.push(action.into_any_element());
        self
    }
}

impl RenderOnce for DialogShell {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        let p = self.palette;
        let closing = self.closing;
        let close_on_escape = self.close_on_escape;
        let extra_handler = self.on_key_down;

        let mut content_col = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(self.body_gap_px))
            .child(
                div()
                    .text_size(px(self.title_size_px))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(p.text_strong)
                    .child(UiLabel::new(self.title)),
            );

        if let Some(description) = self.description {
            content_col = content_col.child(
                div()
                    .text_size(px(13.5))
                    .text_color(p.text_muted)
                    .child(UiLabel::new(description)),
            );
        }

        if !self.body.is_empty() {
            content_col = content_col.children(self.body);
        }

        let mut root = div()
            .id(self.id)
            .track_focus(&self.focus_handle)
            .size_full()
            .rounded(px(8.0))
            .border_1()
            .border_color(lerp_hsla(p.popup_border, p.text_strong, 0.28))
            .bg(lerp_hsla(p.popup_bg, p.text_strong, 0.04))
            .p(px(18.0))
            .flex()
            .flex_col()
            .justify_between()
            .gap(px(12.0))
            .text_color(p.text_primary)
            .opacity(self.phase)
            .on_key_down(move |event, window, cx| {
                if closing {
                    cx.stop_propagation();
                    return;
                }
                if close_on_escape && event.keystroke.key.eq_ignore_ascii_case("escape") {
                    window.remove_window();
                    return;
                }
                if let Some(ref handler) = extra_handler {
                    handler(event, window, cx);
                }
            })
            .child(content_col);

        if !self.footer.is_empty() {
            root = root.child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .gap(px(10.0))
                    .children(self.footer),
            );
        }

        root
    }
}
