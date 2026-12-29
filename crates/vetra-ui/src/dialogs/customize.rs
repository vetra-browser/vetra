use gpui::{
    AnyElement, App, Bounds, Context, Element, ElementId, FocusHandle, GlobalElementId,
    InspectorElementId, IntoElement, KeyDownEvent, LayoutId, MouseButton, Pixels, Render,
    ScrollHandle, SharedString, SpringState, Window, div, prelude::*, px,
};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};
use vetra_core::{AppSettings, Language, MenuButtonIcon, ToolbarItem};

use crate::motion::{
    ICON_SWAP_DURATION, InteractiveMotion, PopupMotionState, apply_press_tint, effects_fast_spring,
    lerp_hsla, m3_emphasized_decelerate,
};
use crate::platform::{
    make_popup_hwnd_clickthrough, set_dimming_scrim_opacity_factor, set_dimming_scrim_passthrough,
};
use crate::widgets::{
    AnimatedHorizontalReveal, AppIcon, Button, ButtonSize, ButtonVariant, Checkbox,
    FLUENT_SCROLLBAR_THICKNESS_PX, IconGlyph, SmoothScrollHandle, UiLabel, UiPalette, VectorIcon,
    VerticalScrollbar, new_smooth_scroll_handle, sync_window_hover_state,
};

pub const CUSTOMIZE_TOOLBAR_PALETTE_WIDTH: f32 = 496.0;
pub const CUSTOMIZE_TOOLBAR_PALETTE_MIN_HEIGHT: f32 = 220.0;
const CUSTOMIZE_PALETTE_TILE_WIDTH_PX: f32 = 102.0;
const CUSTOMIZE_PALETTE_TILE_HEIGHT_PX: f32 = 76.0;
const CUSTOMIZE_PALETTE_TILE_GAP_PX: f32 = 8.0;
const CUSTOMIZE_PALETTE_COLS: usize = 4;
const CUSTOMIZE_PALETTE_CHROME_HEIGHT_PX: f32 = 180.0;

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

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CustomizePaletteLayout {
    pub width_px: f32,
    pub height_px: f32,
    pub ideal_height_px: f32,
    pub cols: usize,
    pub needs_scroll: bool,
}

pub fn compute_customize_palette_layout(
    item_count: usize,
    viewport_width_px: f32,
    avail_band_height_px: f32,
) -> CustomizePaletteLayout {
    let max_w = (viewport_width_px - 16.0).max(200.0);
    let width_px = CUSTOMIZE_TOOLBAR_PALETTE_WIDTH.min(max_w);
    let inner_grid_w = (width_px - 60.0).max(CUSTOMIZE_PALETTE_TILE_WIDTH_PX);
    let cols = vetra_core::num::f32_to_usize(
        ((inner_grid_w + CUSTOMIZE_PALETTE_TILE_GAP_PX)
            / (CUSTOMIZE_PALETTE_TILE_WIDTH_PX + CUSTOMIZE_PALETTE_TILE_GAP_PX))
            .floor(),
    )
    .clamp(1, CUSTOMIZE_PALETTE_COLS);
    let rows = item_count.max(1).div_ceil(cols);
    let grid_h = vetra_core::num::usize_to_f32(rows) * CUSTOMIZE_PALETTE_TILE_HEIGHT_PX
        + vetra_core::num::usize_to_f32(rows.saturating_sub(1)) * CUSTOMIZE_PALETTE_TILE_GAP_PX;
    let footer_wrap_extra = if width_px < 410.0 { 34.0 } else { 0.0 };
    let ideal_height_px = (CUSTOMIZE_PALETTE_CHROME_HEIGHT_PX + footer_wrap_extra + grid_h)
        .max(CUSTOMIZE_TOOLBAR_PALETTE_MIN_HEIGHT);
    let max_h = (avail_band_height_px - 16.0).max(120.0);
    let height_px = ideal_height_px.min(max_h);
    CustomizePaletteLayout {
        width_px,
        height_px,
        ideal_height_px,
        cols,
        needs_scroll: ideal_height_px > height_px + 0.5,
    }
}

#[cfg(test)]
pub fn compute_customize_palette_height(
    item_count: usize,
    _menu_icon: MenuButtonIconConfig,
) -> f32 {
    compute_customize_palette_layout(item_count, 1280.0, 960.0).ideal_height_px
}

pub(crate) fn toolbar_item_label(item: ToolbarItem, language: Language) -> &'static str {
    let s = language.strings();
    match item {
        ToolbarItem::TabStrip => s.toolbar_item_tab_strip,
        ToolbarItem::Back => s.toolbar_item_back,
        ToolbarItem::Forward => s.toolbar_item_forward,
        ToolbarItem::Reload => s.toolbar_item_reload,
        ToolbarItem::AddressBar => s.toolbar_item_address_bar,
        ToolbarItem::History => s.toolbar_item_history,
        ToolbarItem::Downloads => s.toolbar_item_downloads,
        ToolbarItem::Menu => s.toolbar_item_menu,
        ToolbarItem::WindowControls => s.toolbar_item_window_controls,
        ToolbarItem::Separator => s.toolbar_item_separator,
        ToolbarItem::Spacer => s.toolbar_item_spacer,
        ToolbarItem::FlexibleSpacer => s.toolbar_item_flexible_spacer,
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
        ToolbarItem::Downloads => IconGlyph::Download,
        ToolbarItem::Menu => IconGlyph::Menu,
        ToolbarItem::WindowControls => IconGlyph::WindowControls,
        ToolbarItem::Separator => IconGlyph::SeparatorVertical,
        ToolbarItem::Spacer => IconGlyph::Spacer,
        ToolbarItem::FlexibleSpacer => IconGlyph::FlexibleSpacer,
    }
}

type ToolbarDragCallback = Rc<dyn Fn(ToolbarItem, &mut App)>;
type CustomizeBarActionCallback = Rc<dyn Fn(&mut App)>;

/// Centered floating customization palette (`WindowKind::PopUp`) shown while toolbar
/// customization mode is active. Displays repeatable items (such as `Spacer`) plus any
/// unique items currently removed from toolbars, acts as a drop target for removing items,
/// and provides `Reset to default`, `Cancel`, and `Done` actions without shifting the web
/// page underneath.
const PALETTE_TILE_ENTER_DURATION: Duration = Duration::from_millis(150);

#[expect(
    clippy::struct_excessive_bools,
    reason = "tracks independent default-layout, undo, redo, drop-hover, and scroll UI flags"
)]
pub struct CustomizeToolbarBarView {
    focus_handle: FocusHandle,
    palette: UiPalette,
    language: Language,
    is_default_order: bool,
    can_undo: bool,
    can_redo: bool,
    available_items: Vec<ToolbarItem>,
    entering_items: HashMap<ToolbarItem, Instant>,
    dragged_item: Option<ToolbarItem>,
    menu_icon: MenuButtonIconConfig,
    drop_hover: bool,
    drop_hover_spring: SpringState,
    drop_hover_was_animating: bool,
    drop_hover_updated_at: Instant,
    needs_scroll: bool,
    scroll_handle: ScrollHandle,
    smooth_scroll: SmoothScrollHandle,
    motion: PopupMotionState,
    popup_hwnd: usize,
    scrim_hwnd: usize,
    background_test: bool,
    last_synced_scrim_factor: Option<u8>,
    on_exit_complete: Option<CustomizeBarActionCallback>,
    on_start_drag: ToolbarDragCallback,
    on_undo: CustomizeBarActionCallback,
    on_redo: CustomizeBarActionCallback,
    on_reset: CustomizeBarActionCallback,
    on_cancel: CustomizeBarActionCallback,
    on_done: CustomizeBarActionCallback,
}

impl CustomizeToolbarBarView {
    #[expect(
        clippy::too_many_arguments,
        reason = "popup view constructor receives flat UI state, palette, and callbacks"
    )]
    pub fn new(
        palette: &UiPalette,
        language: Language,
        is_default_order: bool,
        available_items: Vec<ToolbarItem>,
        menu_icon: MenuButtonIconConfig,
        on_start_drag: ToolbarDragCallback,
        on_undo: CustomizeBarActionCallback,
        on_redo: CustomizeBarActionCallback,
        on_reset: CustomizeBarActionCallback,
        on_cancel: CustomizeBarActionCallback,
        on_done: CustomizeBarActionCallback,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            palette: *palette,
            language,
            is_default_order,
            can_undo: false,
            can_redo: false,
            available_items,
            entering_items: HashMap::new(),
            dragged_item: None,
            menu_icon,
            drop_hover: false,
            drop_hover_spring: SpringState {
                position: 0.0,
                velocity: 0.0,
            },
            drop_hover_was_animating: false,
            drop_hover_updated_at: Instant::now(),
            needs_scroll: false,
            scroll_handle: ScrollHandle::new(),
            smooth_scroll: new_smooth_scroll_handle(),
            // Default to settled `opacity = 1.0` so headless tests render and click immediately;
            // live popup presentation arms entrance motion via `begin_enter`.
            motion: PopupMotionState::new(false),
            popup_hwnd: 0,
            scrim_hwnd: 0,
            background_test: false,
            last_synced_scrim_factor: None,
            on_exit_complete: None,
            on_start_drag,
            on_undo,
            on_redo,
            on_reset,
            on_cancel,
            on_done,
        }
    }

    pub(crate) fn begin_enter(
        &mut self,
        animations_enabled: bool,
        popup_hwnd: usize,
        scrim_hwnd: usize,
        background_test: bool,
        cx: &mut Context<Self>,
    ) {
        self.popup_hwnd = popup_hwnd;
        self.scrim_hwnd = scrim_hwnd;
        self.background_test = background_test;
        self.last_synced_scrim_factor = None;
        self.on_exit_complete = None;
        self.motion = PopupMotionState::new(animations_enabled && !background_test);
        self.motion.begin_enter(Instant::now());
        cx.notify();
    }

    pub(crate) fn begin_exit(
        &mut self,
        scrim_hwnd: usize,
        on_complete: CustomizeBarActionCallback,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.motion.is_closing() {
            return true;
        }
        if scrim_hwnd != 0 {
            self.scrim_hwnd = scrim_hwnd;
        }
        if self.popup_hwnd != 0 {
            make_popup_hwnd_clickthrough(self.popup_hwnd);
        }
        if self.scrim_hwnd != 0 {
            set_dimming_scrim_passthrough(self.scrim_hwnd);
        }
        if !self.motion.begin_exit(Instant::now()) {
            on_complete(cx);
            return false;
        }
        self.on_exit_complete = Some(on_complete);
        self.last_synced_scrim_factor = None;
        cx.notify();
        true
    }

    pub(crate) fn disarm_exit_callback(&mut self) {
        self.on_exit_complete = None;
    }

    pub(crate) fn current_scrim_factor(&self) -> u8 {
        vetra_core::num::f32_to_u8((self.motion.opacity() * 255.0).round().clamp(0.0, 255.0))
    }

    pub fn set_needs_scroll(&mut self, needs_scroll: bool, cx: &mut Context<Self>) {
        if self.needs_scroll == needs_scroll {
            return;
        }
        self.needs_scroll = needs_scroll;
        cx.notify();
    }

    pub fn set_dragged_item(&mut self, item: Option<ToolbarItem>, cx: &mut Context<Self>) {
        if self.dragged_item == item {
            return;
        }
        self.dragged_item = item;
        cx.notify();
    }

    pub fn set_undo_redo_state(&mut self, can_undo: bool, can_redo: bool, cx: &mut Context<Self>) {
        if self.can_undo == can_undo && self.can_redo == can_redo {
            return;
        }
        self.can_undo = can_undo;
        self.can_redo = can_redo;
        cx.notify();
    }

    pub fn set_palette(&mut self, palette: &UiPalette, cx: &mut Context<Self>) {
        self.palette = *palette;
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
        if !cx.reduce_motion() {
            let now = Instant::now();
            for &item in &available_items {
                if !self.available_items.contains(&item) {
                    self.entering_items.insert(item, now);
                }
            }
        }
        self.entering_items
            .retain(|item, _| available_items.contains(item));
        self.available_items = available_items;
        cx.notify();
    }

    pub fn set_drop_hover(&mut self, drop_hover: bool, cx: &mut Context<Self>) {
        if self.drop_hover == drop_hover {
            return;
        }
        self.drop_hover = drop_hover;
        self.drop_hover_updated_at = Instant::now();
        cx.notify();
    }

    pub fn set_menu_icon(&mut self, menu_icon: MenuButtonIconConfig, cx: &mut Context<Self>) {
        if self.menu_icon == menu_icon {
            return;
        }
        self.menu_icon = menu_icon;
        cx.notify();
    }

    fn step_animations(
        &mut self,
        now: Instant,
        reduce_motion: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (f32, f32) {
        let motion_frame = self.motion.step(now);
        if motion_frame.should_close
            && let Some(done) = self.on_exit_complete.take()
        {
            cx.defer(move |app| done(app));
        }
        let panel_opacity = self.motion.opacity();
        if self.scrim_hwnd != 0 && !self.background_test {
            let factor =
                vetra_core::num::f32_to_u8((panel_opacity * 255.0).round().clamp(0.0, 255.0));
            if self.last_synced_scrim_factor != Some(factor) {
                self.last_synced_scrim_factor = Some(factor);
                let scrim = self.scrim_hwnd;
                cx.foreground_executor()
                    .spawn(async move {
                        let _ = set_dimming_scrim_opacity_factor(scrim, factor, false);
                    })
                    .detach();
            }
        }

        let target_drop = if self.drop_hover { 1.0 } else { 0.0 };
        let drop_animating = if reduce_motion {
            self.drop_hover_spring = SpringState {
                position: target_drop,
                velocity: 0.0,
            };
            self.drop_hover_was_animating = false;
            false
        } else {
            let cfg = effects_fast_spring();
            if cfg.is_settled(self.drop_hover_spring, target_drop, 0.005) {
                self.drop_hover_spring = SpringState {
                    position: target_drop,
                    velocity: 0.0,
                };
                self.drop_hover_was_animating = false;
                false
            } else {
                let raw_dt = now
                    .saturating_duration_since(self.drop_hover_updated_at)
                    .as_secs_f32()
                    .min(0.05);
                let dt = if self.drop_hover_was_animating {
                    raw_dt
                } else {
                    raw_dt.min(1.0 / 60.0)
                };
                self.drop_hover_updated_at = now;
                if dt > 0.0 {
                    self.drop_hover_spring = cfg.step(self.drop_hover_spring, target_drop, dt);
                }
                let still = !cfg.is_settled(self.drop_hover_spring, target_drop, 0.005);
                if !still {
                    self.drop_hover_spring = SpringState {
                        position: target_drop,
                        velocity: 0.0,
                    };
                }
                self.drop_hover_was_animating = still;
                still
            }
        };

        self.entering_items.retain(|_, &mut started| {
            !reduce_motion && now.saturating_duration_since(started) < PALETTE_TILE_ENTER_DURATION
        });

        if motion_frame.animating || drop_animating || !self.entering_items.is_empty() {
            window.request_animation_frame();
        }
        (
            panel_opacity,
            self.drop_hover_spring.position.clamp(0.0, 1.0),
        )
    }
    fn render_palette_tile_children(
        item: ToolbarItem,
        label: &'static str,
        badge_text: &'static str,
        menu_icon: MenuButtonIconConfig,
        fg: gpui::Hsla,
        muted_fg: gpui::Hsla,
    ) -> Vec<AnyElement> {
        let icon = toolbar_item_icon(item);
        let icon_visual = if item == ToolbarItem::Menu {
            render_menu_button_content("customize-palette-tile-menu", menu_icon, 17.0)
                .into_any_element()
        } else {
            VectorIcon::new(icon).size(17.0).into_any_element()
        };
        let mut children = vec![
            div()
                .min_w(px(28.0))
                .h(px(28.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.0))
                .text_color(fg)
                .child(icon_visual)
                .into_any_element(),
            div()
                .w_full()
                .text_size(px(12.0))
                .line_height(px(14.0))
                .text_color(fg)
                .text_center()
                .truncate()
                .child(UiLabel::new(label))
                .into_any_element(),
        ];
        if item.is_repeatable() {
            children.push(
                div()
                    .text_size(px(10.0))
                    .line_height(px(11.0))
                    .text_color(muted_fg)
                    .text_center()
                    .truncate()
                    .child(UiLabel::new(badge_text))
                    .into_any_element(),
            );
        }
        children
    }

    fn render_palette_tile(
        &self,
        item: ToolbarItem,
        drop_accent: gpui::Hsla,
        now: Instant,
        reduce_motion: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = self.palette;
        let label = toolbar_item_label(item, self.language);
        let is_dragged_source = !item.is_repeatable() && self.dragged_item == Some(item);
        let enter_alpha = if reduce_motion {
            1.0
        } else if let Some(&started) = self.entering_items.get(&item) {
            let t = (now.saturating_duration_since(started).as_secs_f32()
                / PALETTE_TILE_ENTER_DURATION.as_secs_f32())
            .clamp(0.0, 1.0);
            m3_emphasized_decelerate(t)
        } else {
            1.0
        };
        let tile_opacity = if is_dragged_source {
            0.35 * enter_alpha
        } else {
            enter_alpha
        };
        let is_closing = self.motion.is_closing();
        let badge_text = self.language.strings().toolbar_item_repeatable_badge;
        let menu_icon = self.menu_icon;
        let on_drag = self.on_start_drag.clone();
        let tile_id = gpui::ElementId::Name(SharedString::from(format!(
            "customize-palette-item-{}",
            item.config_key()
        )));
        let on_mouse_down = cx.listener(move |this, _event: &gpui::MouseDownEvent, _window, cx| {
            if !this.motion.is_closing() {
                on_drag(item, cx);
            }
            cx.stop_propagation();
        });
        InteractiveMotion::new(tile_id.clone(), move |frame| {
            let base_bg = lerp_hsla(p.popup_bg, p.text_strong, 0.075);
            let bg = apply_press_tint(
                lerp_hsla(base_bg, p.popup_item_hover_bg, frame.hover),
                frame.press,
            );
            let base_border = lerp_hsla(p.popup_border, p.text_strong, 0.14);
            let border_col = lerp_hsla(base_border, drop_accent, frame.hover * 0.75);
            let fg = lerp_hsla(p.text_primary, p.text_strong, frame.hover);
            #[cfg(test)]
            let tile_debug_sel = format!("customize-palette-item-{}", item.config_key());
            let tile = div()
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
                .when(is_dragged_source, gpui::Styled::border_dashed)
                .border_color(border_col)
                .bg(bg)
                .text_color(fg)
                .opacity(tile_opacity)
                .cursor_default()
                .on_mouse_down(MouseButton::Left, on_mouse_down)
                .children(Self::render_palette_tile_children(
                    item,
                    label,
                    badge_text,
                    menu_icon,
                    fg,
                    p.text_muted,
                ));
            #[cfg(test)]
            let tile = tile.debug_selector(move || tile_debug_sel.clone());
            tile
        })
        .disabled(is_closing || is_dragged_source)
    }

    fn render_drop_zone(
        &self,
        drop_accent: gpui::Hsla,
        drop_phase: f32,
        now: Instant,
        reduce_motion: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = self.palette;
        let strings = self.language.strings();
        let mut grid = div()
            .w_full()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_start()
            .gap(px(CUSTOMIZE_PALETTE_TILE_GAP_PX))
            .when(self.needs_scroll, |el| {
                el.pr(px(FLUENT_SCROLLBAR_THICKNESS_PX))
            });
        for &item in &self.available_items {
            grid = grid.child(self.render_palette_tile(item, drop_accent, now, reduce_motion, cx));
        }

        let drop_zone_border = lerp_hsla(p.popup_border, drop_accent, drop_phase);
        let drop_zone_bg = lerp_hsla(
            p.text_primary.opacity(0.03),
            drop_accent.opacity(0.14),
            drop_phase,
        );

        let grid_area = if self.needs_scroll {
            div()
                .relative()
                .w_full()
                .flex_1()
                .min_h(px(0.0))
                .child(
                    div()
                        .id("customize-palette-scroll")
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll_handle)
                        .child(grid),
                )
                .child(
                    VerticalScrollbar::new(
                        "customize-palette-scrollbar",
                        self.scroll_handle.clone(),
                    )
                    .smooth_scroll(self.smooth_scroll.clone())
                    .palette(p),
                )
                .into_any_element()
        } else {
            grid.into_any_element()
        };

        div()
            .w_full()
            .flex_1()
            .min_h(px(0.0))
            .overflow_hidden()
            .p(px(12.0))
            .rounded(px(8.0))
            .border_1()
            .when(drop_phase > 0.25, gpui::Styled::border_dashed)
            .border_color(drop_zone_border)
            .bg(drop_zone_bg)
            .flex()
            .flex_col()
            .items_start()
            .justify_between()
            .gap(px(8.0))
            .child(grid_area)
            .child(
                div()
                    .w_full()
                    .flex_shrink_0()
                    .text_size(px(12.0))
                    .line_height(px(16.0))
                    .text_color(drop_accent)
                    .opacity(drop_phase)
                    .text_center()
                    .child(UiLabel::new(strings.toolbar_customize_drop_hint)),
            )
    }

    fn render_footer_buttons(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let strings = self.language.strings();
        let is_closing = self.motion.is_closing();
        let on_undo = self.on_undo.clone();
        let on_redo = self.on_redo.clone();
        let on_reset = self.on_reset.clone();
        let on_cancel = self.on_cancel.clone();
        let on_done = self.on_done.clone();

        let mut undo_btn = Button::new("customize-toolbar-undo", "")
            .icon(IconGlyph::Undo2)
            .palette(p)
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::Sm)
            .disabled(is_closing || !self.can_undo);
        if self.can_undo && !is_closing {
            undo_btn = undo_btn.on_click(cx.listener(move |this, _, _window, cx| {
                if !this.motion.is_closing() {
                    on_undo(cx);
                }
            }));
        }

        let mut redo_btn = Button::new("customize-toolbar-redo", "")
            .icon(IconGlyph::Redo2)
            .palette(p)
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::Sm)
            .disabled(is_closing || !self.can_redo);
        if self.can_redo && !is_closing {
            redo_btn = redo_btn.on_click(cx.listener(move |this, _, _window, cx| {
                if !this.motion.is_closing() {
                    on_redo(cx);
                }
            }));
        }

        let mut reset_btn = Button::new("customize-toolbar-reset", strings.toolbar_customize_reset)
            .palette(p)
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::Sm)
            .danger_on_hover()
            .disabled(is_closing || self.is_default_order);
        if !self.is_default_order && !is_closing {
            reset_btn = reset_btn.on_click(cx.listener(move |this, _, _window, cx| {
                if !this.motion.is_closing() {
                    on_reset(cx);
                }
            }));
        }

        let mut cancel_btn =
            Button::new("customize-toolbar-cancel", strings.toolbar_customize_cancel)
                .palette(p)
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Sm)
                .disabled(is_closing);
        if !is_closing {
            cancel_btn = cancel_btn.on_click(cx.listener(move |this, _, _window, cx| {
                if !this.motion.is_closing() {
                    on_cancel(cx);
                }
            }));
        }

        let mut done_btn = Button::new("customize-toolbar-done", strings.toolbar_customize_done)
            .palette(p)
            .primary()
            .size(ButtonSize::Sm)
            .disabled(is_closing);
        if !is_closing {
            done_btn = done_btn.on_click(cx.listener(move |this, _, _window, cx| {
                if !this.motion.is_closing() {
                    on_done(cx);
                }
            }));
        }

        div()
            .w_full()
            .flex_shrink_0()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(undo_btn)
                    .child(redo_btn)
                    .child(reset_btn),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(cancel_btn)
                    .child(done_btn),
            )
    }
}

impl Render for CustomizeToolbarBarView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        let now = Instant::now();
        let reduce_motion = cx.reduce_motion();
        let (panel_opacity, drop_phase) = self.step_animations(now, reduce_motion, window, cx);
        let p = self.palette;
        let strings = self.language.strings();
        let on_cancel_key = self.on_cancel.clone();
        let on_undo_key = self.on_undo.clone();
        let on_redo_key = self.on_redo.clone();
        let drop_accent: gpui::Hsla = gpui::rgba(0x60_a5_fa_ff).into();

        div()
            .id("customize-toolbar-floating-bar")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                if this.motion.is_closing() {
                    return;
                }
                let ks = &event.keystroke;
                let key_lower = vetra_core::map_key_to_us_qwerty(&ks.key)
                    .unwrap_or_else(|| ks.key.to_ascii_lowercase());
                let primary = ks.modifiers.control || ks.modifiers.platform;
                if primary && !ks.modifiers.alt && key_lower == "z" {
                    if ks.modifiers.shift {
                        on_redo_key(cx);
                    } else {
                        on_undo_key(cx);
                    }
                    cx.stop_propagation();
                    return;
                }
                if primary && !ks.modifiers.alt && !ks.modifiers.shift && key_lower == "y" {
                    on_redo_key(cx);
                    cx.stop_propagation();
                    return;
                }
                if !primary
                    && !ks.modifiers.alt
                    && !ks.modifiers.shift
                    && ks.key.eq_ignore_ascii_case("escape")
                {
                    on_cancel_key(cx);
                    cx.stop_propagation();
                }
            }))
            .size_full()
            .rounded(px(8.0))
            .border_1()
            .border_color(lerp_hsla(p.popup_border, p.text_strong, 0.18))
            .bg(lerp_hsla(p.popup_bg, p.text_strong, 0.035))
            .opacity(panel_opacity)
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
            .child(self.render_drop_zone(drop_accent, drop_phase, now, reduce_motion, cx))
            .child(self.render_footer_buttons(cx))
    }
}

pub(crate) fn render_logo_option_pill(
    row_id: &'static str,
    checkbox_id: &'static str,
    checked: bool,
    label: &'static str,
    p: &UiPalette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let p = *p;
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
        | ToolbarItem::Downloads
        | ToolbarItem::Menu => (34.0, 30.0),
        ToolbarItem::WindowControls => (114.0, 30.0),
        ToolbarItem::Separator => (16.0, 28.0),
        ToolbarItem::Spacer => (28.0, 28.0),
        ToolbarItem::FlexibleSpacer => (84.0, 28.0),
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
        palette: &UiPalette,
        language: Language,
        item: ToolbarItem,
        menu_icon: MenuButtonIconConfig,
    ) -> Self {
        Self {
            palette: *palette,
            language,
            item,
            menu_icon,
        }
    }

    pub fn set_state(
        &mut self,
        palette: &UiPalette,
        language: Language,
        item: ToolbarItem,
        menu_icon: MenuButtonIconConfig,
        cx: &mut Context<Self>,
    ) {
        if self.palette == *palette
            && self.language == language
            && self.item == item
            && self.menu_icon == menu_icon
        {
            return;
        }
        self.palette = *palette;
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
        let accent: gpui::Hsla = gpui::rgba(0x60_a5_fa_ff).into();
        let bg = lerp_hsla(p.popup_bg, p.text_strong, 0.085);

        match self.item {
            ToolbarItem::Back
            | ToolbarItem::Forward
            | ToolbarItem::Reload
            | ToolbarItem::History
            | ToolbarItem::Downloads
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
            ToolbarItem::WindowControls => div()
                .id("toolbar-drag-ghost")
                .size_full()
                .rounded(px(8.0))
                .border_1()
                .border_color(accent)
                .bg(bg.opacity(0.95))
                .px(px(8.0))
                .flex()
                .flex_row()
                .items_center()
                .justify_around()
                .text_color(p.text_strong)
                .child(VectorIcon::new(IconGlyph::WindowMinimize).size(12.0))
                .child(VectorIcon::new(IconGlyph::WindowMaximize).size(12.0))
                .child(VectorIcon::new(IconGlyph::WindowClose).size(12.0)),
            ToolbarItem::Separator => div()
                .id("toolbar-drag-ghost")
                .size_full()
                .rounded(px(6.0))
                .border_1()
                .border_color(accent)
                .bg(bg.opacity(0.85))
                .flex()
                .items_center()
                .justify_center()
                .child(div().w(px(1.0)).h(px(16.0)).bg(p.text_muted)),
            ToolbarItem::Spacer => render_spacer_drag_ghost(None, accent, bg, p.text_strong),
            ToolbarItem::FlexibleSpacer => {
                render_spacer_drag_ghost(Some(icon), accent, bg, p.text_strong)
            }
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

fn render_spacer_drag_ghost(
    icon: Option<IconGlyph>,
    accent: gpui::Hsla,
    bg: gpui::Hsla,
    icon_color: gpui::Hsla,
) -> gpui::Stateful<gpui::Div> {
    let mut el = div()
        .id("toolbar-drag-ghost")
        .size_full()
        .rounded(px(8.0))
        .border_1()
        .border_dashed()
        .border_color(accent)
        .bg(bg.opacity(0.65));
    if let Some(glyph) = icon {
        el = el
            .flex()
            .items_center()
            .justify_center()
            .text_color(icon_color)
            .child(VectorIcon::new(glyph).size(14.0));
    }
    el
}
