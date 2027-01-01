use gpui::{
    App, Context, ElementId, FocusHandle, IntoElement, KeyDownEvent, MouseButton, Pixels, Point,
    Render, RenderImage, ScrollHandle, SharedString, Window, div, img, prelude::*, px,
};
use std::rc::Rc;
use std::sync::Arc;
use vetra_core::{BookmarkId, Language};

use super::menus::MENU_POPUP_SLIDE_OFFSET_PX;
use super::popup_motion::{PopupAppCallback, PopupWindowMotion};
use crate::motion::{InteractiveMotion, apply_press_tint, lerp_hsla, lerp_optional_hsla};
use crate::widgets::{
    FLUENT_SCROLLBAR_THICKNESS_PX, IconGlyph, LinkClickDisposition, MENU_ITEM_HEIGHT_PX,
    MENU_ITEM_HORIZONTAL_PADDING_PX, MENU_POPUP_BORDER_PX, MENU_POPUP_DEFAULT_MAX_WIDTH,
    MENU_POPUP_PADDING_PX, MenuItem, PopupShell, SmoothScrollHandle, UiLabel, UiPalette,
    VectorIcon, VerticalScrollbar, measure_menu_popup_width,
    measure_menu_popup_width_with_submenus, menu_popup_height, new_smooth_scroll_handle,
    sync_window_hover_state, system_prefers_overlay_scrollbars,
};

pub const BOOKMARKS_BAR_MENU_MAX_WIDTH_PX: f32 = 340.0;
pub const BOOKMARKS_BAR_MENU_MIN_WIDTH_PX: f32 = 180.0;
pub const BOOKMARKS_BAR_MENU_MAX_HEIGHT_PX: f32 = 460.0;
pub const BOOKMARKS_BAR_MENU_GAP_PX: f32 = 4.0;
pub const BOOKMARKS_BAR_MENU_ROW_H_PAD_PX: f32 = 7.0;
pub const BOOKMARKS_BAR_MENU_LEADING_ICON_OFFSET_X_PX: f32 =
    MENU_POPUP_BORDER_PX + MENU_POPUP_PADDING_PX + BOOKMARKS_BAR_MENU_ROW_H_PAD_PX;

#[derive(Clone)]
pub enum BookmarksBarMenuEntry {
    Bookmark {
        id: BookmarkId,
        title: String,
        url: String,
        favicon: Option<Arc<RenderImage>>,
    },
    Folder {
        id: BookmarkId,
        title: String,
    },
}

impl BookmarksBarMenuEntry {
    #[must_use]
    pub const fn id(&self) -> BookmarkId {
        match self {
            Self::Bookmark { id, .. } | Self::Folder { id, .. } => *id,
        }
    }

    #[must_use]
    pub fn title(&self) -> &str {
        match self {
            Self::Bookmark { title, .. } | Self::Folder { title, .. } => title.as_str(),
        }
    }

    #[must_use]
    pub const fn is_folder(&self) -> bool {
        matches!(self, Self::Folder { .. })
    }
}

#[derive(Debug, Clone)]
pub enum BookmarksBarMenuEvent {
    OpenBookmark {
        url: String,
        disposition: LinkClickDisposition,
    },
    HoverFolder {
        folder_id: BookmarkId,
        row_top_y: f32,
        depth: usize,
    },
    HoverNonFolder {
        depth: usize,
    },
    RightClickItem {
        target_id: BookmarkId,
        is_folder: bool,
        window_pos: Point<Pixels>,
        depth: usize,
    },
}

pub type BookmarksBarMenuEventHandler = Rc<dyn Fn(BookmarksBarMenuEvent, &mut App)>;

#[must_use]
pub fn compute_bookmarks_bar_menu_height(entry_count: usize, max_height_px: f32) -> f32 {
    let rows = entry_count.max(1);
    let ideal = menu_popup_height(rows, 0);
    ideal.min(max_height_px.max(menu_popup_height(1, 0)))
}

#[must_use]
pub fn measure_bookmarks_bar_menu_width(
    language: Language,
    entries: &[BookmarksBarMenuEntry],
    needs_scroll: bool,
    window: &Window,
) -> f32 {
    let strings = language.strings();
    let has_folders = entries.iter().any(BookmarksBarMenuEntry::is_folder);
    let rows: Vec<(&str, Option<&str>)> = if entries.is_empty() {
        vec![(strings.bookmarks_bar_empty_folder, None)]
    } else {
        entries.iter().map(|e| (e.title(), None)).collect()
    };
    let scroll_extra = if needs_scroll && !system_prefers_overlay_scrollbars() {
        FLUENT_SCROLLBAR_THICKNESS_PX
    } else {
        0.0
    };
    let row_pad_delta = 2.0 * (MENU_ITEM_HORIZONTAL_PADDING_PX - BOOKMARKS_BAR_MENU_ROW_H_PAD_PX);
    let measured = measure_menu_popup_width_with_submenus(
        &rows,
        !entries.is_empty(),
        has_folders,
        BOOKMARKS_BAR_MENU_MAX_WIDTH_PX - scroll_extra + row_pad_delta,
        window,
    ) - row_pad_delta;
    (measured + scroll_extra).clamp(
        BOOKMARKS_BAR_MENU_MIN_WIDTH_PX,
        BOOKMARKS_BAR_MENU_MAX_WIDTH_PX,
    )
}

pub struct BookmarksBarMenuProps {
    pub palette: UiPalette,
    pub language: Language,
    pub depth: usize,
    pub entries: Vec<BookmarksBarMenuEntry>,
    pub open_subfolder_id: Option<BookmarkId>,
    pub animations_enabled: bool,
    pub size_logical: (f32, f32),
    pub needs_scroll: bool,
}

type HoverListener = Box<dyn Fn(&bool, &mut Window, &mut App)>;
type ClickListener = Box<dyn Fn(&gpui::ClickEvent, &mut Window, &mut App)>;
type MouseDownListener = Box<dyn Fn(&gpui::MouseDownEvent, &mut Window, &mut App)>;
type MouseUpListener = Box<dyn Fn(&gpui::MouseUpEvent, &mut Window, &mut App)>;

struct EntryRowListeners {
    hover: HoverListener,
    left_click: Option<ClickListener>,
    mid_down: Option<MouseDownListener>,
    mid_up: Option<MouseUpListener>,
    right_down: MouseDownListener,
    right_up: MouseUpListener,
}

struct EntryMiddleListeners {
    down: Option<MouseDownListener>,
    up: Option<MouseUpListener>,
}

struct ContextMenuItemSpec<'a> {
    id: &'static str,
    label: &'static str,
    icon: IconGlyph,
    action: BookmarksBarContextAction,
    disabled: bool,
    hint: Option<&'a SharedString>,
}

pub struct BookmarksBarMenuView {
    focus_handle: FocusHandle,
    palette: UiPalette,
    language: Language,
    depth: usize,
    entries: Vec<BookmarksBarMenuEntry>,
    open_subfolder_id: Option<BookmarkId>,
    needs_scroll: bool,
    scroll_handle: ScrollHandle,
    smooth_scroll: SmoothScrollHandle,
    middle_pressed_idx: Option<usize>,
    right_pressed_idx: Option<usize>,
    motion: PopupWindowMotion,
    on_event: BookmarksBarMenuEventHandler,
    on_dismiss: PopupAppCallback,
}

impl BookmarksBarMenuView {
    pub fn new(
        props: BookmarksBarMenuProps,
        on_event: BookmarksBarMenuEventHandler,
        on_dismiss: PopupAppCallback,
        cx: &mut Context<Self>,
    ) -> Self {
        let (w, h) = props.size_logical;
        Self {
            focus_handle: cx.focus_handle(),
            palette: props.palette,
            language: props.language,
            depth: props.depth,
            entries: props.entries,
            open_subfolder_id: props.open_subfolder_id,
            needs_scroll: props.needs_scroll,
            scroll_handle: ScrollHandle::new(),
            smooth_scroll: new_smooth_scroll_handle(),
            middle_pressed_idx: None,
            right_pressed_idx: None,
            motion: PopupWindowMotion::new(
                props.animations_enabled,
                w,
                h,
                MENU_POPUP_SLIDE_OFFSET_PX,
            ),
            on_event,
            on_dismiss,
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

    pub fn begin_exit(&mut self, on_complete: PopupAppCallback, cx: &mut Context<Self>) -> bool {
        self.motion.begin_exit(on_complete, cx)
    }

    pub fn set_palette(&mut self, palette: &UiPalette, cx: &mut Context<Self>) {
        self.palette = *palette;
        cx.notify();
    }

    pub fn set_language(&mut self, language: Language, cx: &mut Context<Self>) {
        self.language = language;
        cx.notify();
    }

    pub fn set_open_subfolder(&mut self, folder_id: Option<BookmarkId>, cx: &mut Context<Self>) {
        if self.open_subfolder_id != folder_id {
            self.open_subfolder_id = folder_id;
            cx.notify();
        }
    }

    fn row_top_y_in_window(&self, row_idx: usize) -> f32 {
        let scroll_y = f32::from(self.scroll_handle.offset().y);
        MENU_POPUP_BORDER_PX
            + MENU_POPUP_PADDING_PX
            + vetra_core::num::usize_to_f32(row_idx) * MENU_ITEM_HEIGHT_PX
            + scroll_y
    }

    fn build_entry_middle_listeners(
        &self,
        row_idx: usize,
        url_opt: Option<String>,
        cx: &mut Context<Self>,
    ) -> EntryMiddleListeners {
        let on_event_mid = self.on_event.clone();
        let down = url_opt.is_some().then(|| {
            Box::new(
                cx.listener(move |this, _ev: &gpui::MouseDownEvent, _window, cx| {
                    this.middle_pressed_idx = Some(row_idx);
                    cx.stop_propagation();
                }),
            ) as MouseDownListener
        });
        let up = url_opt.map(|url| {
            Box::new(
                cx.listener(move |this, ev: &gpui::MouseUpEvent, _window, cx| {
                    if this.middle_pressed_idx.take() == Some(row_idx) {
                        let disposition = if ev.modifiers.shift {
                            LinkClickDisposition::Gesture(
                                vetra_core::LinkClickGesture::ShiftMiddleClick,
                            )
                        } else {
                            LinkClickDisposition::Gesture(vetra_core::LinkClickGesture::MiddleClick)
                        };
                        let cb = on_event_mid.clone();
                        let url = url.clone();
                        this.motion.dispatch_terminal(
                            move |cx| {
                                cb(BookmarksBarMenuEvent::OpenBookmark { url, disposition }, cx);
                            },
                            cx,
                        );
                        cx.stop_propagation();
                    }
                }),
            ) as MouseUpListener
        });
        EntryMiddleListeners { down, up }
    }

    fn build_entry_listeners(
        &self,
        row_idx: usize,
        entry_id: BookmarkId,
        is_folder: bool,
        url_opt: Option<String>,
        cx: &mut Context<Self>,
    ) -> EntryRowListeners {
        let depth = self.depth;
        let on_event_hover = self.on_event.clone();
        let on_event_click = self.on_event.clone();
        let on_event_right = self.on_event.clone();

        let hover = Box::new(cx.listener(move |this, hovered: &bool, _window, cx| {
            if !*hovered || !this.motion.can_accept_input() {
                return;
            }
            let ev = if is_folder {
                BookmarksBarMenuEvent::HoverFolder {
                    folder_id: entry_id,
                    row_top_y: this.row_top_y_in_window(row_idx),
                    depth,
                }
            } else {
                BookmarksBarMenuEvent::HoverNonFolder { depth }
            };
            let cb = on_event_hover.clone();
            this.motion.dispatch_live(move |cx| cb(ev, cx), cx);
        }));

        let left_click = url_opt.clone().map(|url| {
            Box::new(
                cx.listener(move |this, ev: &gpui::ClickEvent, _window, cx| {
                    let disposition = LinkClickDisposition::from_primary_click(ev);
                    let cb = on_event_click.clone();
                    let url = url.clone();
                    this.motion.dispatch_terminal(
                        move |cx| {
                            cb(BookmarksBarMenuEvent::OpenBookmark { url, disposition }, cx);
                        },
                        cx,
                    );
                }),
            ) as ClickListener
        });
        let middle = self.build_entry_middle_listeners(row_idx, url_opt, cx);
        let right_down = Box::new(cx.listener(
            move |this, _ev: &gpui::MouseDownEvent, _window, cx| {
                this.right_pressed_idx = Some(row_idx);
                cx.stop_propagation();
            },
        ));
        let right_up = Box::new(
            cx.listener(move |this, ev: &gpui::MouseUpEvent, _window, cx| {
                if this.right_pressed_idx.take() == Some(row_idx) {
                    let cb = on_event_right.clone();
                    let pos = ev.position;
                    this.motion.dispatch_live(
                        move |cx| {
                            cb(
                                BookmarksBarMenuEvent::RightClickItem {
                                    target_id: entry_id,
                                    is_folder,
                                    window_pos: pos,
                                    depth,
                                },
                                cx,
                            );
                        },
                        cx,
                    );
                    cx.stop_propagation();
                }
            }),
        );

        EntryRowListeners {
            hover,
            left_click,
            mid_down: middle.down,
            mid_up: middle.up,
            right_down,
            right_up,
        }
    }

    fn render_entry_leading(
        is_folder: bool,
        is_open_submenu: bool,
        favicon: Option<&Arc<RenderImage>>,
        icon_fg: gpui::Hsla,
    ) -> gpui::AnyElement {
        if is_folder {
            let glyph = if is_open_submenu {
                IconGlyph::FolderOpen
            } else {
                IconGlyph::Folder
            };
            VectorIcon::new(glyph)
                .size(13.5)
                .color(icon_fg)
                .into_any_element()
        } else if let Some(fav) = favicon {
            img(fav.clone())
                .w(px(14.0))
                .h(px(14.0))
                .rounded(px(2.0))
                .into_any_element()
        } else {
            VectorIcon::new(IconGlyph::Globe)
                .size(13.0)
                .color(icon_fg)
                .into_any_element()
        }
    }

    fn render_entry_row(
        &self,
        row_idx: usize,
        entry: &BookmarksBarMenuEntry,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = self.palette;
        let depth = self.depth;
        let entry_id = entry.id();
        let is_folder = entry.is_folder();
        let is_open_submenu = is_folder && self.open_subfolder_id == Some(entry_id);
        let row_elem_id = ElementId::Name(SharedString::from(format!(
            "bbar-menu-d{depth}-row-{}",
            entry_id.0
        )));
        let title: SharedString = entry.title().to_string().into();
        let (favicon, url_opt) = match entry {
            BookmarksBarMenuEntry::Bookmark { favicon, url, .. } => {
                (favicon.clone(), Some(url.clone()))
            }
            BookmarksBarMenuEntry::Folder { .. } => (None, None),
        };
        let listeners = self.build_entry_listeners(row_idx, entry_id, is_folder, url_opt, cx);

        InteractiveMotion::new(row_elem_id.clone(), move |frame| {
            let highlight = frame.hover.max(frame.active);
            let bg = lerp_optional_hsla(None, Some(p.popup_item_hover_bg), highlight)
                .map(|c| apply_press_tint(c, frame.press));
            let fg = lerp_hsla(p.text_primary, p.text_strong, highlight);
            let icon_fg = lerp_hsla(p.text_muted, p.text_strong, highlight);
            let leading =
                Self::render_entry_leading(is_folder, is_open_submenu, favicon.as_ref(), icon_fg);

            let mut row = div()
                .id(row_elem_id)
                .w_full()
                .h(px(MENU_ITEM_HEIGHT_PX))
                .px(px(BOOKMARKS_BAR_MENU_ROW_H_PAD_PX))
                .rounded(px(6.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .text_size(px(13.0))
                .line_height(px(18.0))
                .text_color(fg)
                .cursor_default()
                .on_hover(listeners.hover)
                .on_mouse_down(MouseButton::Right, listeners.right_down)
                .on_mouse_up(MouseButton::Right, listeners.right_up)
                .child(
                    div()
                        .w(px(14.0))
                        .h(px(14.0))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(leading),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(UiLabel::new(title)),
                );
            if let Some(bg_col) = bg {
                row = row.bg(bg_col);
            }
            if is_folder {
                row = row.child(
                    div()
                        .w(px(13.0))
                        .h(px(13.0))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(icon_fg)
                        .child(VectorIcon::new(IconGlyph::ChevronRight).size(13.0)),
                );
            }
            if let Some(click) = listeners.left_click {
                row = row.on_click(click);
            }
            if let Some(md) = listeners.mid_down {
                row = row.on_mouse_down(MouseButton::Middle, md);
            }
            if let Some(mu) = listeners.mid_up {
                row = row.on_mouse_up(MouseButton::Middle, mu);
            }
            #[cfg(test)]
            {
                let sel = format!("bbar-menu-d{depth}-row-{}", entry_id.0);
                row = row.debug_selector(move || sel.clone());
            }
            row
        })
        .active(is_open_submenu)
        .pressable(!is_folder)
    }
}

impl Render for BookmarksBarMenuView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        self.motion.step_motion(window, cx);
        let p = self.palette;
        let strings = self.language.strings();
        let closing = self.motion.is_closing();
        let opacity = self.motion.opacity();
        let on_dismiss = self.on_dismiss.clone();
        let overlay = system_prefers_overlay_scrollbars();

        let mut list = div()
            .id(ElementId::Name(SharedString::from(format!(
                "bbar-menu-scroll-{}",
                self.depth
            ))))
            .size_full()
            .when(self.needs_scroll, |el| {
                el.overflow_y_scroll().track_scroll(&self.scroll_handle)
            })
            .p(px(MENU_POPUP_PADDING_PX))
            .when(self.needs_scroll && !overlay, |el| {
                el.pr(px(FLUENT_SCROLLBAR_THICKNESS_PX + MENU_POPUP_PADDING_PX))
            })
            .flex()
            .flex_col();

        if self.entries.is_empty() {
            list = list.child(
                div()
                    .w_full()
                    .h(px(MENU_ITEM_HEIGHT_PX))
                    .px(px(BOOKMARKS_BAR_MENU_ROW_H_PAD_PX))
                    .flex()
                    .items_center()
                    .text_size(px(12.0))
                    .text_color(p.text_muted)
                    .child(UiLabel::new(strings.bookmarks_bar_empty_folder)),
            );
        } else {
            for (idx, entry) in self.entries.iter().enumerate() {
                list = list.child(self.render_entry_row(idx, entry, cx));
            }
        }

        div()
            .id(ElementId::Name(SharedString::from(format!(
                "bbar-menu-popup-{}",
                self.depth
            ))))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(move |_this, ev: &KeyDownEvent, _win, cx| {
                if !closing && ev.keystroke.key.eq_ignore_ascii_case("escape") {
                    on_dismiss(cx);
                    cx.stop_propagation();
                }
            }))
            .relative()
            .size_full()
            .rounded(px(8.0))
            .border_1()
            .border_color(p.popup_border)
            .bg(p.popup_bg)
            .opacity(opacity)
            .overflow_hidden()
            .child(list)
            .when(self.needs_scroll, |el| {
                el.child(
                    VerticalScrollbar::new(
                        ElementId::Name(SharedString::from(format!(
                            "bbar-menu-scrollbar-{}",
                            self.depth
                        ))),
                        self.scroll_handle.clone(),
                    )
                    .smooth_scroll(self.smooth_scroll.clone())
                    .palette(p)
                    .overlay(overlay),
                )
            })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BookmarksBarContextTarget {
    Bookmark {
        id: BookmarkId,
        url: String,
        parent_id: BookmarkId,
    },
    Folder {
        id: BookmarkId,
        parent_id: BookmarkId,
        direct_bookmark_count: usize,
    },
    Bar {
        folder_id: BookmarkId,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BookmarksBarContextAction {
    OpenNewTab(String),
    OpenBackgroundTab(String),
    OpenNewWindow(String),
    OpenAnonymousWindow(String),
    OpenAllInFolder(BookmarkId),
    EditBookmark(BookmarkId),
    CopyUrl(String),
    DeleteItem(BookmarkId),
    RenameFolder(BookmarkId),
    AddCurrentPage(BookmarkId),
    AddFolder(BookmarkId),
    OpenManager(BookmarkId),
    HideBookmarksBar,
    CustomizeToolbar,
}

pub type BookmarksBarContextActionHandler = Rc<dyn Fn(BookmarksBarContextAction, &mut App)>;

#[must_use]
pub fn compute_bookmarks_bar_context_menu_height(
    target: &BookmarksBarContextTarget,
    can_bookmark_active_tab: bool,
) -> f32 {
    let add_page_rows = usize::from(can_bookmark_active_tab);
    match target {
        BookmarksBarContextTarget::Bookmark { .. } => {
            // 4 open + div + 3 edit/copy/del + div + (add_page + add_folder + manager) + div + 2 bar/customize
            menu_popup_height(11 + add_page_rows, 3)
        }
        BookmarksBarContextTarget::Folder { .. } => {
            // 1 open all + div + 2 rename/delete + div + (add_page + add_folder + manager) + div + 2 bar/customize
            menu_popup_height(7 + add_page_rows, 3)
        }
        BookmarksBarContextTarget::Bar { .. } => {
            // (add_page + add_folder + manager) + div + 2 bar/customize
            menu_popup_height(4 + add_page_rows, 1)
        }
    }
}

#[must_use]
pub fn measure_bookmarks_bar_context_menu_width(
    language: Language,
    target: &BookmarksBarContextTarget,
    can_bookmark_active_tab: bool,
    customizing_toolbar: bool,
    hide_bar_hint: Option<&str>,
    window: &Window,
) -> f32 {
    let s = language.strings();
    let customize_label = if customizing_toolbar {
        s.menu_done_customizing
    } else {
        s.menu_customize_toolbar
    };
    let mut rows: Vec<(&str, Option<&str>)> = Vec::with_capacity(14);
    match target {
        BookmarksBarContextTarget::Bookmark { .. } => {
            rows.extend_from_slice(&[
                (s.bookmarks_bar_menu_open_new_tab, None),
                (s.bookmarks_bar_menu_open_bg_tab, None),
                (s.bookmarks_bar_menu_open_new_window, None),
                (s.bookmarks_bar_menu_open_anonymous, None),
                (s.bookmarks_bar_menu_edit, None),
                (s.bookmarks_bar_menu_copy_url, None),
                (s.bookmarks_bar_menu_delete, None),
            ]);
        }
        BookmarksBarContextTarget::Folder { .. } => {
            rows.extend_from_slice(&[
                (s.bookmarks_bar_menu_open_all, None),
                (s.bookmarks_bar_menu_rename, None),
                (s.bookmarks_bar_menu_delete_folder, None),
            ]);
        }
        BookmarksBarContextTarget::Bar { .. } => {}
    }
    if can_bookmark_active_tab {
        rows.push((s.bookmarks_bar_menu_add_page, None));
    }
    rows.push((s.bookmarks_bar_menu_add_folder, None));
    rows.push((s.bookmarks_bar_menu_open_manager, None));
    rows.push((s.bookmarks_bar_menu_hide_bar, hide_bar_hint));
    rows.push((customize_label, None));
    measure_menu_popup_width(&rows, true, MENU_POPUP_DEFAULT_MAX_WIDTH, window)
}

pub struct BookmarksBarContextMenuProps {
    pub palette: UiPalette,
    pub language: Language,
    pub target: BookmarksBarContextTarget,
    pub can_bookmark_active_tab: bool,
    pub customizing_toolbar: bool,
    pub hide_bar_hint: Option<SharedString>,
    pub animations_enabled: bool,
    pub size_logical: (f32, f32),
}

pub struct BookmarksBarContextMenuView {
    focus_handle: FocusHandle,
    palette: UiPalette,
    language: Language,
    target: BookmarksBarContextTarget,
    can_bookmark_active_tab: bool,
    customizing_toolbar: bool,
    hide_bar_hint: Option<SharedString>,
    motion: PopupWindowMotion,
    on_action: BookmarksBarContextActionHandler,
    on_dismiss: PopupAppCallback,
}

impl BookmarksBarContextMenuView {
    pub fn new(
        props: BookmarksBarContextMenuProps,
        on_action: BookmarksBarContextActionHandler,
        on_dismiss: PopupAppCallback,
        cx: &mut Context<Self>,
    ) -> Self {
        let (w, h) = props.size_logical;
        Self {
            focus_handle: cx.focus_handle(),
            palette: props.palette,
            language: props.language,
            target: props.target,
            can_bookmark_active_tab: props.can_bookmark_active_tab,
            customizing_toolbar: props.customizing_toolbar,
            hide_bar_hint: props.hide_bar_hint,
            motion: PopupWindowMotion::new(
                props.animations_enabled,
                w,
                h,
                MENU_POPUP_SLIDE_OFFSET_PX,
            ),
            on_action,
            on_dismiss,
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

    pub fn begin_exit(&mut self, on_complete: PopupAppCallback, cx: &mut Context<Self>) -> bool {
        self.motion.begin_exit(on_complete, cx)
    }

    pub fn set_palette(&mut self, palette: &UiPalette, cx: &mut Context<Self>) {
        self.palette = *palette;
        cx.notify();
    }

    pub fn set_language(&mut self, language: Language, cx: &mut Context<Self>) {
        self.language = language;
        cx.notify();
    }

    fn build_item(&self, spec: ContextMenuItemSpec<'_>, cx: &mut Context<Self>) -> MenuItem {
        let on_action = self.on_action.clone();
        let mut item = MenuItem::new(spec.id, spec.label)
            .palette(self.palette)
            .icon(spec.icon)
            .disabled(spec.disabled);
        if let Some(h) = spec.hint {
            item = item.hint(h.clone());
        }
        if !spec.disabled {
            let act = spec.action;
            item = item.on_click(cx.listener(move |this, _, _window, cx| {
                let cb = on_action.clone();
                let act = act.clone();
                this.motion.dispatch_terminal(move |cx| cb(act, cx), cx);
            }));
        }
        item
    }

    fn item_spec(
        id: &'static str,
        label: &'static str,
        icon: IconGlyph,
        action: BookmarksBarContextAction,
    ) -> ContextMenuItemSpec<'static> {
        ContextMenuItemSpec {
            id,
            label,
            icon,
            action,
            disabled: false,
            hint: None,
        }
    }

    fn append_bookmark_target_section(
        &self,
        shell: PopupShell,
        id: BookmarkId,
        url: &str,
        cx: &mut Context<Self>,
    ) -> PopupShell {
        let s = self.language.strings();
        shell
            .item(self.build_item(
                Self::item_spec(
                    "bbar-ctx-open-new-tab",
                    s.bookmarks_bar_menu_open_new_tab,
                    IconGlyph::ExternalLink,
                    BookmarksBarContextAction::OpenNewTab(url.to_string()),
                ),
                cx,
            ))
            .item(self.build_item(
                Self::item_spec(
                    "bbar-ctx-open-bg-tab",
                    s.bookmarks_bar_menu_open_bg_tab,
                    IconGlyph::Plus,
                    BookmarksBarContextAction::OpenBackgroundTab(url.to_string()),
                ),
                cx,
            ))
            .item(self.build_item(
                Self::item_spec(
                    "bbar-ctx-open-new-win",
                    s.bookmarks_bar_menu_open_new_window,
                    IconGlyph::AppWindow,
                    BookmarksBarContextAction::OpenNewWindow(url.to_string()),
                ),
                cx,
            ))
            .item(self.build_item(
                Self::item_spec(
                    "bbar-ctx-open-anon",
                    s.bookmarks_bar_menu_open_anonymous,
                    IconGlyph::HatGlasses,
                    BookmarksBarContextAction::OpenAnonymousWindow(url.to_string()),
                ),
                cx,
            ))
            .divider()
            .item(self.build_item(
                Self::item_spec(
                    "bbar-ctx-edit",
                    s.bookmarks_bar_menu_edit,
                    IconGlyph::Pencil,
                    BookmarksBarContextAction::EditBookmark(id),
                ),
                cx,
            ))
            .item(self.build_item(
                Self::item_spec(
                    "bbar-ctx-copy",
                    s.bookmarks_bar_menu_copy_url,
                    IconGlyph::Copy,
                    BookmarksBarContextAction::CopyUrl(url.to_string()),
                ),
                cx,
            ))
            .item(self.build_item(
                Self::item_spec(
                    "bbar-ctx-delete",
                    s.bookmarks_bar_menu_delete,
                    IconGlyph::Trash2,
                    BookmarksBarContextAction::DeleteItem(id),
                ),
                cx,
            ))
            .divider()
    }

    fn append_folder_target_section(
        &self,
        shell: PopupShell,
        id: BookmarkId,
        direct_bookmark_count: usize,
        cx: &mut Context<Self>,
    ) -> PopupShell {
        let s = self.language.strings();
        shell
            .item(self.build_item(
                ContextMenuItemSpec {
                    disabled: direct_bookmark_count == 0,
                    ..Self::item_spec(
                        "bbar-ctx-open-all",
                        s.bookmarks_bar_menu_open_all,
                        IconGlyph::ExternalLink,
                        BookmarksBarContextAction::OpenAllInFolder(id),
                    )
                },
                cx,
            ))
            .divider()
            .item(self.build_item(
                Self::item_spec(
                    "bbar-ctx-rename",
                    s.bookmarks_bar_menu_rename,
                    IconGlyph::Pencil,
                    BookmarksBarContextAction::RenameFolder(id),
                ),
                cx,
            ))
            .item(self.build_item(
                Self::item_spec(
                    "bbar-ctx-delete-folder",
                    s.bookmarks_bar_menu_delete_folder,
                    IconGlyph::Trash2,
                    BookmarksBarContextAction::DeleteItem(id),
                ),
                cx,
            ))
            .divider()
    }

    fn append_target_section(
        &self,
        shell: PopupShell,
        cx: &mut Context<Self>,
    ) -> (PopupShell, BookmarkId) {
        match &self.target {
            BookmarksBarContextTarget::Bookmark { id, url, parent_id } => (
                self.append_bookmark_target_section(shell, *id, url, cx),
                *parent_id,
            ),
            BookmarksBarContextTarget::Folder {
                id,
                direct_bookmark_count,
                ..
            } => (
                self.append_folder_target_section(shell, *id, *direct_bookmark_count, cx),
                *id,
            ),
            BookmarksBarContextTarget::Bar { folder_id } => (shell, *folder_id),
        }
    }

    fn append_bar_management_section(
        &self,
        mut shell: PopupShell,
        target_folder: BookmarkId,
        cx: &mut Context<Self>,
    ) -> PopupShell {
        let s = self.language.strings();
        if self.can_bookmark_active_tab {
            shell = shell.item(self.build_item(
                Self::item_spec(
                    "bbar-ctx-add-page",
                    s.bookmarks_bar_menu_add_page,
                    IconGlyph::Bookmark,
                    BookmarksBarContextAction::AddCurrentPage(target_folder),
                ),
                cx,
            ));
        }
        shell
            .item(self.build_item(
                Self::item_spec(
                    "bbar-ctx-add-folder",
                    s.bookmarks_bar_menu_add_folder,
                    IconGlyph::FolderPlus,
                    BookmarksBarContextAction::AddFolder(target_folder),
                ),
                cx,
            ))
            .item(self.build_item(
                Self::item_spec(
                    "bbar-ctx-open-manager",
                    s.bookmarks_bar_menu_open_manager,
                    IconGlyph::FolderOpen,
                    BookmarksBarContextAction::OpenManager(target_folder),
                ),
                cx,
            ))
            .divider()
            .item(self.build_item(
                ContextMenuItemSpec {
                    hint: self.hide_bar_hint.as_ref(),
                    ..Self::item_spec(
                        "bbar-ctx-hide-bar",
                        s.bookmarks_bar_menu_hide_bar,
                        IconGlyph::PanelTop,
                        BookmarksBarContextAction::HideBookmarksBar,
                    )
                },
                cx,
            ))
            .item(self.build_item(
                Self::item_spec(
                    "bbar-ctx-customize",
                    if self.customizing_toolbar {
                        s.menu_done_customizing
                    } else {
                        s.menu_customize_toolbar
                    },
                    if self.customizing_toolbar {
                        IconGlyph::Check
                    } else {
                        IconGlyph::SlidersHorizontal
                    },
                    BookmarksBarContextAction::CustomizeToolbar,
                ),
                cx,
            ))
    }
}

impl Render for BookmarksBarContextMenuView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        self.motion.step_motion(window, cx);
        let p = self.palette;
        let closing = self.motion.is_closing();
        let opacity = self.motion.opacity();
        let on_dismiss = self.on_dismiss.clone();

        let shell = PopupShell::new(self.focus_handle.clone())
            .palette(p)
            .animate(false)
            .closing(closing)
            .close_on_escape(false)
            .on_key_down(move |ev: &KeyDownEvent, _win, cx| {
                if !closing && ev.keystroke.key.eq_ignore_ascii_case("escape") {
                    on_dismiss(cx);
                    cx.stop_propagation();
                }
            });

        let (shell, target_folder) = self.append_target_section(shell, cx);
        let shell = self.append_bar_management_section(shell, target_folder, cx);
        div().size_full().opacity(opacity).child(shell)
    }
}
