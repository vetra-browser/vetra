use gpui::{
    Animation, AnimationExt, App, Bounds, ClickEvent, IntoElement, MouseButton, MouseDownEvent,
    Pixels, Point, RenderImage, ScrollHandle, ShapedLine, SharedString, Window, div, img,
    prelude::*, px,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;
use vetra_core::{BookmarkFolderOption, BookmarkId, Language, format_url_for_display};

use crate::motion::{
    ICON_SWAP_DURATION, InteractiveMotion, PAGE_ENTER_DURATION, apply_press_tint, lerp_hsla,
    lerp_optional_hsla, m3_emphasized_accelerate, m3_emphasized_decelerate,
};
use crate::widgets::{
    AnimatedCollapse, AnimatedHorizontalReveal, BoundsProbe, Button, ButtonSize, Divider,
    FLUENT_SCROLLBAR_THICKNESS_PX, IconButton, IconGlyph, LinkClickDisposition, SearchInput,
    Select, SelectOption, SmoothScrollHandle, TextField, TextLink, UiLabel, UiPalette, VectorIcon,
    VerticalScrollbar, make_icon_tooltip_with_shortcut,
};

pub type SharedClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
pub type SharedMouseDownHandler = Rc<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;
pub type BookmarkIdHandler = Rc<dyn Fn(&BookmarkId, &mut Window, &mut App)>;
pub type BookmarkOpenUrlHandler =
    Rc<dyn Fn(&(String, LinkClickDisposition), &mut Window, &mut App)>;
pub type BookmarkCopyUrlHandler = Rc<dyn Fn(&(BookmarkId, String), &mut Window, &mut App)>;
pub type BookmarkDragStartHandler =
    Rc<dyn Fn(&(BookmarkId, String, bool, Point<Pixels>), &mut Window, &mut App)>;
pub type BookmarkRowBoundsMap = Rc<RefCell<HashMap<BookmarkId, (Bounds<Pixels>, bool)>>>;
pub type BookmarkFolderBoundsMap = Rc<RefCell<HashMap<BookmarkId, Bounds<Pixels>>>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BookmarksDropVisual {
    Before(BookmarkId),
    After(BookmarkId),
    IntoFolder(BookmarkId),
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "flat sidebar folder tree node view flags"
)]
#[derive(Clone)]
pub struct BookmarkTreeNodeView {
    pub id: BookmarkId,
    pub title: String,
    pub depth: usize,
    pub has_children: bool,
    pub expanded: bool,
    pub item_count: usize,
    pub is_closing: bool,
    pub animate_on_mount: bool,
    pub children: Vec<BookmarkTreeNodeView>,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "flat bookmark list row view state flags"
)]
#[derive(Clone)]
pub struct BookmarkListRowView {
    pub id: BookmarkId,
    pub title: String,
    pub is_folder: bool,
    pub url: Option<String>,
    pub folder_summary: Option<String>,
    pub search_folder_path: Option<String>,
    pub favicon: Option<Arc<RenderImage>>,
    pub slide_y: f32,
    pub is_copied: bool,
    pub copy_anim_nonce: u64,
    pub is_closing: bool,
    pub animate_on_mount: bool,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "flat inline bookmark editor view fields"
)]
pub struct BookmarkEditorViewData {
    pub heading: &'static str,
    pub submit_label: &'static str,
    pub show_url_field: bool,
    pub title_value: String,
    pub title_focused: bool,
    pub title_cursor: usize,
    pub title_selection: Range<usize>,
    pub title_caret_at: Instant,
    pub title_line: Rc<RefCell<Option<ShapedLine>>>,
    pub title_origin_x: Rc<RefCell<f32>>,
    pub url_value: String,
    pub url_focused: bool,
    pub url_cursor: usize,
    pub url_selection: Range<usize>,
    pub url_caret_at: Instant,
    pub url_line: Rc<RefCell<Option<ShapedLine>>>,
    pub url_origin_x: Rc<RefCell<f32>>,
    pub selected_folder_id: BookmarkId,
    pub folder_options: Vec<BookmarkFolderOption>,
    pub folder_select_open: bool,
    pub error: Option<SharedString>,
}

#[derive(Clone)]
pub struct BookmarkDragGhostView {
    pub dragged_id: BookmarkId,
    pub title: String,
    pub is_folder: bool,
    pub cursor_pos: Point<Pixels>,
    pub drop_target: Option<BookmarksDropVisual>,
}

pub const BOOKMARK_ROW_GAP_PX: f32 = 8.0;
const BOOKMARK_DROP_LINE_THICKNESS_PX: f32 = 3.0;
const BOOKMARK_DROP_LINE_MARGIN_PX: f32 = 10.0;

/// Computes `(pt_px, pb_px)` around the `3px` drop insertion bar at `slot_idx` (`0..=row_count`)
/// so that combined with adjacent resting gaps (`8px` above slot `0` and `8px` `top_gap_px` on each
/// row), every drop slot has symmetric `10px` margins above and below the line without altering
/// resting spacing.
#[must_use]
pub(super) fn bookmark_drop_slot_padding(slot_idx: usize, row_count: usize) -> (f32, f32) {
    let top_pad = if slot_idx == 0 {
        BOOKMARK_DROP_LINE_MARGIN_PX - BOOKMARK_ROW_GAP_PX
    } else {
        BOOKMARK_DROP_LINE_MARGIN_PX
    };
    let bottom_pad = if slot_idx < row_count {
        BOOKMARK_DROP_LINE_MARGIN_PX - BOOKMARK_ROW_GAP_PX
    } else {
        BOOKMARK_DROP_LINE_MARGIN_PX
    };
    (top_pad, bottom_pad)
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "flat bookmarks page render view state flags"
)]
pub struct BookmarksPageData {
    pub palette: UiPalette,
    pub language: Language,
    pub animations_enabled: bool,
    pub sidebar_scroll: ScrollHandle,
    pub sidebar_smooth_scroll: SmoothScrollHandle,
    pub content_scroll: ScrollHandle,
    pub content_smooth_scroll: SmoothScrollHandle,
    pub overlay_scrollbars: bool,
    pub selected_folder_id: BookmarkId,
    pub breadcrumbs: Vec<(BookmarkId, String)>,
    pub tree_root: BookmarkTreeNodeView,
    pub rows: Vec<BookmarkListRowView>,
    pub is_searching: bool,
    pub search_query: String,
    pub search_focused: bool,
    pub search_cursor: usize,
    pub search_selection: Range<usize>,
    pub search_caret_active_at: Instant,
    pub search_text_line: Rc<RefCell<Option<ShapedLine>>>,
    pub search_text_origin_x: Rc<RefCell<f32>>,
    pub editor_open: bool,
    pub editor: Option<BookmarkEditorViewData>,
    pub drag_ghost: Option<BookmarkDragGhostView>,
    pub drop_slot_epoch: u64,
    pub row_bounds: BookmarkRowBoundsMap,
    pub tree_folder_bounds: BookmarkFolderBoundsMap,
    pub breadcrumb_folder_bounds: BookmarkFolderBoundsMap,
    pub page_origin: Rc<RefCell<Option<Point<Pixels>>>>,
}

pub struct BookmarksPageActions {
    pub search_mouse_down: SharedMouseDownHandler,
    pub clear_search: SharedClickHandler,
    pub select_folder: BookmarkIdHandler,
    pub toggle_folder_expand: BookmarkIdHandler,
    pub start_add_bookmark: SharedClickHandler,
    pub start_new_folder: SharedClickHandler,
    pub start_edit_item: BookmarkIdHandler,
    pub delete_item: BookmarkIdHandler,
    pub open_bookmark: BookmarkOpenUrlHandler,
    pub copy_bookmark_url: BookmarkCopyUrlHandler,
    pub editor_title_mouse_down: SharedMouseDownHandler,
    pub editor_url_mouse_down: SharedMouseDownHandler,
    pub editor_toggle_folder_select: SharedClickHandler,
    pub editor_dismiss_folder_select: SharedMouseDownHandler,
    pub editor_select_folder: BookmarkIdHandler,
    pub editor_submit: SharedClickHandler,
    pub editor_cancel: SharedClickHandler,
    pub start_drag: BookmarkDragStartHandler,
    pub on_row_closed: Rc<dyn Fn(BookmarkId)>,
}

struct TreeRowVisuals {
    bg: Option<gpui::Hsla>,
    border: gpui::Hsla,
    text_col: gpui::Hsla,
    icon_col: gpui::Hsla,
    active_t: f32,
}

fn resolve_tree_row_visuals(
    p: &UiPalette,
    frame: crate::motion::MotionFrame,
    drop_t: f32,
) -> TreeRowVisuals {
    let active_t = frame.active.clamp(0.0, 1.0);
    let hover_t = frame.hover.clamp(0.0, 1.0);
    let drop_t = drop_t.clamp(0.0, 1.0);
    let active_rest_bg = lerp_hsla(p.card_hover_bg, p.accent_bg, 0.22);
    let active_border = lerp_hsla(p.card_hover_border, p.accent_border, 0.38);
    let idle_bg = lerp_optional_hsla(None, Some(p.card_hover_bg), hover_t);
    let base_bg = lerp_optional_hsla(idle_bg, Some(active_rest_bg), active_t);
    let bg = lerp_optional_hsla(base_bg, Some(p.accent_bg.opacity(0.32)), drop_t);
    let rest_border = lerp_optional_hsla(None, Some(active_border), active_t)
        .unwrap_or_else(gpui::transparent_black);
    let border = lerp_hsla(rest_border, p.accent_border, drop_t);
    let idle_text = lerp_hsla(p.text_secondary, p.text_strong, hover_t);
    let rest_text = lerp_hsla(idle_text, p.text_strong, active_t);
    let text_col = lerp_hsla(rest_text, p.text_strong, drop_t);
    let icon_active_fg = lerp_hsla(p.link, p.text_strong, 0.45);
    let rest_icon = lerp_hsla(idle_text, icon_active_fg, active_t);
    let icon_col = lerp_hsla(rest_icon, p.accent_border, drop_t);
    TreeRowVisuals {
        bg,
        border,
        text_col,
        icon_col,
        active_t,
    }
}

struct BookmarksPageRenderer {
    palette: UiPalette,
    language: Language,
    animations_enabled: bool,
    selected_folder_id: BookmarkId,
    is_searching: bool,
    drag_ghost: Option<BookmarkDragGhostView>,
    drop_slot_epoch: u64,
    row_bounds: BookmarkRowBoundsMap,
    tree_folder_bounds: BookmarkFolderBoundsMap,
    breadcrumb_folder_bounds: BookmarkFolderBoundsMap,
    actions: Rc<BookmarksPageActions>,
}

struct BookmarkRowCardCtx {
    palette: UiPalette,
    language: Language,
    animations_enabled: bool,
    actions: Rc<BookmarksPageActions>,
    is_dragged: bool,
    is_searching: bool,
}

impl BookmarksPageRenderer {
    fn render_tree_chevron(
        &self,
        id: BookmarkId,
        has_children: bool,
        expanded: bool,
    ) -> gpui::AnyElement {
        if id.is_root() {
            return div().into_any_element();
        }
        if !has_children {
            return div()
                .w(px(16.0))
                .h(px(16.0))
                .flex_shrink_0()
                .into_any_element();
        }
        let p = self.palette;
        let toggle_cb = self.actions.toggle_folder_expand.clone();
        InteractiveMotion::new(("bm-tree-toggle", id.0), move |frame| {
            let toggle_cb = toggle_cb.clone();
            let bg = lerp_optional_hsla(None, Some(p.control_hover_bg), frame.hover);
            let fg = lerp_hsla(p.text_muted, p.text_strong, frame.hover);
            div()
                .id(("bm-tree-toggle", id.0))
                .w(px(16.0))
                .h(px(16.0))
                .flex_shrink_0()
                .rounded(px(4.0))
                .flex()
                .items_center()
                .justify_center()
                .text_color(fg)
                .when_some(bg, gpui::Styled::bg)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, win, cx| toggle_cb(&id, win, cx))
                .child(
                    VectorIcon::new(if expanded {
                        IconGlyph::ChevronDown
                    } else {
                        IconGlyph::ChevronRight
                    })
                    .size(13.0),
                )
        })
        .into_any_element()
    }

    fn render_tree_active_indicator(palette: &UiPalette, active_t: f32) -> gpui::Div {
        div()
            .absolute()
            .left(px(0.0))
            .top_0()
            .bottom_0()
            .flex()
            .items_center()
            .child(
                div()
                    .w(px(3.0))
                    .h(px(16.0 * active_t))
                    .rounded_full()
                    .bg(palette.accent_border.opacity(active_t)),
            )
    }

    fn render_tree_count_badge(
        id: BookmarkId,
        palette: &UiPalette,
        count: usize,
    ) -> impl IntoElement + use<> {
        let count_text = SharedString::from(count.to_string());
        let text_subtle = palette.text_subtle;
        AnimatedHorizontalReveal::new(("bm-tree-count", id.0), count > 0, move || {
            div()
                .flex_shrink_0()
                .text_size(px(12.0))
                .text_color(text_subtle)
                .child(count_text)
        })
        .leading_gap_px(4.0)
    }

    fn render_tree_node_row(
        &self,
        node: &BookmarkTreeNodeView,
        is_selected: bool,
        is_drop_target: bool,
    ) -> impl IntoElement {
        let p = self.palette;
        let id = node.id;
        let is_root = id.is_root();
        let indent_px = if is_root {
            0.0
        } else {
            6.0 + vetra_core::num::usize_to_f32(node.depth.saturating_sub(1).min(6)) * 14.0
        };
        let title = SharedString::from(node.title.clone());
        let item_count = node.item_count;
        let on_select = self.actions.select_folder.clone();
        let chevron = self.render_tree_chevron(id, node.has_children, node.expanded);
        let folder_glyph = if is_root {
            if is_selected {
                IconGlyph::BookmarkFilled
            } else {
                IconGlyph::Bookmark
            }
        } else if is_selected {
            IconGlyph::FolderOpen
        } else {
            IconGlyph::Folder
        };

        InteractiveMotion::new(("bm-tree-drop", id.0), move |drop_frame| {
            let title = title.clone();
            let on_select = on_select.clone();
            let drop_t = drop_frame.active;
            InteractiveMotion::new(("bm-tree-row", id.0), move |frame| {
                let on_select = on_select.clone();
                let v = resolve_tree_row_visuals(&p, frame, drop_t);

                #[cfg_attr(
                    not(test),
                    expect(
                        unused_mut,
                        reason = "mutated only in #[cfg(test)] to attach debug selectors"
                    )
                )]
                let mut el = div()
                    .id(("bm-tree-row", id.0))
                    .relative()
                    .w_full()
                    .h(px(34.0))
                    .pl(px(10.0 + indent_px))
                    .pr(px(10.0))
                    .rounded(px(7.0))
                    .border_1()
                    .border_color(v.border)
                    .cursor_default()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .when_some(v.bg, gpui::Styled::bg)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(move |_, win, cx| on_select(&id, win, cx))
                    .child(Self::render_tree_active_indicator(&p, v.active_t))
                    .when(!is_root, |d| d.child(chevron))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(v.icon_col)
                            .child(VectorIcon::new(folder_glyph).size(15.0)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .text_size(px(14.0))
                            .text_color(v.text_col)
                            .truncate()
                            .child(UiLabel::new(title.clone())),
                    )
                    .child(Self::render_tree_count_badge(id, &p, item_count));
                #[cfg(test)]
                {
                    el = el.debug_selector(move || format!("bm-tree-row:{}", id.0));
                }
                el
            })
            .active(is_selected)
            .pressable(false)
        })
        .active(is_drop_target)
        .pressable(false)
        .disabled(true)
    }

    fn render_tree_node(&self, node: &BookmarkTreeNodeView) -> gpui::AnyElement {
        let id = node.id;
        let is_selected = !self.is_searching && id == self.selected_folder_id;
        let is_drop_target = self.drag_ghost.as_ref().and_then(|d| d.drop_target)
            == Some(BookmarksDropVisual::IntoFolder(id));
        let bounds_map = self.tree_folder_bounds.clone();
        let row = self.render_tree_node_row(node, is_selected, is_drop_target);
        let probed_row = BoundsProbe::new(row, move |b| {
            bounds_map.borrow_mut().insert(id, b);
        });

        let mut wrapper = div().w_full().flex().flex_col().child(probed_row);
        if !node.children.is_empty() {
            let children_els: Vec<gpui::AnyElement> = node
                .children
                .iter()
                .map(|child| self.render_tree_node(child))
                .collect();
            if id.is_root() {
                let mut col = div().w_full().pt(px(2.0)).flex().flex_col();
                for c in children_els {
                    col = col.child(c);
                }
                wrapper = wrapper.child(col);
            } else {
                wrapper = wrapper.child(
                    AnimatedCollapse::new(("bm-tree-children", id.0), node.expanded, move || {
                        let mut col = div().w_full().flex().flex_col();
                        for c in children_els {
                            col = col.child(c);
                        }
                        col
                    })
                    .top_gap_px(2.0)
                    .fast(true),
                );
            }
        }
        if id.is_root() {
            wrapper.into_any_element()
        } else {
            let on_closed = self.actions.on_row_closed.clone();
            AnimatedCollapse::new(
                ("bm-tree-node-collapse", id.0),
                !node.is_closing,
                move || wrapper,
            )
            .animate_on_mount(node.animate_on_mount)
            .top_gap_px(2.0)
            .fast(true)
            .on_settled_closed(move || on_closed(id))
            .into_any_element()
        }
    }

    fn render_sidebar(&self, data: &BookmarksPageData) -> impl IntoElement + use<> {
        let p = self.palette;
        let s = self.language.strings();
        let tree_el = self.render_tree_node(&data.tree_root);
        let search_input = SearchInput::new("bookmarks-search-input", data.search_query.clone())
            .placeholder(s.bookmarks_search_placeholder)
            .focused(data.search_focused)
            .cursor(data.search_cursor)
            .selection(data.search_selection.clone())
            .caret_active_at(data.search_caret_active_at)
            .text_metrics(
                data.search_text_line.clone(),
                data.search_text_origin_x.clone(),
            )
            .palette(p)
            .on_mouse_down({
                let cb = self.actions.search_mouse_down.clone();
                move |ev, win, cx| cb(ev, win, cx)
            })
            .on_clear({
                let cb = self.actions.clear_search.clone();
                move |ev, win, cx| cb(ev, win, cx)
            });

        let mut tree_scroll = div()
            .id("bookmarks-sidebar-scroll")
            .size_full()
            .px(px(12.0))
            .pb(px(20.0))
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&data.sidebar_scroll)
            .on_scroll(|_, win, _| win.refresh())
            .child(tree_el);
        if !data.overlay_scrollbars {
            tree_scroll = tree_scroll.pr(px(FLUENT_SCROLLBAR_THICKNESS_PX + 4.0));
        }

        div()
            .w(px(256.0))
            .h_full()
            .flex_shrink_0()
            .border_r_1()
            .border_color(p.card_border)
            .bg(p.window_bg)
            .flex()
            .flex_col()
            .child(
                div()
                    .w_full()
                    .px(px(16.0))
                    .pt(px(24.0))
                    .pb(px(12.0))
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        div()
                            .text_size(px(24.0))
                            .line_height(px(30.0))
                            .text_color(p.text_strong)
                            .child(s.bookmarks_title),
                    )
                    .child(search_input),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .child(tree_scroll)
                    .child(
                        VerticalScrollbar::new(
                            "bookmarks-sidebar-scrollbar",
                            data.sidebar_scroll.clone(),
                        )
                        .smooth_scroll(data.sidebar_smooth_scroll.clone())
                        .overlay(data.overlay_scrollbars)
                        .palette(p),
                    ),
            )
    }

    fn render_breadcrumbs(&self, breadcrumbs: &[(BookmarkId, String)]) -> gpui::AnyElement {
        let p = self.palette;
        let mut crumbs = div()
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(4.0));
        let last_idx = breadcrumbs.len().saturating_sub(1);
        for (idx, (fid, label)) in breadcrumbs.iter().enumerate() {
            let is_last = idx == last_idx;
            let fid = *fid;
            let text = SharedString::from(label.clone());
            if idx > 0 {
                crumbs = crumbs.child(
                    div()
                        .flex_shrink_0()
                        .text_color(p.text_subtle)
                        .child(VectorIcon::new(IconGlyph::ChevronRight).size(15.0)),
                );
            }
            if is_last {
                crumbs = crumbs.child(
                    div()
                        .text_size(px(24.0))
                        .line_height(px(32.0))
                        .text_color(p.text_strong)
                        .child(text),
                );
            } else {
                let on_select = self.actions.select_folder.clone();
                let is_drop_target = self.drag_ghost.as_ref().and_then(|d| d.drop_target)
                    == Some(BookmarksDropVisual::IntoFolder(fid));
                let crumb_bounds = self.breadcrumb_folder_bounds.clone();
                let crumb = InteractiveMotion::new(("bm-crumb-drop", fid.0), move |drop_frame| {
                    let on_select = on_select.clone();
                    let text = text.clone();
                    let drop_t = drop_frame.active.clamp(0.0, 1.0);
                    InteractiveMotion::new(("bm-crumb", fid.0), move |frame| {
                        let on_select = on_select.clone();
                        let idle_text = lerp_hsla(p.text_muted, p.text_strong, frame.hover);
                        let text_col = lerp_hsla(idle_text, p.text_strong, drop_t);
                        let idle_bg =
                            lerp_optional_hsla(None, Some(p.control_hover_bg), frame.hover);
                        let bg =
                            lerp_optional_hsla(idle_bg, Some(p.accent_bg.opacity(0.32)), drop_t);
                        let border = lerp_hsla(gpui::transparent_black(), p.accent_border, drop_t);
                        #[cfg_attr(
                            not(test),
                            expect(
                                unused_mut,
                                reason = "mutated only in #[cfg(test)] to attach debug selectors"
                            )
                        )]
                        let mut el = div()
                            .id(("bm-crumb", fid.0))
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(border)
                            .cursor_default()
                            .text_size(px(20.0))
                            .line_height(px(28.0))
                            .text_color(text_col)
                            .when_some(bg, gpui::Styled::bg)
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(move |_, win, cx| on_select(&fid, win, cx))
                            .child(text.clone());
                        #[cfg(test)]
                        {
                            el = el.debug_selector(move || format!("bm-crumb:{}", fid.0));
                        }
                        el
                    })
                    .pressable(false)
                })
                .active(is_drop_target)
                .pressable(false)
                .disabled(true);
                crumbs = crumbs.child(BoundsProbe::new(crumb, move |b| {
                    crumb_bounds.borrow_mut().insert(fid, b);
                }));
            }
        }
        crumbs.into_any_element()
    }

    fn render_header(&self, breadcrumbs: &[(BookmarkId, String)]) -> impl IntoElement {
        let p = self.palette;
        let s = self.language.strings();
        let header_anim_key = if self.is_searching {
            u64::MAX
        } else {
            self.selected_folder_id.0
        };

        let title_inner = if self.is_searching {
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(24.0))
                .line_height(px(32.0))
                .text_color(p.text_strong)
                .child(s.bookmarks_search_results)
                .into_any_element()
        } else {
            self.render_breadcrumbs(breadcrumbs)
        };
        let title_area = div()
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .items_center()
            .child(title_inner)
            .with_animation(
                ("bookmarks-header-enter", header_anim_key),
                Animation::new(PAGE_ENTER_DURATION).with_easing(m3_emphasized_decelerate),
                |el, t| el.opacity(t).ml(px(6.0 * (1.0 - t))),
            );

        let on_new_folder = self.actions.start_new_folder.clone();
        let on_add_bm = self.actions.start_add_bookmark.clone();
        let buttons = div()
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                Button::new("bookmarks-new-folder-btn", s.bookmarks_new_folder)
                    .size(ButtonSize::Lg)
                    .icon(IconGlyph::FolderPlus)
                    .palette(p)
                    .on_click(move |ev, win, cx| on_new_folder(ev, win, cx)),
            )
            .child(
                Button::new("bookmarks-add-btn", s.bookmarks_add_bookmark)
                    .primary()
                    .size(ButtonSize::Lg)
                    .icon(IconGlyph::Plus)
                    .palette(p)
                    .on_click(move |ev, win, cx| on_add_bm(ev, win, cx)),
            );

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(title_area)
                    .child(buttons),
            )
            .child(Divider::dialog().palette(p))
    }

    fn build_editor_folder_select(
        ed: &BookmarkEditorViewData,
        palette: &UiPalette,
        actions: &BookmarksPageActions,
    ) -> Select {
        let palette = *palette;
        let toggle_sel = actions.editor_toggle_folder_select.clone();
        let dismiss_sel = actions.editor_dismiss_folder_select.clone();
        let select_folder = actions.editor_select_folder.clone();
        let mut folder_select =
            Select::new("bookmarks-editor-folder-select", ed.folder_select_open)
                .palette(palette)
                .on_toggle(move |ev, win, cx| toggle_sel(ev, win, cx))
                .on_dismiss(move |ev, win, cx| dismiss_sel(ev, win, cx));
        for opt in &ed.folder_options {
            let fid = opt.id;
            let indent = "  ".repeat(opt.depth.min(5));
            let opt_label = format!("{indent}{}", opt.title);
            let cb = select_folder.clone();
            folder_select = folder_select.option(
                SelectOption::new(
                    SharedString::from(format!("bm-ed-folder-{}", fid.0)),
                    opt_label,
                    fid == ed.selected_folder_id,
                )
                .on_click(move |_, win, cx| cb(&fid, win, cx)),
            );
        }
        folder_select
    }

    fn render_editor_labeled_block(
        label: &'static str,
        palette: &UiPalette,
        control: impl IntoElement,
    ) -> gpui::Div {
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(5.0))
            .child(
                div()
                    .text_size(px(13.5))
                    .text_color(palette.text_muted)
                    .child(label),
            )
            .child(control)
    }

    fn render_editor_card(
        ed: BookmarkEditorViewData,
        palette: &UiPalette,
        language: Language,
        actions: &BookmarksPageActions,
    ) -> gpui::Div {
        let p = *palette;
        let s = language.strings();
        let folder_select = Self::build_editor_folder_select(&ed, palette, actions);
        let title_down = actions.editor_title_mouse_down.clone();
        let url_down = actions.editor_url_mouse_down.clone();
        let on_submit = actions.editor_submit.clone();
        let on_cancel = actions.editor_cancel.clone();
        let has_err = ed.error.is_some();
        let err_msg = ed.error.unwrap_or_default();
        let title_placeholder = if ed.show_url_field {
            s.bookmarks_field_name_placeholder
        } else {
            s.bookmarks_field_folder_name_placeholder
        };

        let title_field = TextField::new("bookmarks-editor-title-input", ed.title_value)
            .placeholder(title_placeholder)
            .focused(ed.title_focused)
            .cursor(ed.title_cursor)
            .selection(ed.title_selection)
            .caret_active_at(ed.title_caret_at)
            .text_metrics(ed.title_line, ed.title_origin_x)
            .palette(p)
            .on_mouse_down(move |ev, win, cx| title_down(ev, win, cx));

        let mut card = div()
            .w_full()
            .p(px(16.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(p.accent_border.opacity(0.6))
            .bg(p.card_bg)
            .flex()
            .flex_col()
            .gap(px(12.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .text_size(px(16.0))
                    .line_height(px(22.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(p.text_strong)
                    .child(ed.heading),
            )
            .child(Self::render_editor_labeled_block(
                s.bookmarks_field_name,
                palette,
                title_field,
            ));

        if ed.show_url_field {
            let url_field = TextField::new("bookmarks-editor-url-input", ed.url_value)
                .placeholder(s.bookmarks_field_url_placeholder)
                .focused(ed.url_focused)
                .cursor(ed.url_cursor)
                .selection(ed.url_selection)
                .caret_active_at(ed.url_caret_at)
                .text_metrics(ed.url_line, ed.url_origin_x)
                .palette(p)
                .on_mouse_down(move |ev, win, cx| url_down(ev, win, cx));
            card = card.child(Self::render_editor_labeled_block(
                s.bookmarks_field_url,
                palette,
                url_field,
            ));
        }

        card.child(Self::render_editor_labeled_block(
            s.bookmarks_field_folder,
            palette,
            folder_select,
        ))
        .child(
            AnimatedCollapse::new("bookmarks-editor-error", has_err, move || {
                div()
                    .text_size(px(13.0))
                    .text_color(p.danger_text)
                    .child(err_msg)
            })
            .fast(true),
        )
        .child(
            div()
                .w_full()
                .pt(px(2.0))
                .flex()
                .flex_row()
                .items_center()
                .justify_end()
                .gap(px(8.0))
                .child(
                    Button::new("bookmarks-editor-cancel-btn", s.bookmarks_cancel_button)
                        .size(ButtonSize::Md)
                        .palette(p)
                        .on_click(move |ev, win, cx| on_cancel(ev, win, cx)),
                )
                .child(
                    Button::new("bookmarks-editor-submit-btn", ed.submit_label)
                        .primary()
                        .size(ButtonSize::Md)
                        .palette(p)
                        .on_click(move |ev, win, cx| on_submit(ev, win, cx)),
                ),
        )
    }

    fn render_inline_editor(
        &self,
        editor_open: bool,
        editor: Option<BookmarkEditorViewData>,
    ) -> impl IntoElement {
        let p = self.palette;
        let lang = self.language;
        let actions = self.actions.clone();

        AnimatedCollapse::new("bookmarks-inline-editor", editor_open, move || {
            let Some(ed) = editor else {
                return div().w_full().into_any_element();
            };
            div()
                .w_full()
                .pt(px(BOOKMARK_ROW_GAP_PX))
                .pb(px(BOOKMARK_ROW_GAP_PX))
                .child(Self::render_editor_card(ed, &p, lang, &actions))
                .into_any_element()
        })
        .fast(true)
    }

    fn render_row_leading_icon(row: &BookmarkListRowView, p: &UiPalette) -> gpui::AnyElement {
        if row.is_folder {
            div()
                .w(px(28.0))
                .h(px(28.0))
                .flex_shrink_0()
                .rounded(px(6.0))
                .bg(p.accent_bg.opacity(0.18))
                .flex()
                .items_center()
                .justify_center()
                .text_color(p.accent_border)
                .child(VectorIcon::new(IconGlyph::Folder).size(16.0))
                .into_any_element()
        } else if let Some(ref fav) = row.favicon {
            div()
                .w(px(28.0))
                .h(px(28.0))
                .flex_shrink_0()
                .rounded(px(6.0))
                .bg(p.control_bg)
                .flex()
                .items_center()
                .justify_center()
                .child(img(Arc::clone(fav)).w(px(16.0)).h(px(16.0)))
                .into_any_element()
        } else {
            div()
                .w(px(28.0))
                .h(px(28.0))
                .flex_shrink_0()
                .rounded(px(6.0))
                .bg(p.control_bg)
                .flex()
                .items_center()
                .justify_center()
                .text_color(p.text_muted)
                .child(VectorIcon::new(IconGlyph::Globe).size(15.0))
                .into_any_element()
        }
    }

    fn render_row_body(
        row: &BookmarkListRowView,
        palette: &UiPalette,
        actions: &BookmarksPageActions,
    ) -> gpui::AnyElement {
        let p = *palette;
        let id = row.id;
        if row.is_folder {
            let folder_title = SharedString::from(row.title.clone());
            let summary = row.folder_summary.clone().unwrap_or_default();
            let path_opt = row.search_folder_path.clone();
            return div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(15.0))
                        .line_height(px(20.0))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(p.text_strong)
                        .truncate()
                        .child(folder_title),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .text_size(px(13.0))
                        .line_height(px(18.0))
                        .text_color(p.text_muted)
                        .child(div().truncate().child(summary))
                        .when_some(path_opt, |el, path| {
                            el.child(
                                div()
                                    .flex_shrink_0()
                                    .text_color(p.text_subtle)
                                    .child(format!("· {path}")),
                            )
                        }),
                )
                .into_any_element();
        }
        let url_raw = row.url.clone().unwrap_or_default();
        let display_url = format_url_for_display(&url_raw);
        let path_opt = row.search_folder_path.clone();
        let open_url = url_raw.clone();
        let open_cb = actions.open_bookmark.clone();
        div()
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(
                div().w_full().flex().items_center().child(
                    TextLink::new(("bm-link", id.0), row.title.clone())
                        .palette(p)
                        .text_size(15.0)
                        .on_link_click(move |disp, win, cx| {
                            open_cb(&(open_url.clone(), *disp), win, cx);
                        }),
                ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .text_size(px(13.0))
                    .line_height(px(18.0))
                    .text_color(p.text_muted)
                    .child(div().flex_1().min_w(px(0.0)).truncate().child(display_url))
                    .when_some(path_opt, |el, path| {
                        el.child(div().flex_shrink_0().text_color(p.text_subtle).child(path))
                    }),
            )
            .into_any_element()
    }

    fn render_copy_url_icon(
        id: BookmarkId,
        is_copied: bool,
        anim_nonce: u64,
        animations_enabled: bool,
    ) -> gpui::AnyElement {
        if anim_nonce == 0 || !animations_enabled {
            let glyph = if is_copied {
                IconGlyph::Check
            } else {
                IconGlyph::Copy
            };
            return VectorIcon::new(glyph).size(14.0).into_any_element();
        }
        let (out_glyph, in_glyph) = if is_copied {
            (IconGlyph::Copy, IconGlyph::Check)
        } else {
            (IconGlyph::Check, IconGlyph::Copy)
        };
        let anim_key = (id.0 << 16) | (anim_nonce & 0xffff);
        div()
            .w(px(14.0))
            .h(px(14.0))
            .flex_shrink_0()
            .relative()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(VectorIcon::new(out_glyph).size(14.0).with_animation(
                        ("bm-copy-out", anim_key),
                        Animation::new(ICON_SWAP_DURATION),
                        |icon, t| {
                            let phase = (t / 0.55).clamp(0.0, 1.0);
                            let e = m3_emphasized_accelerate(phase);
                            icon.opacity(1.0 - e).scale(1.0 - 0.4 * e)
                        },
                    )),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(VectorIcon::new(in_glyph).size(14.0).with_animation(
                        ("bm-copy-in", anim_key),
                        Animation::new(ICON_SWAP_DURATION),
                        |icon, t| {
                            let phase = ((t - 0.15) / 0.85).clamp(0.0, 1.0);
                            let e = m3_emphasized_decelerate(phase);
                            icon.opacity(e).scale(0.6 + 0.4 * e)
                        },
                    )),
            )
            .into_any_element()
    }

    fn render_copy_url_button(
        row: &BookmarkListRowView,
        copy_url: String,
        ctx: &BookmarkRowCardCtx,
    ) -> impl IntoElement + use<> {
        let p = ctx.palette;
        let s = ctx.language.strings();
        let id = row.id;
        let is_copied = row.is_copied;
        let anim_nonce = row.copy_anim_nonce;
        let animations_enabled = ctx.animations_enabled;
        let copy_cb = ctx.actions.copy_bookmark_url.clone();
        let check_color: gpui::Hsla = if p.window_bg.l > 0.5 {
            gpui::rgba(0x16_a3_4a_ff).into()
        } else {
            gpui::rgba(0x4a_de_80_ff).into()
        };
        let tooltip_text = if is_copied {
            s.bookmarks_tooltip_copied
        } else {
            s.bookmarks_tooltip_copy_url
        };

        InteractiveMotion::new(("bm-copy", id.0), move |frame| {
            let copy_cb = copy_cb.clone();
            let copy_url = copy_url.clone();
            let active_t = frame.active.clamp(0.0, 1.0);
            let hover_vis = frame.hover * (1.0 - active_t);
            let bg = lerp_optional_hsla(None, Some(p.control_hover_bg), hover_vis)
                .map(|c| apply_press_tint(c, frame.press * (1.0 - active_t)));
            let idle_fg = lerp_hsla(p.text_primary, p.text_strong, frame.hover);
            let fg = lerp_hsla(idle_fg, check_color, active_t);

            let mut el = div()
                .id(("bm-copy", id.0))
                .w(px(28.0))
                .h(px(28.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.0))
                .cursor_default()
                .text_color(fg)
                .when_some(bg, gpui::Styled::bg)
                .tooltip(make_icon_tooltip_with_shortcut(
                    tooltip_text.into(),
                    None,
                    &p,
                ))
                .child(Self::render_copy_url_icon(
                    id,
                    is_copied,
                    anim_nonce,
                    animations_enabled,
                ));
            #[cfg(test)]
            {
                el = el.debug_selector(move || format!("bm-copy:{}", id.0));
            }
            if !is_copied {
                el = el.on_click(move |_, win, cx| copy_cb(&(id, copy_url.clone()), win, cx));
            }
            el
        })
        .active(is_copied)
        .disabled(is_copied)
    }

    fn render_row_action_buttons(row: &BookmarkListRowView, ctx: &BookmarkRowCardCtx) -> gpui::Div {
        let p = ctx.palette;
        let s = ctx.language.strings();
        let id = row.id;
        let on_edit = ctx.actions.start_edit_item.clone();
        let on_delete = ctx.actions.delete_item.clone();
        let mut action_btns = div()
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());

        if !row.is_folder
            && let Some(ref url_for_copy) = row.url
        {
            action_btns =
                action_btns.child(Self::render_copy_url_button(row, url_for_copy.clone(), ctx));
        }

        action_btns
            .child(
                IconButton::new(("bm-edit", id.0), IconGlyph::Pencil)
                    .ghost()
                    .box_size(28.0)
                    .icon_size(14.0)
                    .palette(p)
                    .tooltip(s.bookmarks_tooltip_edit_item)
                    .on_click(move |_, win, cx| on_edit(&id, win, cx)),
            )
            .child(
                IconButton::new(("bm-delete", id.0), IconGlyph::Trash2)
                    .ghost()
                    .danger_on_hover()
                    .box_size(28.0)
                    .icon_size(14.0)
                    .palette(p)
                    .tooltip(s.bookmarks_tooltip_delete_item)
                    .on_click(move |_, win, cx| on_delete(&id, win, cx)),
            )
    }

    fn render_drop_slot(
        &self,
        slot_idx: usize,
        row_count: usize,
        visible: bool,
    ) -> impl IntoElement + use<> {
        let accent = self.palette.accent_border;
        let (pt, pb) = bookmark_drop_slot_padding(slot_idx, row_count);
        let key = (self.drop_slot_epoch << 16) | (slot_idx as u64);
        AnimatedCollapse::new(("bm-drop-slot", key), visible, move || {
            #[cfg_attr(
                not(test),
                expect(
                    unused_mut,
                    reason = "mutated only in #[cfg(test)] to attach debug selectors"
                )
            )]
            let mut bar = div()
                .w_full()
                .h(px(BOOKMARK_DROP_LINE_THICKNESS_PX))
                .rounded_full()
                .bg(accent);
            #[cfg(test)]
            {
                bar = bar.debug_selector(move || format!("bm-drop-bar:{slot_idx}"));
            }
            div().w_full().pt(px(pt)).pb(px(pb)).child(bar)
        })
        .fast(true)
    }

    fn render_row_drag_grip(palette: &UiPalette, hover: f32) -> gpui::Div {
        div()
            .flex_shrink_0()
            .text_color(palette.text_subtle.opacity(0.45 + 0.55 * hover))
            .cursor_grab()
            .child(VectorIcon::new(IconGlyph::GripVertical).size(14.0))
    }

    fn render_row_folder_chevron(palette: &UiPalette, hover: f32) -> gpui::Div {
        div()
            .flex_shrink_0()
            .text_color(lerp_hsla(palette.text_subtle, palette.text_primary, hover))
            .child(VectorIcon::new(IconGlyph::ChevronRight).size(15.0))
    }

    fn build_item_row_card(
        row: &BookmarkListRowView,
        frame: crate::motion::MotionFrame,
        ctx: &BookmarkRowCardCtx,
    ) -> gpui::Stateful<gpui::Div> {
        let id = row.id;
        let is_folder = row.is_folder;
        let palette = ctx.palette;
        let on_drag_start = ctx.actions.start_drag.clone();
        let open_folder = ctx.actions.select_folder.clone();
        let title_for_drag = row.title.clone();
        let drop_t = frame.active.clamp(0.0, 1.0);
        let rest_bg = lerp_hsla(
            palette.card_bg,
            palette.control_hover_bg,
            frame.hover * 0.55,
        );
        let bg = lerp_hsla(rest_bg, palette.accent_bg.opacity(0.24), drop_t);
        let rest_border = lerp_hsla(palette.card_border, palette.card_hover_border, frame.hover);
        let border = lerp_hsla(rest_border, palette.accent_border, drop_t);
        #[cfg_attr(
            not(test),
            expect(
                unused_mut,
                reason = "mutated only in #[cfg(test)] to attach debug selectors"
            )
        )]
        let mut el = div()
            .id(("bm-row-card", id.0))
            .w_full()
            .px(px(12.0))
            .py(px(10.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(border)
            .bg(bg)
            .cursor_default()
            .when(row.slide_y.abs() > 0.05, |d| {
                d.relative().top(px(row.slide_y))
            })
            .when(ctx.is_dragged, |d| d.opacity(0.45))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, win, cx| {
                on_drag_start(
                    &(id, title_for_drag.clone(), is_folder, ev.position),
                    win,
                    cx,
                );
            })
            .when(is_folder, |d| {
                d.on_click(move |_, win, cx| open_folder(&id, win, cx))
            })
            .when(!ctx.is_searching, |d| {
                d.child(Self::render_row_drag_grip(&palette, frame.hover))
            })
            .child(Self::render_row_leading_icon(row, &palette))
            .child(Self::render_row_body(row, &palette, &ctx.actions))
            .when(is_folder, |d| {
                d.child(Self::render_row_folder_chevron(&palette, frame.hover))
            })
            .child(Self::render_row_action_buttons(row, ctx));
        #[cfg(test)]
        {
            el = el.debug_selector(move || format!("bm-row-card:{}", id.0));
        }
        el
    }

    fn render_item_row(&self, row: BookmarkListRowView, top_gap: f32) -> impl IntoElement {
        let id = row.id;
        let is_folder = row.is_folder;
        let visible = !row.is_closing;
        let animate_on_mount = row.animate_on_mount;
        let is_dragged = self.drag_ghost.as_ref().is_some_and(|d| d.dragged_id == id);
        let drop_target = self.drag_ghost.as_ref().and_then(|d| d.drop_target);
        let drop_into = is_folder && drop_target == Some(BookmarksDropVisual::IntoFolder(id));
        let card_ctx = BookmarkRowCardCtx {
            palette: self.palette,
            language: self.language,
            animations_enabled: self.animations_enabled,
            actions: self.actions.clone(),
            is_dragged,
            is_searching: self.is_searching,
        };
        let row_bounds = self.row_bounds.clone();
        let on_row_closed = self.actions.on_row_closed.clone();

        AnimatedCollapse::new(("bm-row-collapse", id.0), visible, move || {
            let mut card = InteractiveMotion::new(("bm-row-card", id.0), move |frame| {
                Self::build_item_row_card(&row, frame, &card_ctx)
            })
            .active(drop_into)
            .pressable(false);

            if is_dragged {
                card = card.disabled(true);
            }

            BoundsProbe::new(card, move |b| {
                row_bounds.borrow_mut().insert(id, (b, is_folder));
            })
        })
        .animate_on_mount(animate_on_mount)
        .top_gap_px(top_gap)
        .fast(true)
        .on_settled_closed(move || {
            on_row_closed(id);
        })
    }

    fn render_empty_state(&self, visible: bool) -> impl IntoElement {
        let p = self.palette;
        let s = self.language.strings();
        let is_searching = self.is_searching;
        let icon = if is_searching {
            IconGlyph::Search
        } else {
            IconGlyph::Bookmark
        };
        let title = if is_searching {
            s.bookmarks_empty_search
        } else {
            s.bookmarks_empty_folder
        };
        let hint = (!is_searching).then_some(s.bookmarks_empty_folder_hint);

        AnimatedCollapse::new("bookmarks-empty-placeholder", visible, move || {
            div().w_full().pt(px(BOOKMARK_ROW_GAP_PX)).child(
                div()
                    .w_full()
                    .py(px(48.0))
                    .px(px(24.0))
                    .rounded(px(12.0))
                    .border_1()
                    .border_color(p.card_border)
                    .bg(p.card_bg)
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(8.0))
                    .text_color(p.text_muted)
                    .child(VectorIcon::new(icon).size(28.0))
                    .child(
                        div()
                            .text_size(px(15.0))
                            .text_color(p.text_primary)
                            .child(UiLabel::new(title)),
                    )
                    .when_some(hint, |el, h| {
                        el.child(div().text_size(px(13.5)).text_color(p.text_muted).child(h))
                    }),
            )
        })
        .fast(true)
    }

    fn render_drag_ghost_overlay(
        &self,
        ghost: &BookmarkDragGhostView,
        page_origin: Option<Point<Pixels>>,
    ) -> impl IntoElement {
        let p = self.palette;
        let origin = page_origin.unwrap_or_default();
        let x = (f32::from(ghost.cursor_pos.x) - f32::from(origin.x) + 14.0).max(4.0);
        let y = (f32::from(ghost.cursor_pos.y) - f32::from(origin.y) + 14.0).max(4.0);
        let icon = if ghost.is_folder {
            IconGlyph::Folder
        } else {
            IconGlyph::Bookmark
        };
        #[cfg_attr(
            not(test),
            expect(
                unused_mut,
                reason = "mutated only in #[cfg(test)] to attach debug selectors"
            )
        )]
        let mut ghost_el = div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .cursor_grabbing()
            .max_w(px(260.0))
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(p.accent_border)
            .bg(p.popup_bg)
            .shadow_md()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(7.0))
            .child(
                div()
                    .flex_shrink_0()
                    .text_color(p.accent_border)
                    .child(VectorIcon::new(icon).size(14.0)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .text_size(px(13.0))
                    .text_color(p.text_strong)
                    .truncate()
                    .child(UiLabel::new(ghost.title.clone())),
            );
        #[cfg(test)]
        {
            ghost_el = ghost_el.debug_selector(|| "bookmarks-drag-ghost".to_string());
        }
        ghost_el
    }
    fn render_rows_column(&self, rows: Vec<BookmarkListRowView>) -> gpui::Div {
        let row_count = rows.len();
        let active_drop_slot = self
            .drag_ghost
            .as_ref()
            .and_then(|d| d.drop_target)
            .and_then(|target| match target {
                BookmarksDropVisual::Before(id) => rows.iter().position(|r| r.id == id),
                BookmarksDropVisual::After(id) => {
                    rows.iter().position(|r| r.id == id).map(|i| i + 1)
                }
                BookmarksDropVisual::IntoFolder(_) => None,
            });

        let mut rows_col = div().w_full().flex().flex_col();
        for (idx, row) in rows.into_iter().enumerate() {
            rows_col = rows_col
                .child(self.render_drop_slot(idx, row_count, active_drop_slot == Some(idx)))
                .child(self.render_item_row(row, BOOKMARK_ROW_GAP_PX));
        }
        if row_count > 0 {
            rows_col = rows_col.child(self.render_drop_slot(
                row_count,
                row_count,
                active_drop_slot == Some(row_count),
            ));
        }
        rows_col
    }

    fn render_drag_shield() -> gpui::Stateful<gpui::Div> {
        #[cfg_attr(
            not(test),
            expect(
                unused_mut,
                reason = "mutated only in #[cfg(test)] to attach debug selectors"
            )
        )]
        let mut drag_shield = div()
            .id("bookmarks-drag-shield")
            .absolute()
            .inset_0()
            .occlude()
            .cursor_grabbing();
        #[cfg(test)]
        {
            drag_shield = drag_shield.debug_selector(|| "bookmarks-drag-shield".to_string());
        }
        drag_shield
    }
}

pub fn render_bookmarks_page(
    data: BookmarksPageData,
    actions: BookmarksPageActions,
) -> impl IntoElement {
    let p = data.palette;
    let overlay_scrollbars = data.overlay_scrollbars;
    let page_origin_slot = data.page_origin.clone();
    let page_origin_val = *data.page_origin.borrow();
    let has_live_rows = data.rows.iter().any(|r| !r.is_closing);

    let renderer = BookmarksPageRenderer {
        palette: p,
        language: data.language,
        animations_enabled: data.animations_enabled,
        selected_folder_id: data.selected_folder_id,
        is_searching: data.is_searching,
        drag_ghost: data.drag_ghost.clone(),
        drop_slot_epoch: data.drop_slot_epoch,
        row_bounds: data.row_bounds.clone(),
        tree_folder_bounds: data.tree_folder_bounds.clone(),
        breadcrumb_folder_bounds: data.breadcrumb_folder_bounds.clone(),
        actions: Rc::new(actions),
    };

    let sidebar = renderer.render_sidebar(&data);
    let header = renderer.render_header(&data.breadcrumbs);
    let editor = renderer.render_inline_editor(data.editor_open, data.editor);
    let empty_placeholder = renderer.render_empty_state(!has_live_rows);
    let rows_col = renderer.render_rows_column(data.rows);

    let folder_body = div()
        .w_full()
        .flex()
        .flex_col()
        .child(editor)
        .child(empty_placeholder)
        .child(rows_col)
        .with_animation(
            ("bookmarks-folder-enter", data.selected_folder_id.0),
            Animation::new(PAGE_ENTER_DURATION).with_easing(m3_emphasized_decelerate),
            |el, t| el.opacity(t).mt(px(8.0 * (1.0 - t))),
        );

    let mut content_scroll = div()
        .id("bookmarks-content-scroll")
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .overflow_y_scroll()
        .track_scroll(&data.content_scroll)
        .on_scroll(|_, win, _| win.refresh());
    if !overlay_scrollbars {
        content_scroll = content_scroll.pr(px(FLUENT_SCROLLBAR_THICKNESS_PX));
    }

    let content_pane = div()
        .relative()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .child(
            content_scroll.child(
                div()
                    .w_full()
                    .max_w(px(860.0))
                    .flex_shrink_0()
                    .px(px(36.0))
                    .py(px(28.0))
                    .flex()
                    .flex_col()
                    .gap(px(BOOKMARK_ROW_GAP_PX))
                    .child(header)
                    .child(folder_body),
            ),
        )
        .child(
            VerticalScrollbar::new("bookmarks-content-scrollbar", data.content_scroll)
                .smooth_scroll(data.content_smooth_scroll)
                .overlay(overlay_scrollbars)
                .palette(p),
        );

    let mut root = div()
        .relative()
        .size_full()
        .bg(p.window_bg)
        .text_color(p.text_primary)
        .flex()
        .flex_row()
        .when(data.drag_ghost.is_some(), gpui::Styled::cursor_grabbing)
        .child(sidebar)
        .child(content_pane);
    if let Some(ref ghost) = data.drag_ghost {
        root = root
            .child(BookmarksPageRenderer::render_drag_shield())
            .child(renderer.render_drag_ghost_overlay(ghost, page_origin_val));
    }

    BoundsProbe::new(root, move |b| {
        *page_origin_slot.borrow_mut() = Some(b.origin);
    })
}
