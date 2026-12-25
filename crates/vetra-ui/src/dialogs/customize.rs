use gpui::{
    AnyElement, App, Bounds, Context, Element, ElementId, FocusHandle, GlobalElementId,
    InspectorElementId, IntoElement, KeyDownEvent, LayoutId, MouseButton, Pixels, Render,
    SharedString, Window, div, prelude::*, px,
};
use std::rc::Rc;
use std::time::Instant;
use vetra_core::{AppSettings, Language, MenuButtonIcon, ToolbarItem};

use crate::motion::{
    ICON_SWAP_DURATION, InteractiveMotion, apply_press_tint, lerp_hsla, m3_emphasized_decelerate,
};
use crate::widgets::{
    AnimatedCollapse, AnimatedHorizontalReveal, AppIcon, Button, ButtonSize, ButtonVariant,
    Checkbox, IconGlyph, UiLabel, UiPalette, VectorIcon, sync_window_hover_state,
};

pub const CUSTOMIZE_TOOLBAR_PALETTE_WIDTH: f32 = 468.0;
pub const CUSTOMIZE_TOOLBAR_PALETTE_MIN_HEIGHT: f32 = 310.0;
const CUSTOMIZE_PALETTE_TILE_WIDTH_PX: f32 = 102.0;
const CUSTOMIZE_PALETTE_TILE_HEIGHT_PX: f32 = 76.0;
const CUSTOMIZE_PALETTE_TILE_GAP_PX: f32 = 8.0;
const CUSTOMIZE_PALETTE_COLS: usize = 4;
// Stationary chrome budget so expanding/collapsing the logo sub-options inside
// `AnimatedCollapse` smoothly shares vertical space with `drop_zone` without
// calling `SetWindowPos` or jumping the floating `HWND`.
const CUSTOMIZE_PALETTE_CHROME_HEIGHT_PX: f32 = 266.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuButtonIconConfig {
    pub icon: MenuButtonIcon,
    pub logo_color: bool,
    pub logo_chevron: bool,
}

impl Default for MenuButtonIconConfig {
    fn default() -> Self {
        Self {
            icon: MenuButtonIcon::Bars,
            logo_color: false,
            logo_chevron: true,
        }
    }
}

impl MenuButtonIconConfig {
    pub fn from_settings(settings: &AppSettings) -> Self {
        Self {
            icon: settings.menu_button_icon,
            logo_color: settings.menu_button_logo_color,
            logo_chevron: settings.menu_button_logo_chevron,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuPrimaryVisual {
    Glyph(IconGlyph),
    ColorLogo,
}

impl MenuPrimaryVisual {
    pub(crate) const fn from_config(cfg: MenuButtonIconConfig) -> Self {
        match cfg.icon {
            MenuButtonIcon::Bars => Self::Glyph(IconGlyph::Menu),
            MenuButtonIcon::VerticalDots => Self::Glyph(IconGlyph::MoreVertical),
            MenuButtonIcon::HorizontalDots => Self::Glyph(IconGlyph::MoreHorizontal),
            MenuButtonIcon::Logo if cfg.logo_color => Self::ColorLogo,
            MenuButtonIcon::Logo => Self::Glyph(IconGlyph::VetraLogo),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct MenuIconSwapFrame {
    pub(crate) outgoing: Option<(MenuPrimaryVisual, f32, f32)>,
    pub(crate) incoming: (MenuPrimaryVisual, f32, f32),
    pub(crate) animating: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct MenuIconSwapState {
    current: MenuPrimaryVisual,
    outgoing: Option<(MenuPrimaryVisual, std::time::Instant)>,
}

impl MenuIconSwapState {
    pub(crate) const fn new(initial: MenuPrimaryVisual) -> Self {
        Self {
            current: initial,
            outgoing: None,
        }
    }

    pub(crate) fn step(
        &mut self,
        target: MenuPrimaryVisual,
        now: Instant,
        reduce_motion: bool,
    ) -> MenuIconSwapFrame {
        if reduce_motion {
            self.current = target;
            self.outgoing = None;
            return MenuIconSwapFrame {
                outgoing: None,
                incoming: (target, 1.0, 1.0),
                animating: false,
            };
        }

        if target != self.current {
            self.outgoing = Some((self.current, now));
            self.current = target;
        }

        if let Some((out_vis, started_at)) = self.outgoing {
            let raw_t = (now.saturating_duration_since(started_at).as_secs_f32()
                / ICON_SWAP_DURATION.as_secs_f32())
            .clamp(0.0, 1.0);
            if raw_t >= 1.0 {
                self.outgoing = None;
            } else {
                let ease = m3_emphasized_decelerate(raw_t);
                let out_alpha = (1.0 - ease).clamp(0.0, 1.0);
                let out_scale = 1.0 - 0.16 * ease;
                let in_alpha = ease.clamp(0.0, 1.0);
                let in_scale = 0.84 + 0.16 * ease;
                return MenuIconSwapFrame {
                    outgoing: Some((out_vis, out_alpha, out_scale)),
                    incoming: (self.current, in_alpha, in_scale),
                    animating: true,
                };
            }
        }

        MenuIconSwapFrame {
            outgoing: None,
            incoming: (self.current, 1.0, 1.0),
            animating: false,
        }
    }
}

pub(crate) const fn menu_button_shows_chevron(cfg: MenuButtonIconConfig) -> bool {
    matches!(cfg.icon, MenuButtonIcon::Logo) && cfg.logo_chevron
}

fn render_primary_visual_layer(
    visual: MenuPrimaryVisual,
    icon_size_px: f32,
    opacity: f32,
    scale: f32,
) -> AnyElement {
    match visual {
        MenuPrimaryVisual::Glyph(glyph) => {
            let size_px = if glyph == IconGlyph::VetraLogo {
                icon_size_px + 1.0
            } else {
                icon_size_px
            };
            VectorIcon::new(glyph)
                .size(size_px)
                .opacity(opacity)
                .scale(scale)
                .into_any_element()
        }
        MenuPrimaryVisual::ColorLogo => div()
            .flex()
            .items_center()
            .justify_center()
            .opacity(opacity.clamp(0.0, 1.0))
            .child(AppIcon::new(icon_size_px + 1.0))
            .into_any_element(),
    }
}

struct AnimatedMenuPrimaryIcon {
    id: ElementId,
    target: MenuPrimaryVisual,
    icon_size_px: f32,
}

impl AnimatedMenuPrimaryIcon {
    fn new(id: impl Into<ElementId>, target: MenuPrimaryVisual, icon_size_px: f32) -> Self {
        Self {
            id: id.into(),
            target,
            icon_size_px,
        }
    }
}

impl Element for AnimatedMenuPrimaryIcon {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let reduce_motion = cx.reduce_motion();
        let target = self.target;
        let icon_size_px = self.icon_size_px;
        let slot_px = icon_size_px + 1.0;

        window.with_element_state(
            global_id.expect("AnimatedMenuPrimaryIcon has ElementId"),
            |state: Option<MenuIconSwapState>, window| {
                let mut state = state.unwrap_or_else(|| MenuIconSwapState::new(target));
                let frame = state.step(target, Instant::now(), reduce_motion);
                if frame.animating {
                    window.request_animation_frame();
                }

                let (in_vis, in_alpha, in_scale) = frame.incoming;
                let mut slot = div()
                    .w(px(slot_px))
                    .h(px(slot_px))
                    .flex_shrink_0()
                    .relative();
                if let Some((out_vis, out_alpha, out_scale)) = frame.outgoing
                    && out_alpha > 0.005
                {
                    slot = slot.child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(render_primary_visual_layer(
                                out_vis,
                                icon_size_px,
                                out_alpha,
                                out_scale,
                            )),
                    );
                }
                if in_alpha > 0.005 {
                    slot = slot.child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(render_primary_visual_layer(
                                in_vis,
                                icon_size_px,
                                in_alpha,
                                in_scale,
                            )),
                    );
                }

                let mut el = slot.into_any_element();
                let layout_id = el.request_layout(window, cx);
                ((layout_id, el), state)
            },
        )
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        child.paint(window, cx);
    }
}

pub(crate) fn render_menu_button_content(
    id_prefix: impl Into<SharedString>,
    cfg: MenuButtonIconConfig,
    icon_size_px: f32,
) -> gpui::Div {
    let prefix: SharedString = id_prefix.into();
    let icon_id = ElementId::Name(SharedString::from(format!("{prefix}-icon")));
    let chevron_id = ElementId::Name(SharedString::from(format!("{prefix}-chevron")));
    let chevron_size = (icon_size_px * 0.72).max(10.0);
    let show_chevron = menu_button_shows_chevron(cfg);

    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .child(AnimatedMenuPrimaryIcon::new(
            icon_id,
            MenuPrimaryVisual::from_config(cfg),
            icon_size_px,
        ))
        .child(
            AnimatedHorizontalReveal::new(chevron_id, show_chevron, move || {
                VectorIcon::new(IconGlyph::ChevronDown).size(chevron_size)
            })
            .leading_gap_px(2.0),
        )
}

pub(crate) fn render_static_menu_button_content(
    cfg: MenuButtonIconConfig,
    icon_size_px: f32,
) -> gpui::Div {
    let mut row = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .child(render_primary_visual_layer(
            MenuPrimaryVisual::from_config(cfg),
            icon_size_px,
            1.0,
            1.0,
        ));
    if menu_button_shows_chevron(cfg) {
        row = row
            .gap(px(2.0))
            .child(VectorIcon::new(IconGlyph::ChevronDown).size((icon_size_px * 0.72).max(10.0)));
    }
    row
}

pub fn compute_customize_palette_height(
    item_count: usize,
    _menu_icon: MenuButtonIconConfig,
) -> f32 {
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
type MenuIconCallback = Rc<dyn Fn(MenuButtonIcon, &mut App)>;
type MenuOptionCallback = Rc<dyn Fn(bool, &mut App)>;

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
    menu_icon: MenuButtonIconConfig,
    drop_hover: bool,
    on_start_drag: ToolbarDragCallback,
    on_set_menu_icon: MenuIconCallback,
    on_set_menu_logo_color: MenuOptionCallback,
    on_set_menu_logo_chevron: MenuOptionCallback,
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
        menu_icon: MenuButtonIconConfig,
        on_start_drag: ToolbarDragCallback,
        on_set_menu_icon: MenuIconCallback,
        on_set_menu_logo_color: MenuOptionCallback,
        on_set_menu_logo_chevron: MenuOptionCallback,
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
            menu_icon,
            drop_hover: false,
            on_start_drag,
            on_set_menu_icon,
            on_set_menu_logo_color,
            on_set_menu_logo_chevron,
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

    pub fn set_menu_icon(&mut self, menu_icon: MenuButtonIconConfig, cx: &mut Context<Self>) {
        if self.menu_icon == menu_icon {
            return;
        }
        self.menu_icon = menu_icon;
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
            .on_click(cx.listener(move |_this, _, _window, cx| {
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
            let menu_icon = self.menu_icon;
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
                            .min_w(px(28.0))
                            .h(px(28.0))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.0))
                            .text_color(fg)
                            .child(if item == ToolbarItem::Menu {
                                render_menu_button_content(
                                    "customize-palette-tile-menu",
                                    menu_icon,
                                    17.0,
                                )
                                .into_any_element()
                            } else {
                                VectorIcon::new(icon).size(17.0).into_any_element()
                            }),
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

        let mut menu_icon_buttons = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .flex_shrink_0();
        for icon_opt in MenuButtonIcon::ALL {
            let selected = self.menu_icon.icon == icon_opt;
            let on_select = self.on_set_menu_icon.clone();
            let btn_key = icon_opt.config_key();
            let btn_id =
                gpui::ElementId::Name(SharedString::from(format!("customize-menu-icon-{btn_key}")));
            let preview_id = SharedString::from(format!("customize-picker-{btn_key}"));
            let preview_cfg = MenuButtonIconConfig {
                icon: icon_opt,
                logo_color: self.menu_icon.logo_color,
                logo_chevron: false,
            };
            let on_click_opt = (!selected).then(|| {
                cx.listener(move |this, _, _window, cx| {
                    this.menu_icon.icon = icon_opt;
                    cx.notify();
                    on_select(icon_opt, cx);
                })
            });
            menu_icon_buttons = menu_icon_buttons.child(
                InteractiveMotion::new(btn_id.clone(), move |frame| {
                    let rest_bg = lerp_hsla(p.popup_bg, p.text_strong, 0.055);
                    let hover_bg = lerp_hsla(rest_bg, p.popup_item_hover_bg, frame.hover);
                    let active_bg = p.accent_bg.opacity(0.22);
                    let bg = lerp_hsla(hover_bg, active_bg, frame.active);
                    let rest_border = lerp_hsla(p.popup_border, p.text_strong, 0.12);
                    let hover_border = lerp_hsla(rest_border, drop_accent, frame.hover * 0.5);
                    let border = lerp_hsla(hover_border, drop_accent, frame.active);
                    let fg = lerp_hsla(
                        lerp_hsla(p.text_primary, p.text_strong, frame.hover),
                        p.text_strong,
                        frame.active,
                    );
                    let mut el = div()
                        .id(btn_id)
                        .min_w(px(34.0))
                        .h(px(30.0))
                        .px(px(7.0))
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

        let is_logo_selected = self.menu_icon.icon == MenuButtonIcon::Logo;
        let logo_color = self.menu_icon.logo_color;
        let logo_chevron = self.menu_icon.logo_chevron;
        let on_color = self.on_set_menu_logo_color.clone();
        let on_chevron = self.on_set_menu_logo_chevron.clone();
        let color_label = strings.toolbar_customize_menu_logo_color;
        let chevron_label = strings.toolbar_customize_menu_logo_chevron;
        let on_color_click = cx.listener(move |this, _, _window, cx| {
            let next = !this.menu_icon.logo_color;
            this.menu_icon.logo_color = next;
            cx.notify();
            on_color(next, cx);
        });
        let on_chevron_click = cx.listener(move |this, _, _window, cx| {
            let next = !this.menu_icon.logo_chevron;
            this.menu_icon.logo_chevron = next;
            cx.notify();
            on_chevron(next, cx);
        });

        let menu_icon_section = div()
            .w_full()
            .flex_shrink_0()
            .px(px(12.0))
            .py(px(8.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(p.popup_border)
            .bg(p.text_primary.opacity(0.03))
            .flex()
            .flex_col()
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.0))
                            .line_height(px(16.0))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(p.text_primary)
                            .truncate()
                            .child(UiLabel::new(strings.toolbar_customize_menu_icon_label)),
                    )
                    .child(menu_icon_buttons),
            )
            .child(
                AnimatedCollapse::new(
                    "customize-menu-logo-options-collapse",
                    is_logo_selected,
                    move || {
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_end()
                            .gap(px(10.0))
                            .child(render_logo_option_pill(
                                "customize-menu-logo-color-row",
                                "customize-menu-logo-color",
                                logo_color,
                                color_label,
                                p,
                                on_color_click,
                            ))
                            .child(render_logo_option_pill(
                                "customize-menu-logo-chevron-row",
                                "customize-menu-logo-chevron",
                                logo_chevron,
                                chevron_label,
                                p,
                                on_chevron_click,
                            ))
                    },
                )
                .fast(true)
                .top_gap_px(8.0),
            );

        div()
            .id("customize-toolbar-floating-bar")
            .track_focus(&self.focus_handle)
            .on_key_down(
                cx.listener(move |_this, event: &KeyDownEvent, _window, cx| {
                    let ks = &event.keystroke;
                    if !ks.modifiers.control
                        && !ks.modifiers.platform
                        && !ks.modifiers.alt
                        && !ks.modifiers.shift
                        && ks.key.eq_ignore_ascii_case("escape")
                    {
                        on_done_key(cx);
                        cx.stop_propagation();
                    }
                }),
            )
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
            .child(menu_icon_section)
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

fn render_logo_option_pill(
    row_id: &'static str,
    checkbox_id: &'static str,
    checked: bool,
    label: &'static str,
    p: UiPalette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    InteractiveMotion::new(row_id, move |frame| {
        let hover_bg = p.popup_item_hover_bg.opacity(0.65 * frame.hover);
        let pill_bg = apply_press_tint(hover_bg, frame.press * 0.65);
        let text_col = lerp_hsla(p.text_primary, p.text_strong, frame.hover);
        div()
            .id(row_id)
            .px(px(6.0))
            .py(px(3.0))
            .rounded(px(6.0))
            .bg(pill_bg)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .cursor_default()
            .on_click(on_click)
            .child(Checkbox::new(checkbox_id, checked).palette(p))
            .child(
                div()
                    .text_size(px(12.0))
                    .line_height(px(16.0))
                    .text_color(text_col)
                    .child(UiLabel::new(label)),
            )
    })
}

pub fn toolbar_drag_ghost_size(item: ToolbarItem) -> (f32, f32) {
    toolbar_drag_ghost_size_for(item, MenuButtonIconConfig::default())
}

pub fn toolbar_drag_ghost_size_for(
    item: ToolbarItem,
    menu_icon: MenuButtonIconConfig,
) -> (f32, f32) {
    match item {
        ToolbarItem::Menu if menu_icon.icon == MenuButtonIcon::Logo && menu_icon.logo_chevron => {
            (46.0, 30.0)
        }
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
    menu_icon: MenuButtonIconConfig,
}

impl ToolbarDragGhostView {
    pub fn new(
        palette: UiPalette,
        language: Language,
        item: ToolbarItem,
        menu_icon: MenuButtonIconConfig,
    ) -> Self {
        Self {
            palette,
            language,
            item,
            menu_icon,
        }
    }

    pub fn set_state(
        &mut self,
        palette: UiPalette,
        language: Language,
        item: ToolbarItem,
        menu_icon: MenuButtonIconConfig,
        cx: &mut Context<Self>,
    ) {
        if self.palette == palette
            && self.language == language
            && self.item == item
            && self.menu_icon == menu_icon
        {
            return;
        }
        self.palette = palette;
        self.language = language;
        self.item = item;
        self.menu_icon = menu_icon;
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
                .child(if self.item == ToolbarItem::Menu {
                    render_menu_button_content("toolbar-drag-ghost-menu", self.menu_icon, 15.0)
                        .into_any_element()
                } else {
                    VectorIcon::new(icon).size(15.0).into_any_element()
                }),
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
