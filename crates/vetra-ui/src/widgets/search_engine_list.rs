use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, IntoElement, MouseButton, RenderImage,
    RenderOnce, ScrollHandle, ShapedLine, SharedString, Window, div, img, prelude::*, px,
};
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use super::{
    AnimatedCollapse, Button, ButtonSize, ClickHandler, FLUENT_SCROLLBAR_THICKNESS_PX, IconGlyph,
    SmoothScrollHandle, TextField, TextInputMouseDownHandler, UiLabel, UiPalette, VectorIcon,
    VerticalScrollbar,
};
use crate::motion::{InteractiveMotion, apply_press_tint, lerp_hsla, lerp_optional_hsla};

pub const SEARCH_ENGINE_LIST_PADDING_PX: f32 = 8.0;
pub const SEARCH_ENGINE_LIST_SIDE_PADDING_PX: f32 = 10.0;
pub const SEARCH_ENGINE_ROW_HEIGHT_PX: f32 = 44.0;
pub const SEARCH_ENGINE_ROW_GAP_PX: f32 = 2.0;
/// Caps the full-width scrollable master list at ~5.5 rows (`268px`) so 5 engines are shown in
/// full, the 6th peeks alongside the Fluent scrollbar, and the full-width editor form below
/// stays completely visible without scrolling the outer Settings page.
pub const SEARCH_ENGINE_LIST_VIEWPORT_HEIGHT_PX: f32 = 268.0;
pub const SEARCH_ENGINE_KEYWORD_INPUT_WIDTH_PX: f32 = 192.0;

type SharedClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

pub struct SearchEngineFieldBinding {
    pub value: SharedString,
    pub placeholder: SharedString,
    pub focused: bool,
    pub invalid: bool,
    pub cursor: usize,
    pub selection: Range<usize>,
    pub caret_active_at: Instant,
    pub text_line: Rc<RefCell<Option<ShapedLine>>>,
    pub text_origin_x: Rc<RefCell<f32>>,
    pub on_mouse_down: TextInputMouseDownHandler,
    pub on_clear: Option<ClickHandler>,
}

pub struct SearchEngineEditorSpec {
    pub is_adding: bool,
    pub header_title: SharedString,
    pub preview_favicon: Option<Arc<RenderImage>>,
    pub preview_favicon_opacity: f32,
    pub is_default: bool,
    pub default_badge_label: SharedString,
    pub set_default_label: SharedString,
    pub name_label: SharedString,
    pub name_field: SearchEngineFieldBinding,
    pub keyword_label: SharedString,
    pub keyword_field: SearchEngineFieldBinding,
    pub url_label: SharedString,
    pub url_field: SearchEngineFieldBinding,
    pub helper_text: SharedString,
    pub helper_is_error: bool,
    pub delete_label: SharedString,
    pub can_delete: bool,
    pub cancel_label: SharedString,
    pub can_cancel: bool,
    pub save_label: SharedString,
    pub can_save: bool,
    pub on_set_default: ClickHandler,
    pub on_delete: ClickHandler,
    pub on_cancel: ClickHandler,
    pub on_save: ClickHandler,
}

pub struct SearchEngineListRowSpec {
    pub id: SharedString,
    pub title: SharedString,
    pub keyword: SharedString,
    pub favicon: Option<Arc<RenderImage>>,
    pub favicon_opacity: f32,
    pub inspected: bool,
    pub is_default: bool,
    pub visible: bool,
    /// Optional `0.0..=1.0` vertical expand/collapse phase for newly added or closing rows.
    pub transition_phase: Option<f32>,
    pub on_inspect: Option<ClickHandler>,
    pub on_set_default: Option<ClickHandler>,
}

#[derive(IntoElement)]
pub struct SearchEngineListCard {
    id: ElementId,
    title: SharedString,
    description: Option<SharedString>,
    restore_label: SharedString,
    can_restore_defaults: bool,
    add_label: SharedString,
    is_adding: bool,
    on_restore_defaults: Option<ClickHandler>,
    on_start_add: Option<ClickHandler>,
    scroll_handle: ScrollHandle,
    smooth_scroll: SmoothScrollHandle,
    overlay_scrollbars: bool,
    palette: UiPalette,
    rows: Vec<SearchEngineListRowSpec>,
    editor: SearchEngineEditorSpec,
}

impl SearchEngineListCard {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        restore_label: impl Into<SharedString>,
        can_restore_defaults: bool,
        add_label: impl Into<SharedString>,
        is_adding: bool,
        scroll_handle: ScrollHandle,
        smooth_scroll: SmoothScrollHandle,
        editor: SearchEngineEditorSpec,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            description: None,
            restore_label: restore_label.into(),
            can_restore_defaults,
            add_label: add_label.into(),
            is_adding,
            on_restore_defaults: None,
            on_start_add: None,
            scroll_handle,
            smooth_scroll,
            overlay_scrollbars: false,
            palette: UiPalette::default(),
            rows: Vec::new(),
            editor,
        }
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn on_restore_defaults(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_restore_defaults = Some(Box::new(handler));
        self
    }

    pub fn on_start_add(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_start_add = Some(Box::new(handler));
        self
    }

    pub fn overlay_scrollbars(mut self, overlay: bool) -> Self {
        self.overlay_scrollbars = overlay;
        self
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }

    pub fn row(mut self, spec: SearchEngineListRowSpec) -> Self {
        self.rows.push(spec);
        self
    }
}

#[derive(Clone, Copy)]
struct FaviconTileMetrics {
    tile_px: f32,
    icon_px: f32,
    globe_px: f32,
}

fn render_search_engine_favicon_tile(
    favicon: Option<Arc<RenderImage>>,
    favicon_opacity: f32,
    metrics: FaviconTileMetrics,
    palette: &UiPalette,
    active_t: f32,
    hover_t: f32,
) -> AnyElement {
    let FaviconTileMetrics {
        tile_px,
        icon_px,
        globe_px,
    } = metrics;
    let tile_base_bg = lerp_hsla(palette.window_bg, palette.control_bg, 0.45);
    let tile_hover_bg = lerp_hsla(tile_base_bg, palette.control_hover_bg, 0.45);
    let tile_active_bg = lerp_hsla(tile_base_bg, palette.accent_bg, 0.22);
    let tile_bg = lerp_hsla(
        lerp_hsla(tile_base_bg, tile_hover_bg, hover_t),
        tile_active_bg,
        active_t,
    );
    let tile_border = lerp_hsla(
        lerp_hsla(palette.divider, palette.control_border, hover_t),
        lerp_hsla(palette.control_border, palette.accent_border, 0.45),
        active_t,
    );

    let alpha = favicon_opacity.clamp(0.0, 1.0);
    let inner: AnyElement = match favicon {
        Some(render_img) if alpha >= 0.995 => img(render_img)
            .w(px(icon_px))
            .h(px(icon_px))
            .flex_shrink_0()
            .into_any_element(),
        Some(render_img) if alpha > 0.005 => div()
            .relative()
            .w(px(icon_px))
            .h(px(icon_px))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .text_color(palette.text_muted.opacity(1.0 - alpha))
                    .child(VectorIcon::new(IconGlyph::Globe).size(globe_px)),
            )
            .child(
                img(render_img)
                    .absolute()
                    .inset_0()
                    .w(px(icon_px))
                    .h(px(icon_px))
                    .opacity(alpha),
            )
            .into_any_element(),
        _ => div()
            .text_color(palette.text_muted)
            .child(VectorIcon::new(IconGlyph::Globe).size(globe_px))
            .into_any_element(),
    };

    div()
        .w(px(tile_px))
        .h(px(tile_px))
        .flex_shrink_0()
        .rounded(px((tile_px * 0.25).clamp(6.0, 8.0)))
        .bg(tile_bg)
        .border_1()
        .border_color(tile_border)
        .flex()
        .items_center()
        .justify_center()
        .child(inner)
        .into_any_element()
}

fn render_default_radio_button(
    row_key: &SharedString,
    is_default: bool,
    on_set_default: Option<SharedClickHandler>,
    palette: &UiPalette,
) -> AnyElement {
    let palette = *palette;
    let radio_id: ElementId =
        SharedString::from(format!("setting-search-engine-default-{row_key}")).into();
    let cb = on_set_default;
    let interactive = InteractiveMotion::new(radio_id.clone(), move |frame| {
        let def_t = frame.active.clamp(0.0, 1.0);
        let hov_t = frame.hover.clamp(0.0, 1.0);
        let ring_idle_border =
            lerp_hsla(palette.control_border, palette.text_secondary, hov_t * 0.65);
        let ring_active_border = lerp_hsla(palette.accent_border, palette.link, 0.35);
        let ring_border = lerp_hsla(ring_idle_border, ring_active_border, def_t);
        let ring_idle_bg = palette.control_hover_bg.opacity(0.45 * hov_t);
        let ring_active_bg = lerp_hsla(palette.accent_bg, palette.link, 0.30);
        let ring_bg = apply_press_tint(
            lerp_hsla(ring_idle_bg, ring_active_bg, def_t),
            frame.press * (1.0 - def_t),
        );

        let mut circle = div()
            .id(radio_id.clone())
            .w(px(18.0))
            .h(px(18.0))
            .flex_shrink_0()
            .rounded(px(9.0))
            .bg(ring_bg)
            .border_1()
            .border_color(ring_border)
            .cursor_default()
            .flex()
            .items_center()
            .justify_center();

        if def_t > 0.02 {
            circle = circle.child(
                div()
                    .text_color(palette.text_strong.opacity(def_t))
                    .child(VectorIcon::new(IconGlyph::Check).size(11.0)),
            );
        }

        if let Some(ref handler) = cb {
            let h = handler.clone();
            circle.on_click(move |ev, window, cx| h(ev, window, cx))
        } else {
            circle
        }
    })
    .active(is_default)
    .pressable(!is_default);

    div()
        .flex_shrink_0()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(interactive)
        .into_any_element()
}

fn render_search_engine_row(spec: SearchEngineListRowSpec, palette: &UiPalette) -> AnyElement {
    let palette = *palette;
    let row_key = spec.id;
    let collapse_id = SharedString::from(format!("search-engine-collapse-{row_key}"));
    let motion_id: ElementId =
        SharedString::from(format!("setting-search-engine-{row_key}")).into();
    let title = spec.title;
    let keyword = spec.keyword;
    let favicon = spec.favicon;
    let favicon_opacity = spec.favicon_opacity;
    let inspected = spec.inspected;
    let is_default = spec.is_default;
    let visible = spec.visible;
    let transition_phase = spec.transition_phase;
    let on_inspect: Option<SharedClickHandler> = spec.on_inspect.map(Rc::from);
    let on_set_default: Option<SharedClickHandler> = spec.on_set_default.map(Rc::from);

    let build_inner = move || {
        let row_id = motion_id.clone();
        let rk = row_key.clone();
        let row_title = title.clone();
        let row_kw = keyword.clone();
        let fav = favicon.clone();
        let inspect_cb = on_inspect.clone();
        let default_cb = on_set_default.clone();

        let interactive = InteractiveMotion::new(row_id.clone(), move |frame| {
            let active_t = frame.active.clamp(0.0, 1.0);
            let hover_t = frame.hover.clamp(0.0, 1.0);

            // Steady active surface (`ui-and-theming.md` #11) for the master-list selection.
            let active_rest_bg = lerp_hsla(palette.card_hover_bg, palette.accent_bg, 0.24);
            let active_border = lerp_hsla(palette.card_hover_border, palette.accent_border, 0.42);
            let idle_bg = lerp_optional_hsla(None, Some(palette.card_hover_bg), hover_t);
            let row_bg = lerp_optional_hsla(idle_bg, Some(active_rest_bg), active_t);
            let idle_border =
                lerp_optional_hsla(None, Some(palette.card_hover_border.opacity(0.65)), hover_t);
            let row_border = lerp_optional_hsla(idle_border, Some(active_border), active_t);

            let title_fg = lerp_hsla(
                lerp_hsla(palette.text_primary, palette.text_strong, hover_t),
                palette.text_strong,
                active_t.max(if is_default { 0.85 } else { 0.0 }),
            );
            let kw_fg = lerp_hsla(
                palette.text_muted,
                palette.text_secondary,
                active_t.max(hover_t * 0.5),
            );
            let indicator_color = lerp_hsla(palette.link, palette.text_strong, 0.35);

            let mut row = div()
                .id(row_id.clone())
                .relative()
                .w_full()
                .h(px(SEARCH_ENGINE_ROW_HEIGHT_PX))
                .pl(px(12.0))
                .pr(px(12.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(row_border.unwrap_or(gpui::transparent_black()))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.0));

            if let Some(bg_c) = row_bg {
                row = row.bg(bg_c);
            }

            if active_t > 0.01 {
                row = row.child(
                    div()
                        .absolute()
                        .left(px(3.0))
                        .w(px(3.0))
                        .h(px(16.0 * active_t))
                        .rounded(px(1.5))
                        .bg(indicator_color.opacity(active_t)),
                );
            }

            let left_group = div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .child(render_search_engine_favicon_tile(
                    fav.clone(),
                    favicon_opacity,
                    FaviconTileMetrics {
                        tile_px: 28.0,
                        icon_px: 18.0,
                        globe_px: 14.0,
                    },
                    &palette,
                    active_t,
                    hover_t,
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(15.0))
                        .line_height(px(20.0))
                        .font_weight(if is_default {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(title_fg)
                        .truncate()
                        .child(UiLabel::new(row_title.clone())),
                );

            let mut right_group = div()
                .flex_shrink_0()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.0));

            if !row_kw.is_empty() {
                let kw_pill_bg = lerp_hsla(
                    palette.window_bg.opacity(0.45),
                    palette.control_bg.opacity(0.75),
                    active_t.max(hover_t * 0.5),
                );
                let kw_pill_border = lerp_hsla(
                    palette.divider,
                    palette.control_border,
                    active_t.max(hover_t * 0.5),
                );
                right_group = right_group.child(
                    div()
                        .min_w(px(26.0))
                        .max_w(px(96.0))
                        .px(px(8.0))
                        .py(px(2.0))
                        .rounded(px(5.0))
                        .bg(kw_pill_bg)
                        .border_1()
                        .border_color(kw_pill_border)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(13.5))
                        .line_height(px(17.0))
                        .text_color(kw_fg)
                        .truncate()
                        .child(UiLabel::new(row_kw.clone())),
                );
            }

            right_group = right_group.child(render_default_radio_button(
                &rk,
                is_default,
                default_cb.clone(),
                &palette,
            ));

            row = row.child(left_group).child(right_group);
            if let Some(ref cb) = inspect_cb {
                let handler = cb.clone();
                row = row.on_click(move |ev, window, cx| handler(ev, window, cx));
            }
            row
        })
        .active(inspected)
        .pressable(false);

        if let Some(phase) = transition_phase {
            let t = phase.clamp(0.0, 1.0);
            let slot_h = (SEARCH_ENGINE_ROW_HEIGHT_PX + SEARCH_ENGINE_ROW_GAP_PX) * t;
            div()
                .w_full()
                .h(px(slot_h))
                .overflow_hidden()
                .opacity(t)
                .child(
                    div()
                        .w_full()
                        .py(px(SEARCH_ENGINE_ROW_GAP_PX * 0.5))
                        .child(interactive),
                )
        } else {
            div()
                .w_full()
                .py(px(SEARCH_ENGINE_ROW_GAP_PX * 0.5))
                .child(interactive)
        }
    };

    if transition_phase.is_some() {
        build_inner().into_any_element()
    } else {
        AnimatedCollapse::new(collapse_id, visible, build_inner)
            .fast(true)
            .into_any_element()
    }
}

fn build_bound_text_field(
    id: &'static str,
    binding: SearchEngineFieldBinding,
    palette: &UiPalette,
) -> TextField {
    let mut field = TextField::new(id, binding.value)
        .placeholder(binding.placeholder)
        .surface_control(true)
        .invalid(binding.invalid)
        .focused(binding.focused)
        .cursor(binding.cursor)
        .selection(binding.selection)
        .caret_active_at(binding.caret_active_at)
        .text_metrics(binding.text_line, binding.text_origin_x)
        .palette(*palette)
        .on_mouse_down(binding.on_mouse_down);
    if let Some(clear_cb) = binding.on_clear {
        field = field.on_clear(clear_cb);
    }
    field
}

fn render_editor_pane(editor: SearchEngineEditorSpec, p: &UiPalette) -> AnyElement {
    let p = *p;
    let SearchEngineEditorSpec {
        is_adding,
        header_title,
        preview_favicon,
        preview_favicon_opacity,
        is_default,
        default_badge_label,
        set_default_label,
        name_label,
        name_field,
        keyword_label,
        keyword_field,
        url_label,
        url_field,
        helper_text,
        helper_is_error,
        delete_label,
        can_delete,
        cancel_label,
        can_cancel,
        save_label,
        can_save,
        on_set_default,
        on_delete,
        on_cancel,
        on_save,
    } = editor;

    let badge_bg = lerp_hsla(p.card_bg, p.accent_bg, 0.42);
    let badge_border = lerp_hsla(p.card_border, p.accent_border, 0.55);

    let mut top_row = div()
        .w_full()
        .min_h(px(34.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .child(render_search_engine_favicon_tile(
                    preview_favicon,
                    preview_favicon_opacity,
                    FaviconTileMetrics {
                        tile_px: 32.0,
                        icon_px: 20.0,
                        globe_px: 16.0,
                    },
                    &p,
                    if is_default && !is_adding { 0.85 } else { 0.0 },
                    0.0,
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(16.0))
                        .line_height(px(22.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text_strong)
                        .truncate()
                        .child(UiLabel::new(header_title)),
                ),
        );

    if !is_adding {
        let trailing: AnyElement = if is_default {
            div()
                .flex_shrink_0()
                .px(px(10.0))
                .py(px(5.0))
                .rounded(px(6.0))
                .bg(badge_bg)
                .border_1()
                .border_color(badge_border)
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .text_size(px(14.0))
                .line_height(px(18.0))
                .text_color(p.text_strong)
                .child(VectorIcon::new(IconGlyph::Check).size(12.0))
                .child(UiLabel::new(default_badge_label))
                .into_any_element()
        } else {
            div()
                .flex_shrink_0()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    Button::new("setting-search-engine-make-default", set_default_label)
                        .size(ButtonSize::Md)
                        .palette(p)
                        .on_click(on_set_default),
                )
                .into_any_element()
        };
        top_row = top_row.child(trailing);
    }

    let name_col = div()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .text_size(px(14.0))
                .line_height(px(19.0))
                .text_color(p.text_secondary)
                .child(name_label),
        )
        .child(build_bound_text_field(
            "setting-search-engine-name-input",
            name_field,
            &p,
        ));

    let keyword_col = div()
        .w(px(SEARCH_ENGINE_KEYWORD_INPUT_WIDTH_PX))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .text_size(px(14.0))
                .line_height(px(19.0))
                .text_color(p.text_secondary)
                .truncate()
                .child(keyword_label),
        )
        .child(build_bound_text_field(
            "setting-search-engine-keyword-input",
            keyword_field,
            &p,
        ));

    let helper_fg = if helper_is_error {
        lerp_hsla(p.danger_border, p.text_strong, 0.32)
    } else {
        p.text_muted
    };

    let url_col = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .text_size(px(14.0))
                .line_height(px(19.0))
                .text_color(p.text_secondary)
                .child(url_label),
        )
        .child(build_bound_text_field(
            "setting-search-engine-url-input",
            url_field,
            &p,
        ))
        .child(
            div()
                .pt(px(1.0))
                .text_size(px(14.0))
                .line_height(px(19.0))
                .text_color(helper_fg)
                .child(helper_text),
        );

    let left_footer: AnyElement = if is_adding {
        div().into_any_element()
    } else {
        div()
            .flex_shrink_0()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                Button::new("setting-search-engine-delete", delete_label)
                    .size(ButtonSize::Md)
                    .icon(IconGlyph::Trash2)
                    .danger_on_hover()
                    .disabled(!can_delete)
                    .palette(p)
                    .on_click(on_delete),
            )
            .into_any_element()
    };

    let right_footer = div()
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            Button::new("setting-search-engine-cancel", cancel_label)
                .size(ButtonSize::Md)
                .disabled(!can_cancel)
                .palette(p)
                .on_click(on_cancel),
        )
        .child(
            Button::new("setting-search-engine-save", save_label)
                .primary()
                .size(ButtonSize::Md)
                .disabled(!can_save)
                .palette(p)
                .on_click(on_save),
        );

    let footer_row = div()
        .w_full()
        .pt(px(2.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(left_footer)
        .child(right_footer);

    let editor_bg = lerp_hsla(p.window_bg, p.card_bg, 0.72);

    div()
        .w_full()
        .px(px(16.0))
        .py(px(18.0))
        .rounded_b(px(9.0))
        .bg(editor_bg)
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(top_row)
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_start()
                .gap(px(16.0))
                .child(name_col)
                .child(keyword_col),
        )
        .child(url_col)
        .child(footer_row)
        .into_any_element()
}

impl RenderOnce for SearchEngineListCard {
    fn render(self, window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let p = self.palette;
        let has_fading_favicon = (self.editor.preview_favicon.is_some()
            && self.editor.preview_favicon_opacity < 0.999)
            || self.rows.iter().any(|row| {
                (row.visible && row.favicon.is_some() && row.favicon_opacity < 0.999)
                    || row.transition_phase.is_some_and(|t| t > 0.001 && t < 0.999)
            });
        if has_fading_favicon {
            window.request_animation_frame();
        }

        let estimated_content_h: f32 = 2.0 * SEARCH_ENGINE_LIST_PADDING_PX
            + self
                .rows
                .iter()
                .filter(|r| r.visible)
                .map(|r| {
                    (SEARCH_ENGINE_ROW_HEIGHT_PX + SEARCH_ENGINE_ROW_GAP_PX)
                        * r.transition_phase.unwrap_or(1.0)
                })
                .sum::<f32>();
        let needs_scrollbar_gutter =
            !self.overlay_scrollbars && estimated_content_h > SEARCH_ENGINE_LIST_VIEWPORT_HEIGHT_PX;
        let right_pad = if needs_scrollbar_gutter {
            SEARCH_ENGINE_LIST_SIDE_PADDING_PX + FLUENT_SCROLLBAR_THICKNESS_PX
        } else {
            SEARCH_ENGINE_LIST_SIDE_PADDING_PX
        };

        let mut title_col = div()
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .text_size(px(16.0))
                    .line_height(px(22.0))
                    .text_color(p.text_strong)
                    .child(self.title),
            );
        if let Some(desc) = self.description {
            title_col = title_col.child(
                div()
                    .text_size(px(14.0))
                    .line_height(px(20.0))
                    .text_color(p.text_secondary)
                    .child(desc),
            );
        }

        let mut restore_btn = Button::new("setting-search-engine-restore", self.restore_label)
            .size(ButtonSize::Md)
            .icon(IconGlyph::RotateCw)
            .danger_on_hover()
            .disabled(!self.can_restore_defaults)
            .palette(p);
        if let Some(cb) = self.on_restore_defaults {
            restore_btn = restore_btn.on_click(cb);
        }

        let mut add_btn = Button::new("setting-search-engine-add", self.add_label)
            .size(ButtonSize::Md)
            .icon(IconGlyph::Plus)
            .disabled(self.is_adding)
            .palette(p);
        if let Some(cb) = self.on_start_add {
            add_btn = add_btn.on_click(cb);
        }

        let header_row = div()
            .w_full()
            .px(px(16.0))
            .py(px(14.0))
            .border_b_1()
            .border_color(p.divider)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(16.0))
            .child(title_col)
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(restore_btn)
                    .child(add_btn),
            );

        let row_elements: Vec<AnyElement> = self
            .rows
            .into_iter()
            .map(|row| render_search_engine_row(row, &p))
            .collect();

        let top_list_section = div()
            .relative()
            .w_full()
            .border_b_1()
            .border_color(p.divider)
            .child(
                div()
                    .id("setting-search-engine-list-scroll")
                    .w_full()
                    .h(px(SEARCH_ENGINE_LIST_VIEWPORT_HEIGHT_PX))
                    .pt(px(SEARCH_ENGINE_LIST_PADDING_PX))
                    .pb(px(SEARCH_ENGINE_LIST_PADDING_PX))
                    .pl(px(SEARCH_ENGINE_LIST_SIDE_PADDING_PX))
                    .pr(px(right_pad))
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll_handle)
                    .children(row_elements),
            )
            .child(
                VerticalScrollbar::new("setting-search-engine-list-scrollbar", self.scroll_handle)
                    .smooth_scroll(self.smooth_scroll)
                    .overlay(self.overlay_scrollbars)
                    .palette(p),
            );

        let bottom_editor_section = render_editor_pane(self.editor, &p);

        div()
            .id(self.id)
            .w_full()
            .flex()
            .flex_col()
            .rounded(px(10.0))
            .bg(p.card_bg)
            .border_1()
            .border_color(p.card_border)
            .child(header_row)
            .child(top_list_section)
            .child(bottom_editor_section)
    }
}
