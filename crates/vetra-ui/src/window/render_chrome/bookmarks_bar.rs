use super::super::bookmarks_bar::{
    BOOKMARKS_BAR_ICON_SIZE_PX, BOOKMARKS_BAR_ITEM_GAP_PX, BOOKMARKS_BAR_ITEM_MAX_WIDTH_PX,
    BOOKMARKS_BAR_OVERFLOW_BTN_WIDTH_PX, BOOKMARKS_BAR_PILL_PAD_X_PX, BookmarksBarRootAnchor,
    compute_horizontal_bookmarks_visible_count,
};
use super::super::*;
use super::{ChromePanelRenderCtx, TAB_STRIP_FLEX_WEIGHT, ToolbarItemRenderState, ToolbarSlotFlex};
use crate::dialogs::BookmarksBarContextTarget;
use crate::motion::{AnimatedPhase, sample_folder_icon_morph};
use crate::widgets::{
    AnimatedCollapse, AnimatedHorizontalReveal, FLUENT_SCROLLBAR_THICKNESS_PX, VerticalScrollbar,
    system_prefers_overlay_scrollbars,
};
use gpui::{ElementId, img};
use vetra_core::{BookmarkId, BookmarkNode, BookmarksBarDisplayMode};

const BOOKMARKS_BAR_ITEM_HEIGHT_PX: f32 = 24.0;
const BOOKMARKS_BAR_ICON_GAP_PX: f32 = 6.0;
const BOOKMARKS_BAR_TREE_CHEVRON_SIZE_PX: f32 = 11.0;
const BOOKMARKS_BAR_TREE_INDENT_STEP_PX: f32 = 14.0;
const BOOKMARKS_BAR_TREE_MAX_INDENT_DEPTH: usize = 6;
const BOOKMARKS_BAR_PILL_H_PAD_PX: f32 = BOOKMARKS_BAR_PILL_PAD_X_PX * 2.0;
const BOOKMARKS_BAR_PILL_H_BORDER_PX: f32 = 2.0;
const BOOKMARKS_BAR_ICON_ONLY_WIDTH_PX: f32 = 28.0;
const BOOKMARKS_BAR_MIN_WIDTH_PX: f32 = 64.0;

type MouseDownHandler = Box<dyn Fn(&gpui::MouseDownEvent, &mut Window, &mut App)>;
type MouseUpHandler = Box<dyn Fn(&gpui::MouseUpEvent, &mut Window, &mut App)>;
type ClickHandler = Box<dyn Fn(&gpui::ClickEvent, &mut Window, &mut App)>;
type HoverHandler = Box<dyn Fn(&bool, &mut Window, &mut App)>;

struct BookmarksBarPillListeners {
    left_down: MouseDownHandler,
    click: ClickHandler,
    mid_down: Option<MouseDownHandler>,
    mid_up: Option<MouseUpHandler>,
    right_down: MouseDownHandler,
    right_up: MouseUpHandler,
    hover: HoverHandler,
}

struct PillSecondaryListeners {
    mid_down: Option<MouseDownHandler>,
    mid_up: Option<MouseUpHandler>,
    right_down: MouseDownHandler,
    right_up: MouseUpHandler,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BookmarksBarPillLayout {
    Horizontal { icon_only: bool },
    VerticalIconOnly,
    VerticalTree { show_chevron_slot: bool },
}

enum BookmarksBarPillKind {
    Bookmark {
        favicon: Option<Arc<gpui::RenderImage>>,
    },
    Folder {
        expanded_tree: bool,
        open_popup: bool,
        drop_target: bool,
    },
}

impl BookmarksBarPillKind {
    const fn is_folder(&self) -> bool {
        matches!(self, Self::Folder { .. })
    }

    const fn is_expanded_tree(&self) -> bool {
        matches!(
            self,
            Self::Folder {
                expanded_tree: true,
                ..
            }
        )
    }

    const fn is_open_popup(&self) -> bool {
        matches!(
            self,
            Self::Folder {
                open_popup: true,
                ..
            }
        )
    }

    const fn is_drop_target(&self) -> bool {
        matches!(
            self,
            Self::Folder {
                drop_target: true,
                ..
            }
        )
    }

    const fn show_open_folder_icon(&self) -> bool {
        matches!(
            self,
            Self::Folder {
                expanded_tree: true,
                ..
            } | Self::Folder {
                open_popup: true,
                ..
            } | Self::Folder {
                drop_target: true,
                ..
            }
        )
    }

    fn favicon(&self) -> Option<&Arc<gpui::RenderImage>> {
        match self {
            Self::Bookmark { favicon } => favicon.as_ref(),
            Self::Folder { .. } => None,
        }
    }
}

impl BookmarksBarPillLayout {
    const fn is_vertical(self) -> bool {
        !matches!(self, Self::Horizontal { .. })
    }

    const fn icon_only(self) -> bool {
        matches!(
            self,
            Self::Horizontal { icon_only: true } | Self::VerticalIconOnly
        )
    }

    const fn inline_tree(self) -> bool {
        matches!(self, Self::VerticalTree { .. })
    }

    const fn show_chevron_slot(self) -> bool {
        matches!(
            self,
            Self::VerticalTree {
                show_chevron_slot: true
            }
        )
    }
}

struct TreeChevronSlot {
    id: BookmarkId,
    is_folder: bool,
    is_expanded: bool,
    muted_fg: Hsla,
}

struct BookmarksBarPillContext {
    style: ResolvedInteractiveStyle,
    active_style: ResolvedInteractiveStyle,
    hover_spring: Option<gpui::SpringConfig>,
    active_spring: Option<gpui::SpringConfig>,
    radius: f32,
    border_insets: (f32, f32, f32, f32),
    layout: BookmarksBarPillLayout,
    customizing: bool,
    accent: Hsla,
    muted_fg: Hsla,
}

struct BookmarksBarSlotInput<'a> {
    item_state: &'a ToolbarItemRenderState,
    items: &'a [BookmarkNode],
    pill_ctx: &'a BookmarksBarPillContext,
    dragged_id: Option<BookmarkId>,
    drop_target: Option<BookmarkDropTarget>,
    is_shared_panel: bool,
    folder_id: BookmarkId,
}

impl ChromePanelRenderCtx<'_> {
    fn bookmarks_bar_pill_context(&self, has_any_folder: bool) -> BookmarksBarPillContext {
        let style = self
            .window_ref
            .resolve_chrome_interactive(None, &["bookmark-item"]);
        let active_style = self
            .window_ref
            .resolve_chrome_interactive(None, &["bookmark-item", "active"]);
        let (hover_spring, active_spring) = resolve_css_motion_springs(&style.base);
        let radius = style.base.border_radius.unwrap_or(6.0);
        let border_insets = style_border_widths(&style.base);
        let icon_only = self.window_ref.settings.bookmarks_bar_display
            == BookmarksBarDisplayMode::IconOnly
            || (self.is_vertical && self.side_collapsed);
        let layout = if !self.is_vertical {
            BookmarksBarPillLayout::Horizontal { icon_only }
        } else if icon_only {
            BookmarksBarPillLayout::VerticalIconOnly
        } else {
            BookmarksBarPillLayout::VerticalTree {
                show_chevron_slot: has_any_folder,
            }
        };
        let palette = self.window_ref.ui_palette();
        BookmarksBarPillContext {
            style,
            active_style,
            hover_spring,
            active_spring,
            radius,
            border_insets,
            layout,
            customizing: self.customizing,
            accent: palette.accent_border,
            muted_fg: palette.text_muted,
        }
    }

    fn measure_horizontal_pill_widths(
        items: &[BookmarkNode],
        icon_only: bool,
        window: &Window,
    ) -> Vec<f32> {
        if icon_only {
            return vec![BOOKMARKS_BAR_ICON_ONLY_WIDTH_PX; items.len()];
        }
        let text_style = window.text_style();
        let font = text_style.font();
        let color = text_style.color;
        let text_system = window.text_system();
        items
            .iter()
            .map(|node| {
                let label: SharedString = node.title.clone().into();
                let run = gpui::TextRun {
                    len: label.len(),
                    font: font.clone(),
                    color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let text_w =
                    f32::from(text_system.shape_line(label, px(12.0), &[run], None).width).ceil();
                let ideal = BOOKMARKS_BAR_PILL_H_PAD_PX
                    + BOOKMARKS_BAR_PILL_H_BORDER_PX
                    + BOOKMARKS_BAR_ICON_SIZE_PX
                    + BOOKMARKS_BAR_ICON_GAP_PX
                    + text_w
                    + 2.0;
                ideal.clamp(
                    BOOKMARKS_BAR_ICON_ONLY_WIDTH_PX,
                    BOOKMARKS_BAR_ITEM_MAX_WIDTH_PX,
                )
            })
            .collect()
    }

    fn build_pill_bounds_callback(
        &self,
        id: BookmarkId,
        applied_slide: f32,
        is_vertical: bool,
    ) -> impl Fn(Bounds<Pixels>) + 'static {
        let map = self.window_ref.bookmarks_bar.item_bounds.clone();
        move |bounds: Bounds<Pixels>| {
            let resting = if is_vertical {
                Bounds::new(
                    point(
                        bounds.origin.x,
                        px(f32::from(bounds.origin.y) - applied_slide),
                    ),
                    bounds.size,
                )
            } else {
                Bounds::new(
                    point(
                        px(f32::from(bounds.origin.x) - applied_slide),
                        bounds.origin.y,
                    ),
                    bounds.size,
                )
            };
            map.borrow_mut().insert(id, resting);
        }
    }

    fn build_pill_secondary_listeners(
        id: BookmarkId,
        is_folder: bool,
        parent_id: BookmarkId,
        url_opt: Option<String>,
        cx: &mut Context<VetraWindow>,
    ) -> PillSecondaryListeners {
        let mid_down: Option<MouseDownHandler> = url_opt.clone().map(|url| {
            Box::new(
                cx.listener(move |this, _ev: &gpui::MouseDownEvent, _win, cx| {
                    this.bookmarks_bar.middle_pressed_bookmark = Some((id, url.clone()));
                    cx.stop_propagation();
                }),
            ) as MouseDownHandler
        });
        let mid_up: Option<MouseUpHandler> = url_opt.clone().map(|_| {
            Box::new(cx.listener(move |this, ev: &gpui::MouseUpEvent, win, cx| {
                if let Some((pressed_id, url)) = this.bookmarks_bar.middle_pressed_bookmark.take()
                    && pressed_id == id
                {
                    let disp = if ev.modifiers.shift {
                        LinkClickDisposition::Gesture(
                            vetra_core::LinkClickGesture::ShiftMiddleClick,
                        )
                    } else {
                        LinkClickDisposition::Gesture(vetra_core::LinkClickGesture::MiddleClick)
                    };
                    this.open_bookmark_url_with_disposition(&url, disp, win, cx);
                    cx.stop_propagation();
                }
            })) as MouseUpHandler
        });
        let right_down = Box::new(cx.listener(
            move |this, _ev: &gpui::MouseDownEvent, _win, cx| {
                let target = if is_folder {
                    let direct_count = this
                        .shared_bookmarks
                        .lock()
                        .map_or(0, |g| g.store.direct_bookmark_urls(id).len());
                    BookmarksBarContextTarget::Folder {
                        id,
                        parent_id,
                        direct_bookmark_count: direct_count,
                    }
                } else {
                    BookmarksBarContextTarget::Bookmark {
                        id,
                        url: url_opt.clone().unwrap_or_default(),
                        parent_id,
                    }
                };
                this.bookmarks_bar.right_pressed_target = Some(target);
                cx.stop_propagation();
            },
        ));
        let right_up = Box::new(cx.listener(move |this, ev: &gpui::MouseUpEvent, win, cx| {
            if let Some(target) = this.bookmarks_bar.right_pressed_target.take() {
                this.open_bookmarks_bar_context_menu(target, ev.position, win, cx);
                cx.stop_propagation();
            }
        }));
        PillSecondaryListeners {
            mid_down,
            mid_up,
            right_down,
            right_up,
        }
    }

    fn build_bar_left_down_handler(cx: &mut Context<VetraWindow>) -> MouseDownHandler {
        Box::new(cx.listener(|this, _ev: &gpui::MouseDownEvent, _win, cx| {
            if this.is_any_popup_menu_open(cx) {
                this.dismiss_all_popup_menus(cx);
            }
            cx.stop_propagation();
        }))
    }

    fn build_bookmarks_bar_pill_primary_listeners(
        id: BookmarkId,
        is_folder: bool,
        is_vertical: bool,
        inline_tree: bool,
        url_opt: Option<String>,
        ordered_ids: &[BookmarkId],
        cx: &mut Context<VetraWindow>,
    ) -> (MouseDownHandler, ClickHandler) {
        let ordered_for_drag = ordered_ids.to_vec();
        let left_down: MouseDownHandler = Box::new(cx.listener(
            move |this, ev: &gpui::MouseDownEvent, _win, cx| {
                if is_folder && !inline_tree {
                    let anchor = BookmarksBarRootAnchor::Folder(id);
                    if this.bookmarks_bar.active_root_anchor == Some(anchor)
                        && this.is_bookmarks_bar_menu_open(cx)
                    {
                        this.bookmarks_bar.suppress_next_click_anchor = Some(anchor);
                        this.close_all_bookmarks_bar_menus(false, cx);
                        cx.notify();
                        cx.stop_propagation();
                        return;
                    }
                } else if this.is_any_popup_menu_open(cx) {
                    this.dismiss_all_popup_menus(cx);
                }
                this.begin_bookmarks_bar_drag(
                    id,
                    is_folder,
                    is_vertical,
                    ev.position,
                    ordered_for_drag.clone(),
                    cx,
                );
                cx.stop_propagation();
            },
        ));
        let click: ClickHandler =
            Box::new(cx.listener(move |this, ev: &gpui::ClickEvent, win, cx| {
                if this.bookmarks_bar.drag.as_ref().is_some_and(|d| d.active) {
                    return;
                }
                this.bookmarks_bar.drag = None;
                this.close_chrome_tooltip(false, cx);
                if is_folder {
                    if !inline_tree
                        && this.bookmarks_bar.suppress_next_click_anchor
                            == Some(BookmarksBarRootAnchor::Folder(id))
                    {
                        this.bookmarks_bar.suppress_next_click_anchor = None;
                        return;
                    }
                    if inline_tree {
                        this.toggle_bookmarks_bar_tree_folder(id, cx);
                    } else {
                        this.toggle_bookmarks_bar_folder_menu(id, None, false, win, cx);
                    }
                } else if let Some(ref url) = url_opt {
                    let disp = LinkClickDisposition::from_primary_click(ev);
                    this.open_bookmark_url_with_disposition(url, disp, win, cx);
                }
            }));
        (left_down, click)
    }

    fn build_bookmarks_bar_pill_listeners(
        &self,
        node: &BookmarkNode,
        is_vertical: bool,
        inline_tree: bool,
        ordered_ids: &[BookmarkId],
        cx: &mut Context<VetraWindow>,
    ) -> BookmarksBarPillListeners {
        let id = node.id;
        let is_folder = node.is_folder();
        let url_opt = node.url().map(str::to_string);
        let tip_bounds_map = self.window_ref.bookmarks_bar.item_bounds.clone();
        let tip_label: SharedString = match &url_opt {
            Some(url) if !node.title.eq_ignore_ascii_case(url) => {
                SharedString::from(format!("{} — {}", node.title, url))
            }
            Some(url) => SharedString::from(url.clone()),
            None => SharedString::from(node.title.clone()),
        };
        let tip_key = SharedString::from(format!("bbar-item-{}", id.0));

        let (left_down, click) = Self::build_bookmarks_bar_pill_primary_listeners(
            id,
            is_folder,
            is_vertical,
            inline_tree,
            url_opt.clone(),
            ordered_ids,
            cx,
        );
        let secondary =
            Self::build_pill_secondary_listeners(id, is_folder, node.parent_id, url_opt, cx);
        let hover = Box::new(cx.listener(move |this, hovered: &bool, win, cx| {
            if *hovered {
                if is_folder && !inline_tree && this.bookmarks_bar.active_root_anchor.is_some() {
                    this.toggle_bookmarks_bar_folder_menu(id, None, true, win, cx);
                } else {
                    let b = tip_bounds_map.borrow().get(&id).copied();
                    this.set_chrome_tooltip_hover(
                        &tip_key,
                        true,
                        tip_label.clone(),
                        None,
                        b,
                        win,
                        cx,
                    );
                }
            } else {
                this.set_chrome_tooltip_hover(
                    &tip_key,
                    false,
                    tip_label.clone(),
                    None,
                    None,
                    win,
                    cx,
                );
            }
        }));

        BookmarksBarPillListeners {
            left_down,
            click,
            mid_down: secondary.mid_down,
            mid_up: secondary.mid_up,
            right_down: secondary.right_down,
            right_up: secondary.right_up,
            hover,
        }
    }

    fn render_bookmarks_bar_pill_leading_icon(
        id: BookmarkId,
        is_folder: bool,
        is_open_or_drop: bool,
        favicon: Option<&Arc<gpui::RenderImage>>,
    ) -> AnyElement {
        if is_folder {
            let target = if is_open_or_drop { 1.0 } else { 0.0 };
            return AnimatedPhase::new(("bbar-folder-icon", id.0), target, |phase| {
                if phase <= 0.001 {
                    return VectorIcon::new(IconGlyph::Folder)
                        .size(BOOKMARKS_BAR_ICON_SIZE_PX)
                        .into_any_element();
                }
                if phase >= 0.999 {
                    return VectorIcon::new(IconGlyph::FolderOpen)
                        .size(BOOKMARKS_BAR_ICON_SIZE_PX)
                        .into_any_element();
                }
                let s = sample_folder_icon_morph(phase);
                div()
                    .relative()
                    .w(px(BOOKMARKS_BAR_ICON_SIZE_PX))
                    .h(px(BOOKMARKS_BAR_ICON_SIZE_PX))
                    .flex_shrink_0()
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                VectorIcon::new(IconGlyph::Folder)
                                    .size(BOOKMARKS_BAR_ICON_SIZE_PX)
                                    .opacity(s.closed_opacity)
                                    .scale(s.closed_scale),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                VectorIcon::new(IconGlyph::FolderOpen)
                                    .size(BOOKMARKS_BAR_ICON_SIZE_PX)
                                    .opacity(s.open_opacity)
                                    .scale(s.open_scale),
                            ),
                    )
                    .into_any_element()
            })
            .into_any_element();
        }
        if let Some(fav) = favicon {
            return img(fav.clone())
                .w(px(BOOKMARKS_BAR_ICON_SIZE_PX))
                .h(px(BOOKMARKS_BAR_ICON_SIZE_PX))
                .rounded(px(2.0))
                .into_any_element();
        }
        VectorIcon::new(IconGlyph::Globe)
            .size(13.0)
            .into_any_element()
    }

    fn apply_pill_size_and_padding(
        el: gpui::Stateful<gpui::Div>,
        layout: BookmarksBarPillLayout,
        depth: usize,
    ) -> gpui::Stateful<gpui::Div> {
        match layout {
            BookmarksBarPillLayout::VerticalIconOnly => el.w_full().justify_center().px(px(4.0)),
            BookmarksBarPillLayout::VerticalTree { .. } => {
                let indent =
                    vetra_core::num::usize_to_f32(depth.min(BOOKMARKS_BAR_TREE_MAX_INDENT_DEPTH))
                        * BOOKMARKS_BAR_TREE_INDENT_STEP_PX;
                el.w_full()
                    .gap(px(BOOKMARKS_BAR_ICON_GAP_PX))
                    .pl(px(6.0 + indent))
                    .pr(px(7.0))
            }
            BookmarksBarPillLayout::Horizontal { icon_only: true } => el
                .w(px(BOOKMARKS_BAR_ICON_ONLY_WIDTH_PX))
                .justify_center()
                .px(px(4.0)),
            BookmarksBarPillLayout::Horizontal { icon_only: false } => el
                .max_w(px(BOOKMARKS_BAR_ITEM_MAX_WIDTH_PX))
                .gap(px(BOOKMARKS_BAR_ICON_GAP_PX))
                .px(px(BOOKMARKS_BAR_PILL_PAD_X_PX)),
        }
    }

    fn append_pill_icon_and_label(
        mut el: gpui::Stateful<gpui::Div>,
        leading: AnyElement,
        title: SharedString,
        is_vertical: bool,
        icon_only: bool,
        chevron_slot: Option<TreeChevronSlot>,
    ) -> gpui::Stateful<gpui::Div> {
        if let Some(ch) = chevron_slot {
            let mut slot = div()
                .w(px(12.0))
                .h(px(12.0))
                .mr(px(-2.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .text_color(ch.muted_fg);
            if ch.is_folder {
                let target = if ch.is_expanded { 1.0 } else { 0.0 };
                slot = slot.child(AnimatedPhase::new(
                    ("bbar-tree-chevron", ch.id.0),
                    target,
                    |phase| {
                        let sample = sample_folder_icon_morph(phase);
                        VectorIcon::new(IconGlyph::ChevronRight)
                            .size(BOOKMARKS_BAR_TREE_CHEVRON_SIZE_PX)
                            .rotate(sample.chevron_rotation_rad)
                    },
                ));
            }
            el = el.child(slot);
        }
        el = el.child(
            div()
                .w(px(BOOKMARKS_BAR_ICON_SIZE_PX))
                .h(px(BOOKMARKS_BAR_ICON_SIZE_PX))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .child(leading),
        );
        if !icon_only {
            el = el.child(
                div()
                    .min_w_0()
                    .when(is_vertical, gpui::Styled::flex_1)
                    .text_size(px(12.0))
                    .line_height(px(16.0))
                    .truncate()
                    .child(UiLabel::new(title)),
            );
        }
        el
    }

    fn attach_pill_pointer_listeners(
        mut el: gpui::Stateful<gpui::Div>,
        listeners: BookmarksBarPillListeners,
        customizing: bool,
    ) -> gpui::Stateful<gpui::Div> {
        if customizing {
            return el;
        }
        el = el
            .on_hover(listeners.hover)
            .on_mouse_down(gpui::MouseButton::Left, listeners.left_down)
            .on_click(listeners.click)
            .on_mouse_down(gpui::MouseButton::Right, listeners.right_down)
            .on_mouse_up(gpui::MouseButton::Right, listeners.right_up);
        if let Some(md) = listeners.mid_down {
            el = el.on_mouse_down(gpui::MouseButton::Middle, md);
        }
        if let Some(mu) = listeners.mid_up {
            el = el.on_mouse_up(gpui::MouseButton::Middle, mu);
        }
        el
    }

    fn wrap_pill_with_drag_state(
        pill: impl IntoElement,
        is_vertical: bool,
        is_being_dragged: bool,
        slide_delta: f32,
        drop_target: Option<BookmarkDropTarget>,
        id: BookmarkId,
        accent: Hsla,
    ) -> AnyElement {
        let mut wrapper = div()
            .relative()
            .when(is_vertical, gpui::Styled::w_full)
            .when(!is_vertical, gpui::Styled::flex_shrink_0)
            .when(is_being_dragged, |el| el.opacity(0.32))
            .when(slide_delta.abs() > 0.25, |el| {
                if is_vertical {
                    el.top(px(slide_delta))
                } else {
                    el.left(px(slide_delta))
                }
            })
            .child(pill);
        if drop_target == Some(BookmarkDropTarget::Before(id)) {
            wrapper = wrapper.child(Self::render_drop_indicator_bar(is_vertical, true, accent));
        }
        if drop_target == Some(BookmarkDropTarget::After(id)) {
            wrapper = wrapper.child(Self::render_drop_indicator_bar(is_vertical, false, accent));
        }
        wrapper.into_any_element()
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "assembles the interactive element for a single bookmarks bar or tree pill"
    )]
    fn build_bookmarks_bar_pill_interactive(
        id: BookmarkId,
        elem_id: ElementId,
        pill_sel: String,
        title: SharedString,
        depth: usize,
        kind: BookmarksBarPillKind,
        on_bounds: impl Fn(Bounds<Pixels>) + 'static,
        listeners: BookmarksBarPillListeners,
        pill_ctx: &BookmarksBarPillContext,
    ) -> InteractiveMotion {
        let inactive_st = pill_ctx.style.clone();
        let active_st = pill_ctx.active_style.clone();
        let layout = pill_ctx.layout;
        let is_folder = kind.is_folder();
        let is_open_popup = kind.is_open_popup();
        let is_drop_target = kind.is_drop_target();
        let chevron_slot = layout.show_chevron_slot().then_some(TreeChevronSlot {
            id,
            is_folder,
            is_expanded: kind.is_expanded_tree(),
            muted_fg: pill_ctx.muted_fg,
        });
        let customizing = pill_ctx.customizing;
        let accent = pill_ctx.accent;
        let radius = pill_ctx.radius;
        let border_insets = pill_ctx.border_insets;

        InteractiveMotion::new(elem_id.clone(), move |frame| {
            let mut el = Self::apply_pill_size_and_padding(
                apply_animated_interactive_style(
                    div()
                        .id(elem_id)
                        .relative()
                        .flex()
                        .flex_row()
                        .items_center()
                        .h(px(BOOKMARKS_BAR_ITEM_HEIGHT_PX))
                        .rounded(px(radius))
                        .cursor_default(),
                    &inactive_st,
                    Some(&active_st),
                    frame,
                ),
                layout,
                depth,
            );
            if is_drop_target {
                el = el.bg(accent.opacity(0.22)).child(customize_outline_overlay(
                    border_insets,
                    radius,
                    accent,
                    false,
                    None,
                ));
            }
            let leading = Self::render_bookmarks_bar_pill_leading_icon(
                id,
                is_folder,
                kind.show_open_folder_icon(),
                kind.favicon(),
            );
            el = Self::append_pill_icon_and_label(
                el,
                leading,
                title,
                layout.is_vertical(),
                layout.icon_only(),
                chevron_slot,
            );
            el = Self::attach_pill_pointer_listeners(el, listeners, customizing);
            #[cfg(test)]
            {
                let sel = pill_sel.clone();
                el = el.debug_selector(move || sel.clone());
            }
            #[cfg(not(test))]
            let _ = &pill_sel;
            el
        })
        .active(is_open_popup)
        .pressable(!is_folder)
        .hover_spring(pill_ctx.hover_spring)
        .active_spring(pill_ctx.active_spring)
        .on_bounds(on_bounds)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "renders a single bookmarks bar or inline vertical tree row from shared slot context"
    )]
    fn render_bookmarks_bar_pill(
        &self,
        node: &BookmarkNode,
        depth: usize,
        pill_ctx: &BookmarksBarPillContext,
        ordered_ids: &[BookmarkId],
        dragged_id: Option<BookmarkId>,
        drop_target: Option<BookmarkDropTarget>,
        cx: &mut Context<VetraWindow>,
    ) -> AnyElement {
        let id = node.id;
        let layout = pill_ctx.layout;
        let kind = if node.is_folder() {
            BookmarksBarPillKind::Folder {
                expanded_tree: layout.inline_tree()
                    && self.window_ref.bookmarks_bar.expanded_folders.contains(&id),
                open_popup: !layout.inline_tree()
                    && self.window_ref.bookmarks_bar.active_root_anchor
                        == Some(BookmarksBarRootAnchor::Folder(id)),
                drop_target: drop_target == Some(BookmarkDropTarget::IntoFolder(id)),
            }
        } else {
            BookmarksBarPillKind::Bookmark {
                favicon: node
                    .url()
                    .and_then(|u| self.window_ref.resolve_cached_favicon_image(u, cx)),
            }
        };
        let is_being_dragged = dragged_id == Some(id);
        let slide_delta = if is_being_dragged {
            0.0
        } else {
            self.window_ref
                .bookmarks_bar
                .slide_offsets
                .get(&id)
                .map_or(0.0, |s| s.x)
        };
        let applied_slide = if slide_delta.abs() > 0.25 {
            slide_delta
        } else {
            0.0
        };
        let on_bounds = self.build_pill_bounds_callback(id, applied_slide, layout.is_vertical());
        let listeners = self.build_bookmarks_bar_pill_listeners(
            node,
            layout.is_vertical(),
            layout.inline_tree(),
            ordered_ids,
            cx,
        );
        let pill = Self::build_bookmarks_bar_pill_interactive(
            id,
            ElementId::Name(SharedString::from(format!("bbar-item-{}", id.0))),
            format!("bbar-item-{}", id.0),
            node.title.clone().into(),
            depth,
            kind,
            on_bounds,
            listeners,
            pill_ctx,
        );

        Self::wrap_pill_with_drag_state(
            pill,
            layout.is_vertical(),
            is_being_dragged,
            slide_delta,
            drop_target,
            id,
            pill_ctx.accent,
        )
    }

    fn render_drop_indicator_bar(is_vertical: bool, leading: bool, accent: Hsla) -> gpui::Div {
        if is_vertical {
            let mut bar = div()
                .absolute()
                .left(px(2.0))
                .right(px(2.0))
                .h(px(2.0))
                .rounded(px(1.0))
                .bg(accent);
            if leading {
                bar = bar.top(px(-2.0));
            } else {
                bar = bar.bottom(px(-2.0));
            }
            bar
        } else {
            let mut bar = div()
                .absolute()
                .top(px(2.0))
                .bottom(px(2.0))
                .w(px(2.0))
                .rounded(px(1.0))
                .bg(accent);
            if leading {
                bar = bar.left(px(-3.0));
            } else {
                bar = bar.right(px(-3.0));
            }
            bar
        }
    }

    fn build_overflow_button_listeners(
        &self,
        overflow_nodes: Vec<BookmarkNode>,
        tip_bounds_slot: state::BoundsSlot,
        cx: &mut Context<VetraWindow>,
    ) -> (MouseDownHandler, ClickHandler, HoverHandler) {
        let tip_label = self
            .window_ref
            .settings
            .language
            .strings()
            .bookmarks_bar_overflow_tooltip;
        let overflow_for_click = overflow_nodes.clone();
        let on_mouse_down: MouseDownHandler =
            Box::new(cx.listener(|this, _ev: &gpui::MouseDownEvent, _win, cx| {
                let anchor = BookmarksBarRootAnchor::Overflow;
                if this.bookmarks_bar.active_root_anchor == Some(anchor)
                    && this.is_bookmarks_bar_menu_open(cx)
                {
                    this.bookmarks_bar.suppress_next_click_anchor = Some(anchor);
                    this.close_all_bookmarks_bar_menus(false, cx);
                    cx.notify();
                }
                cx.stop_propagation();
            }));
        let on_click: ClickHandler =
            Box::new(cx.listener(move |this, _ev: &gpui::ClickEvent, win, cx| {
                this.close_chrome_tooltip(false, cx);
                if this.bookmarks_bar.suppress_next_click_anchor
                    == Some(BookmarksBarRootAnchor::Overflow)
                {
                    this.bookmarks_bar.suppress_next_click_anchor = None;
                    return;
                }
                this.toggle_bookmarks_bar_overflow_menu(&overflow_for_click, false, win, cx);
            }));
        let on_hover: HoverHandler = Box::new(cx.listener(move |this, hovered: &bool, win, cx| {
            let tip_key = SharedString::from("bbar-overflow");
            if *hovered {
                if this.bookmarks_bar.active_root_anchor.is_some() {
                    this.toggle_bookmarks_bar_overflow_menu(&overflow_nodes, true, win, cx);
                } else {
                    let b = *tip_bounds_slot.borrow();
                    this.set_chrome_tooltip_hover(
                        &tip_key,
                        true,
                        SharedString::from(tip_label),
                        None,
                        b,
                        win,
                        cx,
                    );
                }
            } else {
                this.set_chrome_tooltip_hover(
                    &tip_key,
                    false,
                    SharedString::from(tip_label),
                    None,
                    None,
                    win,
                    cx,
                );
            }
        }));
        (on_mouse_down, on_click, on_hover)
    }

    fn render_overflow_button(
        &self,
        pill_ctx: &BookmarksBarPillContext,
        overflow_nodes: Vec<BookmarkNode>,
        cx: &mut Context<VetraWindow>,
    ) -> impl IntoElement {
        let has_overflow = !overflow_nodes.is_empty();
        let is_open = self.window_ref.bookmarks_bar.active_root_anchor
            == Some(BookmarksBarRootAnchor::Overflow);
        let inactive_st = pill_ctx.style.clone();
        let active_st = pill_ctx.active_style.clone();
        let radius = pill_ctx.radius;
        let hover_spring = pill_ctx.hover_spring;
        let active_spring = pill_ctx.active_spring;
        let customizing = pill_ctx.customizing;
        let btn_bounds_slot = self.window_ref.bookmarks_bar.overflow_btn_bounds.clone();
        let (on_mouse_down, on_click, on_hover) =
            self.build_overflow_button_listeners(overflow_nodes, btn_bounds_slot.clone(), cx);

        AnimatedHorizontalReveal::new("bbar-overflow-reveal", has_overflow, move || {
            InteractiveMotion::new("bbar-overflow-btn", move |frame| {
                let mut btn = apply_animated_interactive_style(
                    div()
                        .id("bbar-overflow-btn")
                        .relative()
                        .w(px(BOOKMARKS_BAR_OVERFLOW_BTN_WIDTH_PX))
                        .h(px(BOOKMARKS_BAR_ITEM_HEIGHT_PX))
                        .px(px(0.0))
                        .rounded(px(radius))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_default(),
                    &inactive_st,
                    Some(&active_st),
                    frame,
                )
                .child(VectorIcon::new(IconGlyph::ChevronsRight).size(14.0));
                if !customizing {
                    btn = btn
                        .on_hover(on_hover)
                        .on_mouse_down(gpui::MouseButton::Left, on_mouse_down)
                        .on_click(on_click);
                }
                btn
            })
            .active(is_open)
            .pressable(false)
            .hover_spring(hover_spring)
            .active_spring(active_spring)
            .on_bounds(move |bounds| {
                *btn_bounds_slot.borrow_mut() = Some(bounds);
            })
        })
        .leading_gap_px(BOOKMARKS_BAR_ITEM_GAP_PX)
    }

    fn attach_customize_overlay_if_active(
        &self,
        el: gpui::Stateful<gpui::Div>,
        item_state: &ToolbarItemRenderState,
        cx: &mut Context<VetraWindow>,
    ) -> gpui::Stateful<gpui::Div> {
        if !self.customizing {
            return el;
        }
        let badge_bg = self.window_ref.ui_palette().popup_bg.opacity(0.85);
        let is_dragged = item_state.is_dragged;
        let item_customize_border = item_state.item_customize_border;
        let drag_handlers = self.make_toolbar_drag_handlers(item_state.item_idx, cx);
        el.child(customize_outline_overlay(
            (0.0, 0.0, 0.0, 0.0),
            6.0,
            item_customize_border,
            !is_dragged,
            None,
        ))
        .child(customize_settings_badge_overlay(
            (0.0, 0.0, 0.0, 0.0),
            item_customize_border,
            badge_bg,
        ))
        .child(
            div()
                .id("chrome-bookmarks-bar-drag-shield")
                .absolute()
                .inset_0()
                .occlude()
                .cursor_grab()
                .when(is_dragged, gpui::Styled::cursor_grabbing)
                .on_mouse_down(gpui::MouseButton::Left, drag_handlers.drag_start)
                .on_mouse_down(gpui::MouseButton::Right, drag_handlers.right_down)
                .on_mouse_up(gpui::MouseButton::Right, drag_handlers.right_up),
        )
    }

    fn is_bookmarks_bar_shared_panel(&self) -> bool {
        self.window_ref
            .settings
            .panels
            .get(self.panel)
            .is_some_and(|p| {
                p.items.iter().any(|it| {
                    !matches!(
                        it,
                        ToolbarItem::BookmarksBar
                            | ToolbarItem::Spacer
                            | ToolbarItem::FlexibleSpacer
                            | ToolbarItem::Separator
                    )
                })
            })
    }

    fn build_bar_right_click_handlers(
        folder_id: BookmarkId,
        cx: &mut Context<VetraWindow>,
    ) -> (MouseDownHandler, MouseUpHandler) {
        let right_down = Box::new(cx.listener(
            move |this, _ev: &gpui::MouseDownEvent, _win, cx| {
                this.bookmarks_bar.right_pressed_target =
                    Some(BookmarksBarContextTarget::Bar { folder_id });
                cx.stop_propagation();
            },
        ));
        let right_up = Box::new(cx.listener(move |this, ev: &gpui::MouseUpEvent, win, cx| {
            if let Some(target) = this.bookmarks_bar.right_pressed_target.take() {
                this.open_bookmarks_bar_context_menu(target, ev.position, win, cx);
                cx.stop_propagation();
            }
        }));
        (right_down, right_up)
    }

    fn render_empty_bookmarks_bar_placeholder(
        icon_only: bool,
        center_icon: bool,
        label: &'static str,
        muted: Hsla,
    ) -> gpui::Div {
        div()
            .h(px(BOOKMARKS_BAR_ITEM_HEIGHT_PX))
            .px(px(6.0))
            .flex()
            .flex_row()
            .items_center()
            .when(center_icon && icon_only, gpui::Styled::justify_center)
            .gap(px(6.0))
            .text_color(muted)
            .child(VectorIcon::new(IconGlyph::Bookmark).size(13.0))
            .when(!icon_only, |el| {
                el.child(
                    div()
                        .min_w_0()
                        .text_size(px(12.0))
                        .line_height(px(16.0))
                        .truncate()
                        .child(UiLabel::new(label)),
                )
            })
    }

    pub(super) fn render_bookmarks_bar_item(
        &self,
        item_state: &ToolbarItemRenderState,
        window: &Window,
        cx: &mut Context<VetraWindow>,
    ) -> AnyElement {
        let items = self.window_ref.bookmarks_bar_items();
        let has_any_folder = items.iter().any(BookmarkNode::is_folder);
        let pill_ctx = self.bookmarks_bar_pill_context(has_any_folder);
        let dragged_id = self
            .window_ref
            .bookmarks_bar
            .drag
            .as_ref()
            .filter(|d| d.active)
            .map(|d| d.dragged_id);
        let drop_target = self
            .window_ref
            .bookmarks_bar
            .drag
            .as_ref()
            .filter(|d| d.active)
            .and_then(|d| d.drop_target);
        let input = BookmarksBarSlotInput {
            item_state,
            items: &items,
            pill_ctx: &pill_ctx,
            dragged_id,
            drop_target,
            is_shared_panel: self.is_bookmarks_bar_shared_panel(),
            folder_id: self.window_ref.resolved_bookmarks_bar_folder_id(),
        };
        if self.is_vertical {
            self.render_vertical_bookmarks_bar_slot(&input, cx)
        } else {
            self.render_horizontal_bookmarks_bar_slot(&input, window, cx)
        }
    }

    fn wrap_horizontal_bookmarks_bar_slot(
        &self,
        row: gpui::Stateful<gpui::Div>,
        item_state: &ToolbarItemRenderState,
        is_shared_panel: bool,
    ) -> AnyElement {
        let leading_gap = item_state.leading_gap;
        if is_shared_panel {
            let visible = item_state.item_visible;
            let reveal =
                AnimatedHorizontalReveal::new("chrome-bookmarks-bar-reveal", visible, move || row)
                    .leading_gap_px(leading_gap);
            let flex = if !visible {
                ToolbarSlotFlex::Fixed
            } else if self.has_flexible_spacer {
                ToolbarSlotFlex::Preferred {
                    basis_px: 260.0 + leading_gap,
                    min_width_px: BOOKMARKS_BAR_MIN_WIDTH_PX + leading_gap,
                }
            } else {
                ToolbarSlotFlex::Grow {
                    weight: 2.0,
                    min_width_px: BOOKMARKS_BAR_MIN_WIDTH_PX + leading_gap,
                }
            };
            return self.wrap_toolbar_item(item_state, reveal.into_any_element(), flex);
        }
        let strip_slot = div().w_full().min_w_0().pl(px(leading_gap)).child(row);
        let flex = if self.has_flexible_spacer {
            ToolbarSlotFlex::Preferred {
                basis_px: 320.0 + leading_gap,
                min_width_px: BOOKMARKS_BAR_MIN_WIDTH_PX + leading_gap,
            }
        } else {
            ToolbarSlotFlex::Grow {
                weight: TAB_STRIP_FLEX_WEIGHT,
                min_width_px: BOOKMARKS_BAR_MIN_WIDTH_PX + leading_gap,
            }
        };
        self.wrap_toolbar_item(item_state, strip_slot.into_any_element(), flex)
    }

    fn render_horizontal_bookmarks_bar_slot(
        &self,
        input: &BookmarksBarSlotInput<'_>,
        window: &Window,
        cx: &mut Context<VetraWindow>,
    ) -> AnyElement {
        let ordered_ids: Vec<BookmarkId> = input.items.iter().map(|n| n.id).collect();
        let avail_w = self.window_ref.bookmarks_bar.container_width_px.get();
        let pill_widths = Self::measure_horizontal_pill_widths(
            input.items,
            input.pill_ctx.layout.icon_only(),
            window,
        );
        let visible_count = compute_horizontal_bookmarks_visible_count(
            &pill_widths,
            avail_w,
            BOOKMARKS_BAR_ITEM_GAP_PX,
            BOOKMARKS_BAR_OVERFLOW_BTN_WIDTH_PX,
        );
        let (visible_nodes, overflow_nodes) =
            input.items.split_at(visible_count.min(input.items.len()));

        let bounds_probe = self.make_bounds_probe(
            input.item_state.key,
            input.item_state.visual_dx,
            Some(self.window_ref.bookmarks_bar.bar_bounds.clone()),
        );
        let width_slot = self.window_ref.bookmarks_bar.container_width_px.clone();
        let width_probe = canvas(
            move |bounds, _win, _cx| {
                let w = f32::from(bounds.size.width);
                if w > 1.0 {
                    width_slot.set(w);
                }
            },
            |_bounds, (), _win, _cx| {},
        )
        .absolute()
        .inset_0();
        let (bar_right_down, bar_right_up) =
            Self::build_bar_right_click_handlers(input.folder_id, cx);
        let bar_left_down = Self::build_bar_left_down_handler(cx);

        let mut row = div()
            .id("chrome-bookmarks-bar-slot")
            .relative()
            .w_full()
            .min_w_0()
            .h(px(BOOKMARKS_BAR_ITEM_HEIGHT_PX))
            .rounded(px(6.0))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(BOOKMARKS_BAR_ITEM_GAP_PX))
            .overflow_hidden()
            .when(!self.customizing, |el| {
                el.on_mouse_down(gpui::MouseButton::Left, bar_left_down)
                    .on_mouse_down(gpui::MouseButton::Right, bar_right_down)
                    .on_mouse_up(gpui::MouseButton::Right, bar_right_up)
            })
            .child(bounds_probe)
            .child(width_probe);

        let placeholder_icon_only = input.pill_ctx.layout.icon_only();
        let placeholder_label = self
            .window_ref
            .settings
            .language
            .strings()
            .bookmarks_bar_empty_hint;
        let placeholder_muted = self.window_ref.ui_palette().text_muted;
        row = row.child(AnimatedHorizontalReveal::new(
            "bbar-empty-placeholder-h",
            input.items.is_empty(),
            move || {
                Self::render_empty_bookmarks_bar_placeholder(
                    placeholder_icon_only,
                    false,
                    placeholder_label,
                    placeholder_muted,
                )
            },
        ));
        for node in visible_nodes {
            row = row.child(self.render_bookmarks_bar_pill(
                node,
                0,
                input.pill_ctx,
                &ordered_ids,
                input.dragged_id,
                input.drop_target,
                cx,
            ));
        }
        row = row.child(self.render_overflow_button(input.pill_ctx, overflow_nodes.to_vec(), cx));
        let row = self.attach_customize_overlay_if_active(row, input.item_state, cx);
        self.wrap_horizontal_bookmarks_bar_slot(row, input.item_state, input.is_shared_panel)
    }

    fn render_vertical_tree_nodes(
        &self,
        nodes: &[BookmarkNode],
        depth: usize,
        input: &BookmarksBarSlotInput<'_>,
        ordered_ids: &[BookmarkId],
        cx: &mut Context<VetraWindow>,
    ) -> Vec<AnyElement> {
        let empty_label = self
            .window_ref
            .settings
            .language
            .strings()
            .bookmarks_bar_empty_folder;
        let mut out = Vec::with_capacity(nodes.len());
        for node in nodes {
            let pill = self.render_bookmarks_bar_pill(
                node,
                depth,
                input.pill_ctx,
                ordered_ids,
                input.dragged_id,
                input.drop_target,
                cx,
            );
            if !node.is_folder() || !input.pill_ctx.layout.inline_tree() {
                out.push(pill);
                continue;
            }
            let folder_id = node.id;
            let is_expanded = self
                .window_ref
                .bookmarks_bar
                .expanded_folders
                .contains(&folder_id);
            let is_closing = self
                .window_ref
                .bookmarks_bar
                .closing_tree_folders
                .borrow()
                .contains(&folder_id);
            if !is_expanded && !is_closing {
                out.push(pill);
                continue;
            }
            let children = self.window_ref.bookmarks_bar_children_of(folder_id);
            let child_depth = depth + 1;
            let child_els = if children.is_empty() {
                let indent = vetra_core::num::usize_to_f32(
                    child_depth.min(BOOKMARKS_BAR_TREE_MAX_INDENT_DEPTH),
                ) * BOOKMARKS_BAR_TREE_INDENT_STEP_PX;
                vec![
                    div()
                        .w_full()
                        .h(px(BOOKMARKS_BAR_ITEM_HEIGHT_PX))
                        .pl(px(22.0 + indent))
                        .pr(px(7.0))
                        .flex()
                        .items_center()
                        .text_size(px(12.0))
                        .line_height(px(16.0))
                        .text_color(input.pill_ctx.muted_fg)
                        .truncate()
                        .child(UiLabel::new(empty_label))
                        .into_any_element(),
                ]
            } else {
                self.render_vertical_tree_nodes(&children, child_depth, input, ordered_ids, cx)
            };
            let closing_set = self.window_ref.bookmarks_bar.closing_tree_folders.clone();
            let branch = AnimatedCollapse::new(
                ("bbar-tree-children", folder_id.0),
                is_expanded,
                move || {
                    let mut col = div().w_full().flex().flex_col().gap(px(2.0));
                    for c in child_els {
                        col = col.child(c);
                    }
                    col
                },
            )
            .animate_on_mount(true)
            .top_gap_px(2.0)
            .fast(true)
            .on_settled_closed(move || {
                closing_set.borrow_mut().remove(&folder_id);
            });
            out.push(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(pill)
                    .child(branch)
                    .into_any_element(),
            );
        }
        out
    }

    fn render_vertical_bookmarks_bar_slot(
        &self,
        input: &BookmarksBarSlotInput<'_>,
        cx: &mut Context<VetraWindow>,
    ) -> AnyElement {
        let ordered_ids: Vec<BookmarkId> = if input.pill_ctx.layout.inline_tree() {
            self.window_ref.bookmarks_bar_visible_tree_ids()
        } else {
            input.items.iter().map(|n| n.id).collect()
        };
        let overlay = system_prefers_overlay_scrollbars();
        let p = self.window_ref.ui_palette();
        let scroll = self.window_ref.bookmarks_bar.vertical_scroll.clone();
        let smooth = self.window_ref.bookmarks_bar.vertical_smooth_scroll.clone();
        let bounds_probe = self.make_bounds_probe(
            input.item_state.key,
            input.item_state.visual_dx,
            Some(self.window_ref.bookmarks_bar.bar_bounds.clone()),
        );
        let (bar_right_down, bar_right_up) =
            Self::build_bar_right_click_handlers(input.folder_id, cx);
        let bar_left_down = Self::build_bar_left_down_handler(cx);

        let mut list = div()
            .id("chrome-bookmarks-bar-vertical-list")
            .w_full()
            .when(!input.is_shared_panel, |el| el.flex_1().min_h_0())
            .when(input.is_shared_panel, |el| el.max_h(px(220.0)))
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .when(!overlay && !self.side_collapsed, |el| {
                el.pr(px(FLUENT_SCROLLBAR_THICKNESS_PX))
            })
            .flex()
            .flex_col()
            .gap(px(2.0));

        let placeholder_icon_only = input.pill_ctx.layout.icon_only();
        let placeholder_label = self
            .window_ref
            .settings
            .language
            .strings()
            .bookmarks_bar_empty_hint;
        let placeholder_muted = p.text_muted;
        list = list.child(
            AnimatedCollapse::new(
                "bbar-empty-placeholder-v",
                input.items.is_empty(),
                move || {
                    Self::render_empty_bookmarks_bar_placeholder(
                        placeholder_icon_only,
                        true,
                        placeholder_label,
                        placeholder_muted,
                    )
                },
            )
            .fast(true),
        );
        for item_el in self.render_vertical_tree_nodes(input.items, 0, input, &ordered_ids, cx) {
            list = list.child(item_el);
        }

        let mut slot = div()
            .id("chrome-bookmarks-bar-slot")
            .relative()
            .w_full()
            .when(!input.is_shared_panel, |el| el.h_full().min_h_0())
            .when(input.is_shared_panel, |el| el.max_h(px(220.0)))
            .rounded(px(6.0))
            .flex()
            .flex_col()
            .overflow_hidden()
            .when(!self.customizing, |el| {
                el.on_mouse_down(gpui::MouseButton::Left, bar_left_down)
                    .on_mouse_down(gpui::MouseButton::Right, bar_right_down)
                    .on_mouse_up(gpui::MouseButton::Right, bar_right_up)
            })
            .child(bounds_probe)
            .child(list);

        if !self.side_collapsed && !input.items.is_empty() {
            slot = slot.child(
                VerticalScrollbar::new("chrome-bookmarks-bar-vertical-scrollbar", scroll)
                    .smooth_scroll(smooth)
                    .palette(p)
                    .overlay(overlay),
            );
        }

        let slot = self.attach_customize_overlay_if_active(slot, input.item_state, cx);
        let wrapped = div()
            .w_full()
            .when(!input.is_shared_panel, |el| el.h_full().min_h_0())
            .when(input.item_state.is_dragged, |el| {
                el.opacity(0.22).cursor_grabbing()
            })
            .child(slot);

        if input.is_shared_panel {
            return AnimatedCollapse::new(
                "chrome-bookmarks-bar-vertical-collapse",
                input.item_state.item_visible,
                move || wrapped,
            )
            .into_any_element();
        }
        wrapped.into_any_element()
    }
}
