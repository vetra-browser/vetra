use gpui::{
    Animation, AnimationExt, AnyElement, App, ClickEvent, ElementId, FocusHandle, IntoElement,
    KeyDownEvent, RenderImage, RenderOnce, ScrollHandle, SharedString, TextRun, Window, canvas,
    div, img, prelude::*, px,
};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use super::{
    ClickHandler, Divider, IconGlyph, KeyDownHandler, MENU_ITEM_HEIGHT_PX, MENU_POPUP_BORDER_PX,
    MENU_POPUP_PADDING_PX, MENU_TWO_LINE_ITEM_HEIGHT_PX, SelectMenuScrollHost, UiLabel, UiPalette,
    VectorIcon, sync_window_hover_state, system_prefers_overlay_scrollbars,
};
use crate::motion::{
    InteractiveMotion, POPUP_ENTER_DURATION, POPUP_EXIT_DURATION, apply_press_tint,
    effects_fast_spring, lerp_hsla, lerp_optional_hsla, m3_emphasized_accelerate,
    m3_emphasized_decelerate,
};

pub const MENU_ITEM_LEADING_SLOT_PX: f32 = 14.0;
pub const MENU_ITEM_ICON_SIZE_PX: f32 = 13.0;
pub const MENU_ITEM_HORIZONTAL_PADDING_PX: f32 = 10.0;
pub const MENU_ITEM_GAP_PX: f32 = 8.0;
const MENU_ITEM_LABEL_TEXT_SIZE_PX: f32 = 13.0;
const MENU_ITEM_HINT_TEXT_SIZE_PX: f32 = 11.0;
const MENU_ITEM_HINT_MIN_GAP_PX: f32 = 24.0;
const MENU_ITEM_SUBMENU_CHEVRON_PX: f32 = 13.0;
const MENU_ITEM_SUBMENU_GAP_PX: f32 = 16.0;
const MENU_ITEM_SUBTITLE_ICON_PX: f32 = 12.0;
const MENU_ITEM_SUBTITLE_GAP_PX: f32 = 6.0;

pub type HoverHandler = Box<dyn Fn(bool, &mut Window, &mut App)>;

struct PopupTestItemRecord {
    id: String,
    label: String,
    subtitle: String,
    disabled: bool,
    center_x_px: i32,
    center_y_px: i32,
    width_px: i32,
    height_px: i32,
}

struct PopupTestProbeState {
    one_line_items: usize,
    two_line_items: usize,
    dividers: usize,
    records: Vec<PopupTestItemRecord>,
    last_written: String,
}

fn test_popup_dir() -> Option<&'static Path> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        std::env::var_os("VETRA_TEST_POPUP_DIR")
            .map(PathBuf::from)
            .filter(|p| !p.as_os_str().is_empty())
    })
    .as_deref()
}

fn format_element_id(id: &ElementId) -> String {
    match id {
        ElementId::Name(name) => name.to_string(),
        ElementId::NamedChild(parent, child) => format!("{}/{child}", format_element_id(parent)),
        other => format!("{other:?}"),
    }
}

fn sanitize_tsv_field(value: &str) -> String {
    value
        .chars()
        .map(|ch| match ch {
            '\t' | '\r' | '\n' => ' ',
            other => other,
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuRowMeasure<'a> {
    pub label: &'a str,
    pub hint: Option<&'a str>,
    pub subtitle: Option<&'a str>,
    pub subtitle_has_leading: bool,
}

/// Measures the outer logical pixel width required to fit a `PopupShell` menu's rows
/// (`(label, optional_hint)`) without truncating labels or colliding with shortcut hints.
pub fn measure_menu_popup_width(
    rows: &[(&str, Option<&str>)],
    has_leading_slot: bool,
    max_width: f32,
    window: &Window,
) -> f32 {
    measure_menu_popup_width_with_submenus(rows, has_leading_slot, false, max_width, window)
}

/// Like [`measure_menu_popup_width`], additionally reserving space for a right-aligned submenu
/// chevron when `has_submenu` is `true`.
pub fn measure_menu_popup_width_with_submenus(
    rows: &[(&str, Option<&str>)],
    has_leading_slot: bool,
    has_submenu: bool,
    max_width: f32,
    window: &Window,
) -> f32 {
    let mapped: Vec<MenuRowMeasure<'_>> = rows
        .iter()
        .map(|&(label, hint)| MenuRowMeasure {
            label,
            hint,
            subtitle: None,
            subtitle_has_leading: false,
        })
        .collect();
    measure_menu_rows_width(&mapped, has_leading_slot, has_submenu, max_width, window)
}

/// Measures outer logical pixel width for 1-line and 2-line `PopupShell` menu rows.
pub fn measure_menu_rows_width(
    rows: &[MenuRowMeasure<'_>],
    has_leading_slot: bool,
    has_submenu: bool,
    max_width: f32,
    window: &Window,
) -> f32 {
    let text_style = window.text_style();
    let font = text_style.font();
    let color = text_style.color;
    let text_system = window.text_system();
    let mut widest_content_px = 0.0_f32;

    for row in rows {
        let label_text: SharedString = row.label.to_string().into();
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

        let hint_w = match row.hint {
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

        let subtitle_w = match row.subtitle {
            Some(sub) if !sub.is_empty() => {
                let sub_text: SharedString = sub.to_string().into();
                let sub_run = TextRun {
                    len: sub_text.len(),
                    font: font.clone(),
                    color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let sub_icon_px = if row.subtitle_has_leading {
                    MENU_ITEM_SUBTITLE_ICON_PX + MENU_ITEM_SUBTITLE_GAP_PX
                } else {
                    0.0
                };
                sub_icon_px
                    + f32::from(
                        text_system
                            .shape_line(sub_text, px(MENU_ITEM_HINT_TEXT_SIZE_PX), &[sub_run], None)
                            .width,
                    )
                    .ceil()
            }
            _ => 0.0,
        };

        widest_content_px = widest_content_px.max(label_w + hint_w).max(subtitle_w);
    }

    let leading_px = if has_leading_slot {
        MENU_ITEM_LEADING_SLOT_PX + MENU_ITEM_GAP_PX
    } else {
        0.0
    };
    let trailing_px = if has_submenu {
        MENU_ITEM_SUBMENU_GAP_PX + MENU_ITEM_SUBMENU_CHEVRON_PX
    } else {
        0.0
    };
    let chrome_px =
        2.0 * (MENU_POPUP_BORDER_PX + MENU_POPUP_PADDING_PX + MENU_ITEM_HORIZONTAL_PADDING_PX);
    (widest_content_px + leading_px + trailing_px + chrome_px)
        .ceil()
        .min(max_width)
}

#[derive(Clone)]
pub enum MenuItemLeading {
    Icon(IconGlyph),
    Image(Arc<RenderImage>),
    Check(bool),
}

#[derive(Clone)]
pub enum MenuItemSubtitleLeading {
    Icon(IconGlyph),
    Image(Arc<RenderImage>),
}

#[derive(Clone)]
pub struct MenuItemSubtitle {
    pub text: SharedString,
    pub leading: Option<MenuItemSubtitleLeading>,
}

#[derive(IntoElement)]
pub struct MenuItem {
    id: ElementId,
    label: SharedString,
    hint: Option<SharedString>,
    subtitle: Option<MenuItemSubtitle>,
    leading: Option<MenuItemLeading>,
    reserve_leading_slot: bool,
    has_submenu: bool,
    submenu_open: bool,
    danger: bool,
    disabled: bool,
    palette: UiPalette,
    on_click: Option<ClickHandler>,
    on_hover: Option<HoverHandler>,
    test_probe: Option<Rc<RefCell<PopupTestProbeState>>>,
}

impl MenuItem {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            hint: None,
            subtitle: None,
            leading: None,
            reserve_leading_slot: false,
            has_submenu: false,
            submenu_open: false,
            danger: false,
            disabled: false,
            palette: UiPalette::default(),
            on_click: None,
            on_hover: None,
            test_probe: None,
        }
    }

    fn is_two_line(&self) -> bool {
        self.subtitle.is_some()
    }

    fn with_test_probe(mut self, probe: Option<Rc<RefCell<PopupTestProbeState>>>) -> Self {
        self.test_probe = probe;
        self
    }

    pub fn subtitle(mut self, text: impl Into<SharedString>) -> Self {
        self.subtitle = Some(MenuItemSubtitle {
            text: text.into(),
            leading: None,
        });
        self
    }

    pub fn subtitle_with_leading(
        mut self,
        text: impl Into<SharedString>,
        leading: Option<MenuItemSubtitleLeading>,
    ) -> Self {
        self.subtitle = Some(MenuItemSubtitle {
            text: text.into(),
            leading,
        });
        self
    }

    pub fn submenu(mut self, has_submenu: bool) -> Self {
        self.has_submenu = has_submenu;
        self
    }

    pub fn submenu_open(mut self, open: bool) -> Self {
        self.submenu_open = open;
        self
    }

    pub fn on_hover(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_hover = Some(Box::new(handler));
        self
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

    #[cfg(test)]
    pub(crate) fn leading_icon(&self) -> Option<IconGlyph> {
        match self.leading {
            Some(MenuItemLeading::Icon(glyph)) => Some(glyph),
            _ => None,
        }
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
        let subtitle = self.subtitle;
        let disabled = self.disabled;
        let has_submenu = self.has_submenu;
        let submenu_open = self.submenu_open;
        let on_click = self.on_click;
        let on_hover = self.on_hover;
        let probe_meta = self.test_probe.map(|slot| {
            (
                slot,
                sanitize_tsv_field(&format_element_id(&id)),
                sanitize_tsv_field(label.as_ref()),
                subtitle
                    .as_ref()
                    .map(|s| sanitize_tsv_field(s.text.as_ref()))
                    .unwrap_or_default(),
            )
        });

        InteractiveMotion::new(id.clone(), move |frame| {
            let hover_t = frame.hover.max(frame.active);
            let cur_fg = lerp_hsla(fg, hover_fg, hover_t);
            let cur_bg = lerp_optional_hsla(None, Some(hover_bg), hover_t)
                .map(|c| apply_press_tint(c, frame.press));
            let item_h = if subtitle.is_some() {
                MENU_TWO_LINE_ITEM_HEIGHT_PX
            } else {
                MENU_ITEM_HEIGHT_PX
            };

            let mut row = div()
                .id(id)
                .w_full()
                .h(px(item_h))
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

            if let Some((slot, item_id, item_label, item_subtitle)) = probe_meta {
                row = row.relative().child(
                    canvas(
                        move |bounds, window, _cx| {
                            let scale = window.scale_factor();
                            let x = f32::from(bounds.origin.x) * scale;
                            let y = f32::from(bounds.origin.y) * scale;
                            let w = f32::from(bounds.size.width) * scale;
                            let h = f32::from(bounds.size.height) * scale;
                            slot.borrow_mut().records.push(PopupTestItemRecord {
                                id: item_id.clone(),
                                label: item_label.clone(),
                                subtitle: item_subtitle.clone(),
                                disabled,
                                center_x_px: (x + w * 0.5).round() as i32,
                                center_y_px: (y + h * 0.5).round() as i32,
                                width_px: w.round() as i32,
                                height_px: h.round() as i32,
                            });
                        },
                        |_bounds, (), _window, _cx| {},
                    )
                    .absolute()
                    .inset_0(),
                );
            }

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
                        slot = slot.child(VectorIcon::new(glyph).size(MENU_ITEM_ICON_SIZE_PX));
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
                        slot = slot
                            .child(VectorIcon::new(IconGlyph::Check).size(MENU_ITEM_ICON_SIZE_PX));
                    }
                    Some(MenuItemLeading::Check(false)) | None => {}
                }
                row = row.child(slot);
            }

            if let Some(sub) = subtitle {
                let sub_fg = lerp_hsla(p.text_subtle, p.text_primary, hover_t);
                let mut sub_row = div()
                    .w_full()
                    .min_w(px(0.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(MENU_ITEM_SUBTITLE_GAP_PX))
                    .text_size(px(MENU_ITEM_HINT_TEXT_SIZE_PX))
                    .line_height(px(15.0))
                    .text_color(sub_fg);
                match sub.leading {
                    Some(MenuItemSubtitleLeading::Icon(glyph)) => {
                        sub_row = sub_row.child(
                            div()
                                .w(px(MENU_ITEM_SUBTITLE_ICON_PX))
                                .h(px(MENU_ITEM_SUBTITLE_ICON_PX))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(VectorIcon::new(glyph).size(MENU_ITEM_SUBTITLE_ICON_PX)),
                        );
                    }
                    Some(MenuItemSubtitleLeading::Image(image)) => {
                        sub_row = sub_row.child(
                            img(image)
                                .w(px(MENU_ITEM_SUBTITLE_ICON_PX))
                                .h(px(MENU_ITEM_SUBTITLE_ICON_PX))
                                .flex_shrink_0()
                                .rounded(px(2.0)),
                        );
                    }
                    None => {}
                }
                sub_row = sub_row.child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .truncate()
                        .child(UiLabel::new(sub.text)),
                );
                row = row.child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .justify_center()
                        .gap(px(2.0))
                        .child(
                            div()
                                .w_full()
                                .min_w(px(0.0))
                                .truncate()
                                .child(UiLabel::new(label)),
                        )
                        .child(sub_row),
                );
            } else {
                row = row.child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .truncate()
                        .child(UiLabel::new(label)),
                );
            }

            if let Some(hint_str) = hint {
                row = row.child(
                    div()
                        .flex_shrink_0()
                        .ml(px(4.0))
                        .text_size(px(MENU_ITEM_HINT_TEXT_SIZE_PX))
                        .text_color(p.text_subtle)
                        .child(UiLabel::new(hint_str)),
                );
            }

            if has_submenu {
                let chevron_color = lerp_hsla(p.text_subtle, hover_fg, hover_t);
                row = row.child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(chevron_color)
                        .child(
                            VectorIcon::new(IconGlyph::ChevronRight)
                                .size(MENU_ITEM_SUBMENU_CHEVRON_PX),
                        ),
                );
            }

            if let Some(hover_handler) = on_hover {
                row = row.on_hover(move |hovered, window, cx| {
                    hover_handler(*hovered, window, cx);
                });
            }

            if disabled {
                row.opacity(0.45)
            } else if let Some(handler) = on_click {
                row.on_click(handler)
            } else {
                row
            }
        })
        .active(submenu_open)
        .active_spring(Some(effects_fast_spring()))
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
    closing: bool,
    animate: bool,
    enter_offset_x: f32,
    enter_offset_y: f32,
    palette: UiPalette,
    scroll_handle: Option<ScrollHandle>,
    on_key_down: Option<KeyDownHandler>,
    entries: Vec<PopupShellEntry>,
}

impl PopupShell {
    pub fn new(focus_handle: FocusHandle) -> Self {
        Self {
            focus_handle,
            close_on_escape: true,
            closing: false,
            animate: true,
            enter_offset_x: 0.0,
            enter_offset_y: -4.0,
            palette: UiPalette::default(),
            scroll_handle: None,
            on_key_down: None,
            entries: Vec::new(),
        }
    }

    pub fn scroll_handle(mut self, scroll_handle: Option<ScrollHandle>) -> Self {
        self.scroll_handle = scroll_handle;
        self
    }

    pub fn closing(mut self, closing: bool) -> Self {
        self.closing = closing;
        self
    }

    pub fn animate(mut self, enabled: bool) -> Self {
        self.animate = enabled;
        self
    }

    pub fn enter_offset(mut self, x: f32, y: f32) -> Self {
        self.enter_offset_x = x;
        self.enter_offset_y = y;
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
        let popup_test_dir = test_popup_dir();
        let probe_state = popup_test_dir.map(|_| {
            let mut one_line_items = 0usize;
            let mut two_line_items = 0usize;
            let mut dividers = 0usize;
            for entry in &self.entries {
                match entry {
                    PopupShellEntry::Item(item) if item.is_two_line() => two_line_items += 1,
                    PopupShellEntry::Item(_) | PopupShellEntry::Custom(_) => one_line_items += 1,
                    PopupShellEntry::Divider => dividers += 1,
                }
            }
            Rc::new(RefCell::new(PopupTestProbeState {
                one_line_items,
                two_line_items,
                dividers,
                records: Vec::with_capacity(one_line_items + two_line_items),
                last_written: String::new(),
            }))
        });
        let children: Vec<AnyElement> = self
            .entries
            .into_iter()
            .map(|entry| match entry {
                PopupShellEntry::Item(item) => item
                    .reserve_leading_slot(reserve_leading)
                    .with_test_probe(probe_state.clone())
                    .into_any_element(),
                PopupShellEntry::Divider => Divider::menu().palette(p).into_any_element(),
                PopupShellEntry::Custom(el) => el,
            })
            .collect();

        let enter_offset_x = self.enter_offset_x;
        let enter_offset_y = self.enter_offset_y;
        let closing = self.closing;
        let animate = self.animate;
        let content_base = div().w_full().flex().flex_col().children(children);
        let content = if !animate {
            content_base.into_any_element()
        } else if closing {
            content_base
                .with_animation(
                    "popup-shell-content-exit",
                    Animation::new(POPUP_EXIT_DURATION).with_easing(m3_emphasized_accelerate),
                    move |el, t| {
                        let el = if enter_offset_x != 0.0 {
                            el.ml(px(enter_offset_x * t))
                        } else {
                            el
                        };
                        if enter_offset_y != 0.0 {
                            el.mt(px(enter_offset_y * t))
                        } else {
                            el
                        }
                    },
                )
                .into_any_element()
        } else {
            content_base
                .with_animation(
                    "popup-shell-content-enter",
                    Animation::new(POPUP_ENTER_DURATION).with_easing(m3_emphasized_decelerate),
                    move |el, t| {
                        let rem = 1.0 - t;
                        let el = if enter_offset_x != 0.0 {
                            el.ml(px(enter_offset_x * rem))
                        } else {
                            el
                        };
                        if enter_offset_y != 0.0 {
                            el.mt(px(enter_offset_y * rem))
                        } else {
                            el
                        }
                    },
                )
                .into_any_element()
        };

        let scroll_handle = self.scroll_handle;
        let mut root = div()
            .size_full()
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
                    crate::platform::remove_gpui_window_cleanly(window);
                    return;
                }
                if let Some(ref handler) = extra_handler {
                    handler(event, window, cx);
                }
            });
        if scroll_handle.is_none() {
            root = root.p(px(MENU_POPUP_PADDING_PX));
        }
        if let Some(ref probe_state) = probe_state {
            let before_state = probe_state.clone();
            root = root.relative().child(
                canvas(
                    move |_bounds, _window, _cx| {
                        before_state.borrow_mut().records.clear();
                    },
                    |_bounds, (), _window, _cx| {},
                )
                .absolute()
                .inset_0(),
            );
        }
        root = if let Some(handle) = scroll_handle {
            root.child(SelectMenuScrollHost {
                id: ElementId::Name(SharedString::from("popup-shell-scroll-host")),
                scroll_id: ElementId::Name(SharedString::from("popup-shell-scroll")),
                scrollbar_id: ElementId::Name(SharedString::from("popup-shell-scrollbar")),
                palette: p,
                overlay: system_prefers_overlay_scrollbars(),
                scroll_handle: Some(handle),
                rows: Some(vec![content.into_any_element()]),
            })
        } else {
            root.child(content)
        };
        if let (Some(dir), Some(after_state)) = (popup_test_dir, probe_state) {
            root = root.child(
                canvas(
                    move |_bounds, window, _cx| {
                        let hwnd = crate::platform::raw_window_hwnd_usize(window);
                        if hwnd == 0 {
                            return;
                        }
                        let scale = window.scale_factor();
                        let vp = window.viewport_size();
                        let cw = (f32::from(vp.width) * scale).round() as i32;
                        let ch = (f32::from(vp.height) * scale).round() as i32;
                        let mut state = after_state.borrow_mut();
                        let mut out = format!(
                            "size\t{cw}\t{ch}\t{scale:.4}\t{}\t{}\t{}\n",
                            state.one_line_items, state.two_line_items, state.dividers
                        );
                        for rec in &state.records {
                            use std::fmt::Write as _;
                            let dis = u8::from(rec.disabled);
                            let _ = writeln!(
                                out,
                                "item\t{}\t{}\t{}\t{dis}\t{}\t{}\t{}\t{}",
                                rec.id,
                                rec.label,
                                rec.subtitle,
                                rec.center_x_px,
                                rec.center_y_px,
                                rec.width_px,
                                rec.height_px,
                            );
                        }
                        let target = dir.join(format!("popup_{hwnd}.tsv"));
                        if state.last_written != out || !target.exists() {
                            let _ = std::fs::create_dir_all(dir);
                            let tmp = dir.join(format!("popup_{hwnd}.tmp"));
                            if std::fs::write(&tmp, out.as_bytes()).is_ok()
                                && std::fs::rename(&tmp, &target).is_ok()
                            {
                                state.last_written = out;
                            }
                        }
                    },
                    |_bounds, (), _window, _cx| {},
                )
                .absolute()
                .inset_0(),
            );
        }
        if !animate {
            root.into_any_element()
        } else if closing {
            root.with_animation(
                "popup-shell-exit",
                Animation::new(POPUP_EXIT_DURATION).with_easing(m3_emphasized_accelerate),
                |el, t| el.opacity(1.0 - t),
            )
            .into_any_element()
        } else {
            root.with_animation(
                "popup-shell-enter",
                Animation::new(POPUP_ENTER_DURATION).with_easing(m3_emphasized_decelerate),
                gpui::Styled::opacity,
            )
            .into_any_element()
        }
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
                    crate::platform::remove_gpui_window_cleanly(window);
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
