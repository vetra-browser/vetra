use gpui::{
    App, IntoElement, MouseButton, RenderImage, ScrollHandle, ShapedLine, SharedString, Window,
    div, img, prelude::*, px,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;
use vetra_core::{ExtensionInfo, Language};

use super::{PageShellConfig, page_shell};
use crate::widgets::{
    AnimatedCollapse, AnimatedHorizontalReveal, Button, ButtonSize, ClickHandler, IconButton,
    IconGlyph, SearchInput, SmoothScrollHandle, Switch, TextInputMouseDownHandler, UiPalette,
    VectorIcon,
};

pub type ExtensionIdHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;
pub type ExtensionToggleHandler = Rc<dyn Fn(&(String, bool), &mut Window, &mut App)>;

pub struct ExtensionsPageData {
    pub palette: UiPalette,
    pub language: Language,
    pub scroll_handle: ScrollHandle,
    pub smooth_scroll: SmoothScrollHandle,
    pub overlay_scrollbars: bool,
    pub bridge_available: bool,
    pub extensions: Vec<ExtensionInfo>,
    pub pinned_ids: Vec<String>,
    pub icons: HashMap<String, Arc<RenderImage>>,
    pub last_error: Option<String>,
    pub search_query: String,
    pub search_focused: bool,
    pub search_cursor: usize,
    pub search_selection: Range<usize>,
    pub search_caret_active_at: Instant,
    pub search_text_line: Rc<RefCell<Option<ShapedLine>>>,
    pub search_text_origin_x: Rc<RefCell<f32>>,
}

pub struct ExtensionsPageActions {
    pub search_mouse_down: TextInputMouseDownHandler,
    pub clear_search: ClickHandler,
    pub load_unpacked: ClickHandler,
    pub install_crx: ClickHandler,
    pub open_web_store: ClickHandler,
    pub dismiss_error: ClickHandler,
    pub set_enabled: ExtensionToggleHandler,
    pub set_incognito: ExtensionToggleHandler,
    pub toggle_pinned: ExtensionIdHandler,
    pub reload: ExtensionIdHandler,
    pub open_options: ExtensionIdHandler,
    pub uninstall: ExtensionIdHandler,
}

fn extension_matches_query(ext: &ExtensionInfo, query_lower: &str) -> bool {
    if query_lower.is_empty() {
        return true;
    }
    ext.name.to_lowercase().contains(query_lower)
        || ext.description.to_lowercase().contains(query_lower)
        || ext.id.to_lowercase().contains(query_lower)
}

struct ExtensionsPageRenderer {
    palette: UiPalette,
    language: Language,
    on_set_enabled: ExtensionToggleHandler,
    on_set_incognito: ExtensionToggleHandler,
    on_toggle_pinned: ExtensionIdHandler,
    on_reload: ExtensionIdHandler,
    on_open_options: ExtensionIdHandler,
    on_uninstall: ExtensionIdHandler,
}

impl ExtensionsPageRenderer {
    fn render_header(
        &self,
        bridge_available: bool,
        on_load_unpacked: ClickHandler,
        on_install_crx: ClickHandler,
        on_open_web_store: ClickHandler,
    ) -> impl IntoElement + use<> {
        let palette = self.palette;
        let s = self.language.strings();

        let actions = div()
            .flex_shrink_0()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                Button::new("extensions-load-unpacked-btn", s.extensions_load_unpacked)
                    .size(ButtonSize::Lg)
                    .icon(IconGlyph::FolderOpen)
                    .disabled(!bridge_available)
                    .palette(palette)
                    .on_click(on_load_unpacked),
            )
            .child(
                Button::new("extensions-install-crx-btn", s.extensions_install_crx)
                    .size(ButtonSize::Lg)
                    .icon(IconGlyph::Package)
                    .disabled(!bridge_available)
                    .palette(palette)
                    .on_click(on_install_crx),
            )
            .child(
                Button::new("extensions-open-cws-btn", s.extensions_open_web_store)
                    .size(ButtonSize::Lg)
                    .icon(IconGlyph::ExternalLink)
                    .palette(palette)
                    .on_click(on_open_web_store),
            );

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .text_size(px(28.0))
                            .line_height(px(36.0))
                            .text_color(palette.text_strong)
                            .child(s.extensions_title),
                    )
                    .child(actions),
            )
            .child(
                div()
                    .text_size(px(14.0))
                    .line_height(px(20.0))
                    .text_color(palette.text_muted)
                    .child(s.extensions_subtitle),
            )
    }

    fn render_card_title_row(&self, ext: &ExtensionInfo) -> impl IntoElement + use<> {
        let p = self.palette;
        let s = self.language.strings();
        let enabled = ext.enabled;
        let mut title_row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(16.0))
                    .line_height(px(22.0))
                    .text_color(if enabled { p.text_strong } else { p.text_muted })
                    .child(SharedString::from(ext.name.clone())),
            )
            .child(
                div()
                    .text_size(px(13.0))
                    .line_height(px(18.0))
                    .text_color(p.text_muted)
                    .child(SharedString::from(ext.version.clone())),
            );

        if ext.is_unpacked {
            title_row = title_row.child(
                div()
                    .px(px(7.0))
                    .py(px(1.5))
                    .rounded(px(5.0))
                    .bg(p.control_bg)
                    .border_1()
                    .border_color(p.control_border)
                    .text_size(px(12.0))
                    .text_color(p.text_muted)
                    .child(s.extensions_badge_unpacked),
            );
        }

        if ext.terminated {
            title_row = title_row.child(
                div()
                    .px(px(7.0))
                    .py(px(1.5))
                    .rounded(px(5.0))
                    .bg(p.danger_bg)
                    .border_1()
                    .border_color(p.danger_border)
                    .text_size(px(12.0))
                    .text_color(p.danger_text)
                    .child(s.extensions_badge_terminated),
            );
        }

        title_row
    }

    fn render_card_header(
        &self,
        ext: &ExtensionInfo,
        icon: Option<Arc<RenderImage>>,
    ) -> impl IntoElement + use<> {
        let p = self.palette;
        let ext_id = ext.id.clone();
        let enabled = ext.enabled;

        let icon_box = div()
            .w(px(36.0))
            .h(px(36.0))
            .flex_shrink_0()
            .rounded(px(8.0))
            .bg(p.control_bg)
            .border_1()
            .border_color(p.control_border)
            .flex()
            .items_center()
            .justify_center()
            .child(if let Some(render_img) = icon {
                img(render_img).w(px(24.0)).h(px(24.0)).into_any_element()
            } else {
                VectorIcon::new(IconGlyph::Puzzle)
                    .size(20.0)
                    .color(if enabled {
                        p.text_primary
                    } else {
                        p.text_muted
                    })
                    .into_any_element()
            });

        let on_enable = self.on_set_enabled.clone();
        let enable_id = ext_id.clone();
        let enable_switch = Switch::new(
            SharedString::from(format!("ext-enable-switch-{ext_id}")),
            enabled,
        )
        .palette(p)
        .on_click(move |_, window, cx| {
            on_enable(&(enable_id.clone(), !enabled), window, cx);
        });

        div()
            .w_full()
            .flex()
            .flex_row()
            .items_start()
            .gap(px(12.0))
            .child(icon_box)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(self.render_card_title_row(ext))
                    .when(!ext.description.is_empty(), |col| {
                        col.child(
                            div()
                                .text_size(px(14.0))
                                .line_height(px(20.0))
                                .text_color(p.text_muted)
                                .child(SharedString::from(ext.description.clone())),
                        )
                    }),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .pt(px(2.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(enable_switch),
            )
    }

    fn render_card_actions(
        &self,
        ext: &ExtensionInfo,
        is_pinned: bool,
    ) -> impl IntoElement + use<> {
        let p = self.palette;
        let s = self.language.strings();
        let ext_id = ext.id.clone();
        let enabled = ext.enabled;
        let has_options = !ext.options_url.is_empty();
        let is_unpacked = ext.is_unpacked;

        let on_pin = self.on_toggle_pinned.clone();
        let pin_id = ext_id.clone();
        let on_reload = self.on_reload.clone();
        let reload_id = ext_id.clone();
        let on_options = self.on_open_options.clone();
        let options_id = ext_id.clone();
        let on_uninstall = self.on_uninstall.clone();
        let uninstall_id = ext_id.clone();

        div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .child(
                AnimatedHorizontalReveal::new(
                    SharedString::from(format!("ext-pin-reveal-{ext_id}")),
                    ext.has_action && enabled,
                    move || {
                        Button::new(
                            SharedString::from(format!("ext-pin-btn-{pin_id}")),
                            if is_pinned {
                                s.extensions_popup_unpin
                            } else {
                                s.extensions_popup_pin
                            },
                        )
                        .size(ButtonSize::Md)
                        .icon(if is_pinned {
                            IconGlyph::PinOff
                        } else {
                            IconGlyph::Pin
                        })
                        .palette(p)
                        .on_click(move |_, window, cx| {
                            on_pin(&pin_id, window, cx);
                        })
                    },
                )
                .leading_gap_px(0.0),
            )
            .child(
                AnimatedHorizontalReveal::new(
                    SharedString::from(format!("ext-reload-reveal-{ext_id}")),
                    is_unpacked,
                    move || {
                        Button::new(
                            SharedString::from(format!("ext-reload-btn-{reload_id}")),
                            s.extensions_action_reload,
                        )
                        .size(ButtonSize::Md)
                        .icon(IconGlyph::RotateCw)
                        .palette(p)
                        .on_click(move |_, window, cx| {
                            on_reload(&reload_id, window, cx);
                        })
                    },
                )
                .leading_gap_px(6.0),
            )
            .child(
                AnimatedHorizontalReveal::new(
                    SharedString::from(format!("ext-options-reveal-{ext_id}")),
                    has_options,
                    move || {
                        Button::new(
                            SharedString::from(format!("ext-options-btn-{options_id}")),
                            s.extensions_action_options,
                        )
                        .size(ButtonSize::Md)
                        .icon(IconGlyph::Settings)
                        .palette(p)
                        .on_click(move |_, window, cx| {
                            on_options(&options_id, window, cx);
                        })
                    },
                )
                .leading_gap_px(6.0),
            )
            .child(
                div().pl(px(6.0)).child(
                    Button::new(
                        SharedString::from(format!("ext-remove-btn-{uninstall_id}")),
                        s.extensions_action_remove,
                    )
                    .size(ButtonSize::Md)
                    .icon(IconGlyph::Trash2)
                    .danger_on_hover()
                    .palette(p)
                    .on_click(move |_, window, cx| {
                        on_uninstall(&uninstall_id, window, cx);
                    }),
                ),
            )
    }

    fn render_card_footer(&self, ext: &ExtensionInfo, is_pinned: bool) -> impl IntoElement + use<> {
        let p = self.palette;
        let s = self.language.strings();
        let ext_id = ext.id.clone();
        let incognito = ext.incognito_enabled;
        let on_incog = self.on_set_incognito.clone();
        let incog_id = ext_id.clone();

        div()
            .w_full()
            .pt(px(10.0))
            .border_t_1()
            .border_color(p.card_border)
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        Switch::new(
                            SharedString::from(format!("ext-incognito-switch-{ext_id}")),
                            incognito,
                        )
                        .palette(p)
                        .on_click(move |_, window, cx| {
                            on_incog(&(incog_id.clone(), !incognito), window, cx);
                        }),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(p.text_muted)
                            .child(s.extensions_incognito_label),
                    ),
            )
            .child(self.render_card_actions(ext, is_pinned))
    }

    fn render_extension_card(
        &self,
        ext: &ExtensionInfo,
        is_pinned: bool,
        icon: Option<Arc<RenderImage>>,
    ) -> impl IntoElement + use<> {
        let p = self.palette;
        let ext_id = ext.id.clone();
        div()
            .id(SharedString::from(format!("ext-card-{ext_id}")))
            .w_full()
            .p(px(16.0))
            .rounded(px(10.0))
            .bg(p.card_bg)
            .border_1()
            .border_color(p.card_border)
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(self.render_card_header(ext, icon))
            .child(self.render_card_footer(ext, is_pinned))
    }

    fn render_bridge_banner(&self, bridge_available: bool) -> impl IntoElement + use<> {
        let p = self.palette;
        let s = self.language.strings();
        AnimatedCollapse::new("extensions-bridge-banner", !bridge_available, move || {
            div()
                .w_full()
                .p(px(14.0))
                .rounded(px(10.0))
                .bg(p.card_bg)
                .border_1()
                .border_color(p.card_border)
                .flex()
                .flex_row()
                .items_start()
                .gap(px(12.0))
                .child(
                    div().flex_shrink_0().pt(px(2.0)).child(
                        VectorIcon::new(IconGlyph::Info)
                            .size(18.0)
                            .color(p.text_muted),
                    ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(15.0))
                                .text_color(p.text_strong)
                                .child(s.extensions_bridge_unavailable_title),
                        )
                        .child(
                            div()
                                .text_size(px(14.0))
                                .text_color(p.text_muted)
                                .child(s.extensions_bridge_unavailable_hint),
                        ),
                )
        })
        .top_gap_px(0.0)
    }

    fn render_error_banner(
        &self,
        last_error: Option<String>,
        dismiss_error: ClickHandler,
    ) -> impl IntoElement + use<> {
        let p = self.palette;
        let has_error = last_error.is_some();
        let error_text = last_error.unwrap_or_default();
        AnimatedCollapse::new("extensions-error-banner", has_error, move || {
            div()
                .w_full()
                .px(px(14.0))
                .py(px(10.0))
                .rounded(px(10.0))
                .bg(p.danger_bg)
                .border_1()
                .border_color(p.danger_border)
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(14.0))
                        .text_color(p.danger_text)
                        .child(SharedString::from(error_text)),
                )
                .child(
                    IconButton::new("extensions-error-dismiss-btn", IconGlyph::Close)
                        .palette(p)
                        .on_click(dismiss_error),
                )
        })
        .top_gap_px(0.0)
    }

    fn render_empty_state(
        &self,
        is_empty: bool,
        empty_is_search: bool,
    ) -> impl IntoElement + use<> {
        let p = self.palette;
        let s = self.language.strings();
        AnimatedCollapse::new("extensions-empty-state", is_empty, move || {
            div()
                .w_full()
                .py(px(40.0))
                .px(px(24.0))
                .rounded(px(10.0))
                .bg(p.card_bg)
                .border_1()
                .border_color(p.card_border)
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.0))
                .child(
                    VectorIcon::new(IconGlyph::Puzzle)
                        .size(28.0)
                        .color(p.text_muted),
                )
                .child(div().text_size(px(16.0)).text_color(p.text_strong).child(
                    if empty_is_search {
                        s.extensions_empty_search
                    } else {
                        s.extensions_empty_title
                    },
                ))
                .when(!empty_is_search, |col| {
                    col.child(
                        div()
                            .text_size(px(14.0))
                            .text_color(p.text_muted)
                            .child(s.extensions_empty_hint),
                    )
                })
        })
        .fast(true)
    }
}

pub fn render_extensions_page(
    data: ExtensionsPageData,
    actions: ExtensionsPageActions,
) -> impl IntoElement {
    let p = data.palette;
    let s = data.language.strings();
    let query_lower = data.search_query.trim().to_lowercase();

    let renderer = ExtensionsPageRenderer {
        palette: p,
        language: data.language,
        on_set_enabled: actions.set_enabled,
        on_set_incognito: actions.set_incognito,
        on_toggle_pinned: actions.toggle_pinned,
        on_reload: actions.reload,
        on_open_options: actions.open_options,
        on_uninstall: actions.uninstall,
    };

    let header = renderer.render_header(
        data.bridge_available,
        actions.load_unpacked,
        actions.install_crx,
        actions.open_web_store,
    );
    let search = SearchInput::new("extensions-search-input", data.search_query.clone())
        .placeholder(s.extensions_search_placeholder)
        .focused(data.search_focused)
        .cursor(data.search_cursor)
        .selection(data.search_selection)
        .caret_active_at(data.search_caret_active_at)
        .text_metrics(data.search_text_line, data.search_text_origin_x)
        .palette(p)
        .on_mouse_down(actions.search_mouse_down)
        .on_clear(actions.clear_search);
    let bridge_banner = renderer.render_bridge_banner(data.bridge_available);
    let error_banner = renderer.render_error_banner(data.last_error, actions.dismiss_error);

    let visible_count = data
        .extensions
        .iter()
        .filter(|ext| extension_matches_query(ext, &query_lower))
        .count();
    let empty_is_search = !query_lower.is_empty() && !data.extensions.is_empty();
    let empty_card = renderer.render_empty_state(visible_count == 0, empty_is_search);

    let mut list_col = div().w_full().flex().flex_col();
    let mut first_visible = true;
    for ext in &data.extensions {
        let matches = extension_matches_query(ext, &query_lower);
        let is_pinned = data.pinned_ids.iter().any(|id| id == &ext.id);
        let icon = data.icons.get(&ext.id).cloned();
        let top_gap = if matches {
            if first_visible {
                first_visible = false;
                0.0
            } else {
                10.0
            }
        } else {
            0.0
        };
        let card = renderer.render_extension_card(ext, is_pinned, icon);
        list_col = list_col.child(
            AnimatedCollapse::new(
                SharedString::from(format!("ext-row-collapse-{}", ext.id)),
                matches,
                move || card,
            )
            .fast(true)
            .top_gap_px(top_gap),
        );
    }

    let content = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(header)
        .child(search)
        .child(bridge_banner)
        .child(error_banner)
        .child(empty_card)
        .child(list_col);

    page_shell(
        PageShellConfig {
            scroll_id: "extensions-page-scroll",
            scrollbar_id: "extensions-page-scrollbar",
            scroll_handle: data.scroll_handle,
            smooth_scroll: data.smooth_scroll,
            overlay_scrollbars: data.overlay_scrollbars,
            anim_id: "page-enter-extensions",
            palette: p,
        },
        content,
    )
}
