use gpui::{
    App, Context, FocusHandle, IntoElement, KeyDownEvent, MouseButton, Render, SharedString,
    Window, div, prelude::*, px,
};
use std::rc::Rc;
use vetra_core::{Language, ToolbarItem};

use crate::motion::{InteractiveMotion, apply_press_tint, lerp_hsla};
use crate::widgets::{
    Button, ButtonSize, ButtonVariant, IconGlyph, UiLabel, UiPalette, VectorIcon,
    sync_window_hover_state,
};

pub const CUSTOMIZE_TOOLBAR_PALETTE_WIDTH: f32 = 468.0;
pub const CUSTOMIZE_TOOLBAR_PALETTE_MIN_HEIGHT: f32 = 220.0;
const CUSTOMIZE_PALETTE_TILE_WIDTH_PX: f32 = 102.0;
const CUSTOMIZE_PALETTE_TILE_HEIGHT_PX: f32 = 76.0;
const CUSTOMIZE_PALETTE_TILE_GAP_PX: f32 = 8.0;
const CUSTOMIZE_PALETTE_COLS: usize = 4;
// Header (~60px) + drop-zone padding (24px) + footer (~54px) + outer padding (32px) + borders (2px).
const CUSTOMIZE_PALETTE_CHROME_HEIGHT_PX: f32 = 172.0;

pub fn compute_customize_palette_height(item_count: usize) -> f32 {
    let rows = item_count.max(1).div_ceil(CUSTOMIZE_PALETTE_COLS);
    let grid_h = rows as f32 * CUSTOMIZE_PALETTE_TILE_HEIGHT_PX
        + rows.saturating_sub(1) as f32 * CUSTOMIZE_PALETTE_TILE_GAP_PX;
    (CUSTOMIZE_PALETTE_CHROME_HEIGHT_PX + grid_h).max(CUSTOMIZE_TOOLBAR_PALETTE_MIN_HEIGHT)
}

fn toolbar_item_label(item: ToolbarItem, language: Language) -> &'static str {
    let s = language.strings();
    match item {
        ToolbarItem::TabStrip => s.toolbar_item_tab_strip,
        ToolbarItem::Back => s.toolbar_item_back,
        ToolbarItem::Forward => s.toolbar_item_forward,
        ToolbarItem::Reload => s.toolbar_item_reload,
        ToolbarItem::AddressBar => s.toolbar_item_address_bar,
        ToolbarItem::History => s.toolbar_item_history,
        ToolbarItem::Menu => s.toolbar_item_menu,
        ToolbarItem::Spacer => s.toolbar_item_spacer,
    }
}

pub(crate) fn toolbar_item_icon(item: ToolbarItem) -> IconGlyph {
    match item {
        ToolbarItem::TabStrip => IconGlyph::PanelTop,
        ToolbarItem::Back => IconGlyph::ArrowLeft,
        ToolbarItem::Forward => IconGlyph::ArrowRight,
        ToolbarItem::Reload => IconGlyph::RotateCw,
        ToolbarItem::AddressBar => IconGlyph::Search,
        ToolbarItem::History => IconGlyph::History,
        ToolbarItem::Menu => IconGlyph::Menu,
        ToolbarItem::Spacer => IconGlyph::Spacer,
    }
}

type ToolbarDragCallback = Rc<dyn Fn(ToolbarItem, &mut App)>;

/// Centered floating customization palette (`WindowKind::PopUp`) shown while toolbar
/// customization mode is active. Displays repeatable items (such as `Spacer`) plus any
/// unique items currently removed from toolbars, acts as a drop target for removing items,
/// and provides `Reset` and `Done` actions without shifting the web page underneath.
pub struct CustomizeToolbarBarView {
    focus_handle: FocusHandle,
    palette: UiPalette,
    language: Language,
    is_default_order: bool,
    available_items: Vec<ToolbarItem>,
    drop_hover: bool,
    on_start_drag: ToolbarDragCallback,
    on_reset: Rc<dyn Fn(&mut App)>,
    on_done: Rc<dyn Fn(&mut App)>,
}

impl CustomizeToolbarBarView {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        palette: UiPalette,
        language: Language,
        is_default_order: bool,
        available_items: Vec<ToolbarItem>,
        on_start_drag: ToolbarDragCallback,
        on_reset: Rc<dyn Fn(&mut App)>,
        on_done: Rc<dyn Fn(&mut App)>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            palette,
            language,
            is_default_order,
            available_items,
            drop_hover: false,
            on_start_drag,
            on_reset,
            on_done,
        }
    }

    pub fn set_palette(&mut self, palette: UiPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    pub fn set_language(&mut self, language: Language, cx: &mut Context<Self>) {
        self.language = language;
        cx.notify();
    }

    pub fn set_is_default_order(&mut self, is_default_order: bool, cx: &mut Context<Self>) {
        if self.is_default_order == is_default_order {
            return;
        }
        self.is_default_order = is_default_order;
        cx.notify();
    }

    pub fn set_available_items(
        &mut self,
        available_items: Vec<ToolbarItem>,
        cx: &mut Context<Self>,
    ) {
        if self.available_items == available_items {
            return;
        }
        self.available_items = available_items;
        cx.notify();
    }

    pub fn set_drop_hover(&mut self, drop_hover: bool, cx: &mut Context<Self>) {
        if self.drop_hover == drop_hover {
            return;
        }
        self.drop_hover = drop_hover;
        cx.notify();
    }
}

impl Render for CustomizeToolbarBarView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        let p = self.palette;
        let strings = self.language.strings();
        let on_reset = self.on_reset.clone();
        let on_done = self.on_done.clone();
        let drop_accent: gpui::Hsla = gpui::rgba(0x60a5faff).into();

        let mut reset_btn = Button::new("customize-toolbar-reset", strings.toolbar_customize_reset)
            .palette(p)
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::Sm)
            .disabled(self.is_default_order);
        if !self.is_default_order {
            reset_btn = reset_btn.on_click(cx.listener(move |_this, _, _window, cx| {
                on_reset(cx);
            }));
        }

        let on_done_key = on_done.clone();
        let done_btn = Button::new("customize-toolbar-done", strings.toolbar_customize_done)
            .palette(p)
            .primary()
            .size(ButtonSize::Sm)
            .on_click(cx.listener(move |_this, _, window, cx| {
                window.remove_window();
                on_done(cx);
            }));

        let mut grid = div()
            .w_full()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_start()
            .gap(px(CUSTOMIZE_PALETTE_TILE_GAP_PX));

        for &item in &self.available_items {
            let label = toolbar_item_label(item, self.language);
            let icon = toolbar_item_icon(item);
            let is_repeatable = item.is_repeatable();
            let badge_text = strings.toolbar_item_repeatable_badge;
            let on_drag = self.on_start_drag.clone();
            let tile_id = gpui::ElementId::Name(SharedString::from(format!(
                "customize-palette-item-{}",
                item.config_key()
            )));
            let on_mouse_down =
                cx.listener(move |_this, _event: &gpui::MouseDownEvent, _window, cx| {
                    on_drag(item, cx);
                    cx.stop_propagation();
                });
            grid = grid.child(InteractiveMotion::new(tile_id.clone(), move |frame| {
                let base_bg = lerp_hsla(p.popup_bg, p.text_strong, 0.075);
                let bg = lerp_hsla(base_bg, p.popup_item_hover_bg, frame.hover);
                let bg = apply_press_tint(bg, frame.press);
                let base_border = lerp_hsla(p.popup_border, p.text_strong, 0.14);
                let border_col = lerp_hsla(base_border, drop_accent, frame.hover * 0.75);
                let fg = lerp_hsla(p.text_primary, p.text_strong, frame.hover);
                let mut tile = div()
                    .id(tile_id)
                    .w(px(CUSTOMIZE_PALETTE_TILE_WIDTH_PX))
                    .h(px(CUSTOMIZE_PALETTE_TILE_HEIGHT_PX))
                    .px(px(6.0))
                    .py(px(8.0))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(4.0))
                    .rounded(px(7.0))
                    .border_1()
                    .border_color(border_col)
                    .bg(bg)
                    .text_color(fg)
                    .cursor_default()
                    .on_mouse_down(MouseButton::Left, on_mouse_down)
                    .child(
                        div()
                            .w(px(28.0))
                            .h(px(28.0))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.0))
                            .text_color(fg)
                            .child(VectorIcon::new(icon).size(17.0)),
                    )
                    .child(
                        div()
                            .w_full()
                            .text_size(px(12.0))
                            .line_height(px(14.0))
                            .text_color(fg)
                            .text_center()
                            .truncate()
                            .child(UiLabel::new(label)),
                    );
                if is_repeatable {
                    tile = tile.child(
                        div()
                            .text_size(px(10.0))
                            .line_height(px(11.0))
                            .text_color(p.text_muted)
                            .text_center()
                            .truncate()
                            .child(UiLabel::new(badge_text)),
                    );
                }
                tile
            }));
        }

        let drop_zone_border = if self.drop_hover {
            drop_accent
        } else {
            p.popup_border
        };
        let drop_zone_bg = if self.drop_hover {
            drop_accent.opacity(0.14)
        } else {
            p.text_primary.opacity(0.03)
        };

        let drop_zone = div()
            .w_full()
            .flex_1()
            .min_h(px(CUSTOMIZE_PALETTE_TILE_HEIGHT_PX + 24.0))
            .p(px(12.0))
            .rounded(px(8.0))
            .border_1()
            .when(self.drop_hover, |el| el.border_dashed())
            .border_color(drop_zone_border)
            .bg(drop_zone_bg)
            .flex()
            .flex_col()
            .items_start()
            .justify_between()
            .gap(px(8.0))
            .child(grid)
            .when(self.drop_hover, |el| {
                el.child(
                    div()
                        .w_full()
                        .text_size(px(12.0))
                        .line_height(px(16.0))
                        .text_color(drop_accent)
                        .text_center()
                        .child(UiLabel::new(strings.toolbar_customize_drop_hint)),
                )
            });

        div()
            .id("customize-toolbar-floating-bar")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(move |_this, event: &KeyDownEvent, window, cx| {
                let ks = &event.keystroke;
                if !ks.modifiers.control
                    && !ks.modifiers.platform
                    && !ks.modifiers.alt
                    && !ks.modifiers.shift
                    && ks.key.eq_ignore_ascii_case("escape")
                {
                    window.remove_window();
                    on_done_key(cx);
                    cx.stop_propagation();
                }
            }))
            .size_full()
            .rounded(px(8.0))
            .border_1()
            .border_color(lerp_hsla(p.popup_border, p.text_strong, 0.18))
            .bg(lerp_hsla(p.popup_bg, p.text_strong, 0.035))
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(15.0))
                            .line_height(px(20.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(p.text_strong)
                            .child(UiLabel::new(strings.toolbar_customize_title)),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .line_height(px(16.0))
                            .text_color(p.text_muted)
                            .child(UiLabel::new(strings.toolbar_customize_hint)),
                    ),
            )
            .child(drop_zone)
            .child(
                div()
                    .w_full()
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .child(reset_btn)
                    .child(done_btn),
            )
    }
}

pub fn toolbar_drag_ghost_size(item: ToolbarItem) -> (f32, f32) {
    match item {
        ToolbarItem::Back
        | ToolbarItem::Forward
        | ToolbarItem::Reload
        | ToolbarItem::History
        | ToolbarItem::Menu => (34.0, 30.0),
        ToolbarItem::Spacer => (28.0, 28.0),
        ToolbarItem::AddressBar | ToolbarItem::TabStrip => (148.0, 30.0),
    }
}

/// Click-through floating preview (`WindowKind::PopUp`) rendered under the cursor while
/// dragging a toolbar item from either a toolbar or the customization palette, sized to
/// resemble the actual toolbar element so placement stays easy to read.
pub struct ToolbarDragGhostView {
    palette: UiPalette,
    language: Language,
    item: ToolbarItem,
}

impl ToolbarDragGhostView {
    pub fn new(palette: UiPalette, language: Language, item: ToolbarItem) -> Self {
        Self {
            palette,
            language,
            item,
        }
    }

    pub fn set_state(
        &mut self,
        palette: UiPalette,
        language: Language,
        item: ToolbarItem,
        cx: &mut Context<Self>,
    ) {
        if self.palette == palette && self.language == language && self.item == item {
            return;
        }
        self.palette = palette;
        self.language = language;
        self.item = item;
        cx.notify();
    }
}

impl Render for ToolbarDragGhostView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let icon = toolbar_item_icon(self.item);
        let accent: gpui::Hsla = gpui::rgba(0x60a5faff).into();
        let bg = lerp_hsla(p.popup_bg, p.text_strong, 0.085);

        match self.item {
            ToolbarItem::Back
            | ToolbarItem::Forward
            | ToolbarItem::Reload
            | ToolbarItem::History
            | ToolbarItem::Menu => div()
                .id("toolbar-drag-ghost")
                .size_full()
                .rounded(px(8.0))
                .border_1()
                .border_color(accent)
                .bg(bg.opacity(0.95))
                .flex()
                .items_center()
                .justify_center()
                .text_color(p.text_strong)
                .child(VectorIcon::new(icon).size(15.0)),
            ToolbarItem::Spacer => div()
                .id("toolbar-drag-ghost")
                .size_full()
                .rounded(px(8.0))
                .border_1()
                .border_dashed()
                .border_color(accent)
                .bg(bg.opacity(0.65)),
            ToolbarItem::AddressBar | ToolbarItem::TabStrip => {
                let label = toolbar_item_label(self.item, self.language);
                div()
                    .id("toolbar-drag-ghost")
                    .size_full()
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(accent)
                    .bg(bg.opacity(0.95))
                    .px(px(10.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .text_color(p.text_strong)
                    .child(VectorIcon::new(icon).size(14.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.0))
                            .line_height(px(14.0))
                            .text_color(p.text_strong)
                            .truncate()
                            .child(UiLabel::new(label)),
                    )
            }
        }
    }
}
