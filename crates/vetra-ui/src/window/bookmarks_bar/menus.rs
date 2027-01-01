use super::{
    BOOKMARKS_BAR_ICON_SIZE_PX, BOOKMARKS_BAR_PILL_PAD_X_PX, BookmarksBarMenuAttach,
    BookmarksBarMenuSlot, BookmarksBarRootAnchor, ClosingBookmarksBarMenuSlot,
    compute_bookmarks_bar_root_menu_local_origin,
};
use crate::dialogs::{
    BOOKMARKS_BAR_MENU_MAX_HEIGHT_PX, BookmarksBarMenuEntry, BookmarksBarMenuEvent,
    BookmarksBarMenuProps, BookmarksBarMenuView, clamp_submenu_origin,
    compute_bookmarks_bar_menu_height, measure_bookmarks_bar_menu_width,
};
use crate::widgets::menu_popup_height;
use crate::window::menus::{ScreenAreaPx, initial_popup_slide_y};
use crate::window::{
    App, Bounds, Context, DEFAULT_EXPANDED_CHROME_BOTTOM_Y, Instant, PanelEdge, Pixels, Rc,
    VetraWindow, Window, WindowHandle, bounds, clamp_context_menu_origin,
    client_point_to_screen_px, configure_frameless_popup_menu_hwnd_hidden, is_background_test_mode,
    make_popup_hwnd_clickthrough, point, popup_overlay_window_options, px, raw_window_hwnd_usize,
    remove_gpui_window_cleanly, remove_gpui_window_handle_cleanly, show_noactivate_popup_hwnd,
    size, style_border_widths, warn, was_menu_recently_closed,
};
use gpui::AppContext;
use vetra_core::{BookmarkId, BookmarkNode, BookmarksBarDisplayMode, ToolbarItem};

impl VetraWindow {
    pub(in crate::window) fn is_bookmarks_bar_menu_open(&self, cx: &App) -> bool {
        self.bookmarks_bar
            .menu_stack
            .iter()
            .any(|slot| Self::is_popup_window_open(slot.opening, slot.window, cx))
    }

    pub(in crate::window) fn close_bookmarks_bar_menus_from_depth(
        &mut self,
        min_depth: usize,
        immediate: bool,
        cx: &mut Context<Self>,
    ) {
        if min_depth == 0 {
            self.bookmarks_bar.active_root_anchor = None;
        } else if let Some(parent) = self.bookmarks_bar.menu_stack.get_mut(min_depth - 1) {
            parent.open_subfolder_id = None;
            if let Some(win_handle) = parent.window {
                let _ = win_handle.update(cx, |view, _win, cx| {
                    view.set_open_subfolder(None, cx);
                });
            }
        }
        let mut to_close = Vec::new();
        while self
            .bookmarks_bar
            .menu_stack
            .last()
            .is_some_and(|s| s.depth >= min_depth)
        {
            if let Some(slot) = self.bookmarks_bar.menu_stack.pop() {
                to_close.push(slot);
            }
        }
        for slot in to_close {
            if slot.hwnd != 0 {
                self.close_confirm
                    .active_popup_hwnds
                    .retain(|&h| h != slot.hwnd);
            }
            let Some(handle) = slot.window else {
                continue;
            };
            if immediate || !self.settings.animations {
                remove_gpui_window_handle_cleanly(handle, cx);
                continue;
            }
            make_popup_hwnd_clickthrough(slot.hwnd);
            self.bookmarks_bar
                .closing_menus
                .push(ClosingBookmarksBarMenuSlot {
                    window: handle,
                    hwnd: slot.hwnd,
                });
            let weak_this = cx.entity().downgrade();
            let on_done: Rc<dyn Fn(&mut App)> = Rc::new(move |app: &mut App| {
                let weak = weak_this.clone();
                app.spawn(async move |cx| {
                    let _ = weak.update(cx, |view, cx| {
                        view.bookmarks_bar
                            .closing_menus
                            .retain(|c| c.window != handle);
                        remove_gpui_window_handle_cleanly(handle, cx);
                    });
                })
                .detach();
            });
            let started = handle
                .update(cx, |view, win, cx| {
                    let s = view.begin_exit(on_done, cx);
                    win.refresh();
                    s
                })
                .unwrap_or(false);
            if !started {
                self.bookmarks_bar
                    .closing_menus
                    .retain(|c| c.window != handle);
                remove_gpui_window_handle_cleanly(handle, cx);
            }
        }
        if immediate {
            let drained = std::mem::take(&mut self.bookmarks_bar.closing_menus);
            for closing in drained {
                if closing.hwnd != 0 {
                    self.close_confirm
                        .active_popup_hwnds
                        .retain(|&h| h != closing.hwnd);
                }
                remove_gpui_window_handle_cleanly(closing.window, cx);
            }
        }
    }

    pub(in crate::window) fn close_all_bookmarks_bar_menus(
        &mut self,
        immediate: bool,
        cx: &mut Context<Self>,
    ) {
        self.close_bookmarks_bar_menus_from_depth(0, immediate, cx);
    }

    fn build_bookmarks_bar_menu_entries(
        &self,
        nodes: &[BookmarkNode],
        cx: &mut Context<Self>,
    ) -> Vec<BookmarksBarMenuEntry> {
        nodes
            .iter()
            .map(|node| {
                if node.is_folder() {
                    BookmarksBarMenuEntry::Folder {
                        id: node.id,
                        title: node.title.clone(),
                    }
                } else {
                    let url = node.url().unwrap_or_default().to_string();
                    let favicon = self.resolve_cached_favicon_image(&url, cx);
                    BookmarksBarMenuEntry::Bookmark {
                        id: node.id,
                        title: node.title.clone(),
                        url,
                        favicon,
                    }
                }
            })
            .collect()
    }

    fn build_bookmarks_bar_menu_handler(
        &self,
        window: &Window,
        _cx: &Context<Self>,
    ) -> crate::dialogs::BookmarksBarMenuEventHandler {
        let main_handle = self.resolve_main_window_handle(window);
        Rc::new(move |event: BookmarksBarMenuEvent, app: &mut App| {
            let Some(h) = main_handle else {
                return;
            };
            app.spawn(async move |cx| {
                let _ = h.update(cx, |this, main_win, cx| {
                    this.handle_bookmarks_bar_menu_event(event, main_win, cx);
                });
            })
            .detach();
        })
    }

    fn handle_bookmarks_bar_menu_event(
        &mut self,
        event: BookmarksBarMenuEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            BookmarksBarMenuEvent::OpenBookmark { url, disposition } => {
                self.close_all_bookmarks_bar_menus(false, cx);
                self.open_bookmark_url_with_disposition(&url, disposition, window, cx);
            }
            BookmarksBarMenuEvent::HoverFolder {
                folder_id,
                row_top_y,
                depth,
            } => {
                let already_open = self
                    .bookmarks_bar
                    .menu_stack
                    .get(depth)
                    .is_some_and(|s| s.open_subfolder_id == Some(folder_id));
                if !already_open {
                    self.open_bookmarks_bar_submenu(depth, folder_id, row_top_y, window, cx);
                }
            }
            BookmarksBarMenuEvent::HoverNonFolder { depth } => {
                if self.bookmarks_bar.menu_stack.len() > depth + 1 {
                    self.close_bookmarks_bar_menus_from_depth(depth + 1, false, cx);
                }
            }
            BookmarksBarMenuEvent::RightClickItem {
                target_id,
                is_folder,
                window_pos,
                depth,
            } => {
                let screen_pos_opt = self
                    .bookmarks_bar
                    .menu_stack
                    .get(depth)
                    .and_then(|s| s.rect_px)
                    .map(|(left_px, top_px, _, _, sf)| {
                        let gx = left_px
                            + vetra_core::num::f32_to_i32((f32::from(window_pos.x) * sf).round());
                        let gy = top_px
                            + vetra_core::num::f32_to_i32((f32::from(window_pos.y) * sf).round());
                        (gx, gy)
                    });
                let target = self.resolve_bookmarks_bar_context_target(target_id, is_folder);
                if let Some(target) = target {
                    self.open_bookmarks_bar_context_menu_at(
                        target,
                        window_pos,
                        screen_pos_opt,
                        window,
                        cx,
                    );
                }
            }
        }
    }

    pub(in crate::window) fn toggle_bookmarks_bar_folder_menu(
        &mut self,
        folder_id: BookmarkId,
        anchor_bounds: Option<Bounds<Pixels>>,
        from_hover: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let anchor = BookmarksBarRootAnchor::Folder(folder_id);
        if from_hover {
            if self.bookmarks_bar.active_root_anchor.is_none()
                || self.bookmarks_bar.active_root_anchor == Some(anchor)
            {
                return;
            }
        } else {
            if self.bookmarks_bar.active_root_anchor == Some(anchor)
                && self.is_bookmarks_bar_menu_open(cx)
            {
                self.bookmarks_bar.root_menu_closed_at = Some((anchor, Instant::now()));
                self.close_all_bookmarks_bar_menus(false, cx);
                cx.notify();
                return;
            }
            if let Some((prev_anchor, closed_at)) = self.bookmarks_bar.root_menu_closed_at
                && prev_anchor == anchor
                && was_menu_recently_closed(Some(closed_at), Instant::now())
            {
                self.bookmarks_bar.root_menu_closed_at = None;
                return;
            }
        }
        let nodes = {
            let guard = self
                .shared_bookmarks
                .lock()
                .expect("shared_bookmarks mutex poisoned");
            guard
                .store
                .children_of(folder_id)
                .into_iter()
                .cloned()
                .collect::<Vec<_>>()
        };
        let resolved_anchor = anchor_bounds.or_else(|| {
            self.bookmarks_bar
                .item_bounds
                .borrow()
                .get(&folder_id)
                .copied()
        });
        self.open_bookmarks_bar_root_menu(anchor, &nodes, resolved_anchor, window, cx);
    }

    pub(in crate::window) fn toggle_bookmarks_bar_overflow_menu(
        &mut self,
        overflow_nodes: &[BookmarkNode],
        from_hover: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let anchor = BookmarksBarRootAnchor::Overflow;
        if from_hover {
            if self.bookmarks_bar.active_root_anchor.is_none()
                || self.bookmarks_bar.active_root_anchor == Some(anchor)
            {
                return;
            }
        } else {
            if self.bookmarks_bar.active_root_anchor == Some(anchor)
                && self.is_bookmarks_bar_menu_open(cx)
            {
                self.bookmarks_bar.root_menu_closed_at = Some((anchor, Instant::now()));
                self.close_all_bookmarks_bar_menus(false, cx);
                cx.notify();
                return;
            }
            if let Some((prev_anchor, closed_at)) = self.bookmarks_bar.root_menu_closed_at
                && prev_anchor == anchor
                && was_menu_recently_closed(Some(closed_at), Instant::now())
            {
                self.bookmarks_bar.root_menu_closed_at = None;
                return;
            }
        }
        let resolved_anchor = *self.bookmarks_bar.overflow_btn_bounds.borrow();
        self.open_bookmarks_bar_root_menu(anchor, overflow_nodes, resolved_anchor, window, cx);
    }

    fn open_bookmarks_bar_root_menu(
        &mut self,
        anchor: BookmarksBarRootAnchor,
        nodes: &[BookmarkNode],
        anchor_bounds: Option<Bounds<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.bookmarks_bar.root_menu_closed_at = None;
        self.close_all_popup_menus_inner(false, cx);

        let entries = self.build_bookmarks_bar_menu_entries(nodes, cx);
        let parent_bounds = window.bounds();
        let area_bounds = window.display(cx).map_or(parent_bounds, |d| d.bounds());
        let parent_scale = window.scale_factor();
        let parent_hwnd_raw = raw_window_hwnd_usize(window);
        let max_h = (f32::from(area_bounds.size.height) - 48.0)
            .clamp(160.0, BOOKMARKS_BAR_MENU_MAX_HEIGHT_PX);
        let ideal_h = menu_popup_height(entries.len().max(1), 0);
        let needs_scroll = ideal_h > max_h + 0.5;
        let popup_h = compute_bookmarks_bar_menu_height(entries.len(), max_h);
        let popup_w = measure_bookmarks_bar_menu_width(
            self.settings.language,
            &entries,
            needs_scroll,
            window,
        );

        let bar_edge = self
            .settings
            .panels
            .iter()
            .find(|p| p.items.contains(&ToolbarItem::BookmarksBar))
            .map_or(PanelEdge::Top, |p| p.edge);
        let (local_x, local_y) = if let Some(b) = anchor_bounds {
            let pill_icon_offset_x =
                if self.settings.bookmarks_bar_display == BookmarksBarDisplayMode::IconOnly {
                    (f32::from(b.size.width) - BOOKMARKS_BAR_ICON_SIZE_PX).max(0.0) * 0.5
                } else {
                    let style = self.resolve_chrome_interactive(None, &["bookmark-item"]);
                    let (_, _, _, border_left) = style_border_widths(&style.base);
                    border_left + BOOKMARKS_BAR_PILL_PAD_X_PX
                };
            compute_bookmarks_bar_root_menu_local_origin(
                bar_edge,
                anchor,
                b,
                popup_w,
                popup_h,
                pill_icon_offset_x,
            )
        } else {
            (12.0, DEFAULT_EXPANDED_CHROME_BOTTOM_Y)
        };

        let popup_x = f32::from(parent_bounds.origin.x) + local_x;
        let popup_y = f32::from(parent_bounds.origin.y) + local_y;
        let (clamped_x, clamped_y) = clamp_context_menu_origin(
            popup_x,
            popup_y,
            popup_w,
            popup_h,
            f32::from(area_bounds.origin.x),
            f32::from(area_bounds.origin.y),
            f32::from(area_bounds.size.width),
            f32::from(area_bounds.size.height),
        );
        let popup_bounds = bounds(
            point(px(clamped_x), px(clamped_y)),
            size(px(popup_w), px(popup_h)),
        );
        let anchor_screen_px =
            client_point_to_screen_px(parent_hwnd_raw, local_x, local_y, parent_scale);

        self.bookmarks_bar.active_root_anchor = Some(anchor);
        self.spawn_bookmarks_bar_menu_at_depth(
            0,
            entries,
            needs_scroll,
            popup_bounds,
            BookmarksBarMenuAttach {
                depth: 0,
                open_gen: 0,
                popup_w,
                popup_h,
                fallback_x: clamped_x,
                fallback_y: clamped_y,
                anchor_screen_px,
                submenu_parent_rect: None,
                submenu_row_top_y: 0.0,
                area_px: ScreenAreaPx::from_bounds(area_bounds, parent_scale),
                animations_enabled: self.settings.animations,
                bg_test: is_background_test_mode(),
            },
            window,
            cx,
        );
    }

    fn open_bookmarks_bar_submenu(
        &mut self,
        parent_depth: usize,
        folder_id: BookmarkId,
        row_top_y: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((parent_rect, area_px)) = self
            .bookmarks_bar
            .menu_stack
            .get(parent_depth)
            .and_then(|s| Some((s.rect_px?, s.area_px?)))
        else {
            return;
        };
        let child_depth = parent_depth + 1;
        self.close_bookmarks_bar_menus_from_depth(child_depth, false, cx);

        if let Some(parent_slot) = self.bookmarks_bar.menu_stack.get_mut(parent_depth) {
            parent_slot.open_subfolder_id = Some(folder_id);
            if let Some(win_handle) = parent_slot.window {
                let _ = win_handle.update(cx, |view, _win, cx| {
                    view.set_open_subfolder(Some(folder_id), cx);
                });
            }
        }

        let nodes = {
            let guard = self
                .shared_bookmarks
                .lock()
                .expect("shared_bookmarks mutex poisoned");
            guard
                .store
                .children_of(folder_id)
                .into_iter()
                .cloned()
                .collect::<Vec<_>>()
        };
        let entries = self.build_bookmarks_bar_menu_entries(&nodes, cx);
        let sf = parent_rect.4.max(0.5);
        let area_h_logical = vetra_core::num::i32_to_f32(area_px.bottom - area_px.top) / sf;
        let max_h = (area_h_logical - 48.0).clamp(160.0, BOOKMARKS_BAR_MENU_MAX_HEIGHT_PX);
        let ideal_h = menu_popup_height(entries.len().max(1), 0);
        let needs_scroll = ideal_h > max_h + 0.5;
        let popup_h = compute_bookmarks_bar_menu_height(entries.len(), max_h);
        let popup_w = measure_bookmarks_bar_menu_width(
            self.settings.language,
            &entries,
            needs_scroll,
            window,
        );

        let parent_bounds = window.bounds();
        let placeholder_bounds = bounds(
            point(
                parent_bounds.origin.x + px(12.0),
                parent_bounds.origin.y + px(12.0),
            ),
            size(px(popup_w), px(popup_h)),
        );
        let _ = folder_id;
        self.spawn_bookmarks_bar_menu_at_depth(
            child_depth,
            entries,
            needs_scroll,
            placeholder_bounds,
            BookmarksBarMenuAttach {
                depth: child_depth,
                open_gen: 0,
                popup_w,
                popup_h,
                fallback_x: f32::from(parent_bounds.origin.x) + 12.0,
                fallback_y: f32::from(parent_bounds.origin.y) + 12.0,
                anchor_screen_px: None,
                submenu_parent_rect: Some(parent_rect),
                submenu_row_top_y: row_top_y,
                area_px,
                animations_enabled: self.settings.animations,
                bg_test: is_background_test_mode(),
            },
            window,
            cx,
        );
    }

    pub(super) fn compute_bookmarks_bar_menu_target_origin(
        attach: &BookmarksBarMenuAttach,
        w_px: i32,
        h_px: i32,
        sf: f32,
    ) -> (i32, i32) {
        if let Some((pl, pt, pw, _ph, psf)) = attach.submenu_parent_rect {
            let (fx, fy, _opened_left) = clamp_submenu_origin(
                vetra_core::num::i32_to_f32(pl),
                vetra_core::num::i32_to_f32(pl + pw),
                vetra_core::num::i32_to_f32(pt) + attach.submenu_row_top_y * psf,
                vetra_core::num::i32_to_f32(w_px),
                vetra_core::num::i32_to_f32(h_px),
                vetra_core::num::i32_to_f32(attach.area_px.left),
                vetra_core::num::i32_to_f32(attach.area_px.top),
                vetra_core::num::i32_to_f32(attach.area_px.right),
                vetra_core::num::i32_to_f32(attach.area_px.bottom),
            );
            return (
                vetra_core::num::f32_to_i32(fx.round()),
                vetra_core::num::f32_to_i32(fy.round()),
            );
        }
        let (raw_x, raw_y) = attach.anchor_screen_px.unwrap_or_else(|| {
            (
                vetra_core::num::f32_to_i32((attach.fallback_x * sf).round()),
                vetra_core::num::f32_to_i32((attach.fallback_y * sf).round()),
            )
        });
        let max_x =
            attach.area_px.left + ((attach.area_px.right - attach.area_px.left) - w_px).max(0);
        let max_y =
            attach.area_px.top + ((attach.area_px.bottom - attach.area_px.top) - h_px).max(0);
        (
            raw_x.clamp(attach.area_px.left, max_x),
            raw_y.clamp(attach.area_px.top, max_y),
        )
    }

    fn attach_bookmarks_bar_menu_window(
        open_task: gpui::Task<gpui::Result<WindowHandle<BookmarksBarMenuView>>>,
        attach: BookmarksBarMenuAttach,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor().max(0.5))
                    })
                    .unwrap_or((0, 1.0));
                let w_px = vetra_core::num::f32_to_i32((attach.popup_w * sf).round().max(1.0));
                let h_px = vetra_core::num::f32_to_i32((attach.popup_h * sf).round().max(1.0));
                let (target_left_px, target_top_px) =
                    Self::compute_bookmarks_bar_menu_target_origin(&attach, w_px, h_px, sf);

                let mut should_close = false;
                let _ = this.update(cx, |view, cx| {
                    let Some(slot) = view
                        .bookmarks_bar
                        .menu_stack
                        .iter_mut()
                        .find(|s| s.depth == attach.depth && s.open_gen == attach.open_gen)
                    else {
                        should_close = true;
                        return;
                    };
                    slot.opening = false;
                    slot.window = Some(handle);
                    slot.hwnd = popup_hwnd;
                    slot.rect_px = Some((target_left_px, target_top_px, w_px, h_px, sf));
                    if popup_hwnd != 0 {
                        view.spawn_popup_dismiss_watcher(popup_hwnd, cx);
                    }
                    cx.notify();
                });
                if should_close {
                    let _ = handle.update(cx, |_, win, _| {
                        remove_gpui_window_cleanly(win);
                    });
                    return;
                }
                let initial_ty = if attach.submenu_parent_rect.is_some() {
                    target_top_px
                } else {
                    initial_popup_slide_y(target_top_px, sf, attach.animations_enabled)
                };
                configure_frameless_popup_menu_hwnd_hidden(
                    popup_hwnd,
                    target_left_px,
                    initial_ty,
                    attach.popup_w,
                    attach.popup_h,
                    sf,
                    attach.bg_test,
                );
                let _ = handle.update(cx, |view, win, cx| {
                    view.begin_enter(popup_hwnd, target_left_px, target_top_px, sf, cx);
                    win.refresh();
                });
                show_noactivate_popup_hwnd(popup_hwnd, true, attach.bg_test);
            }
            Err(err) => {
                warn!(%err, "Failed to open bookmarks bar menu");
                let _ = this.update(cx, |view, cx| {
                    view.bookmarks_bar
                        .menu_stack
                        .retain(|s| !(s.depth == attach.depth && s.open_gen == attach.open_gen));
                    if view.bookmarks_bar.menu_stack.is_empty() {
                        view.bookmarks_bar.active_root_anchor = None;
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "forwards precomputed geometry and entries to async popup menu spawner"
    )]
    fn spawn_bookmarks_bar_menu_at_depth(
        &mut self,
        depth: usize,
        entries: Vec<BookmarksBarMenuEntry>,
        needs_scroll: bool,
        popup_bounds: Bounds<Pixels>,
        mut attach: BookmarksBarMenuAttach,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.bookmarks_bar.next_menu_gen = self.bookmarks_bar.next_menu_gen.wrapping_add(1);
        let open_gen = self.bookmarks_bar.next_menu_gen;
        attach.open_gen = open_gen;
        self.bookmarks_bar.menu_stack.push(BookmarksBarMenuSlot {
            depth,
            opening: true,
            open_gen,
            window: None,
            hwnd: 0,
            rect_px: None,
            area_px: Some(attach.area_px),
            open_subfolder_id: None,
        });
        self.bump_animation_pacing();
        cx.notify();

        let palette = self.ui_palette();
        let language = self.settings.language;
        let animations_enabled = self.settings.animations;
        let on_event = self.build_bookmarks_bar_menu_handler(window, cx);
        let weak_dismiss = cx.entity().downgrade();
        let on_dismiss: Rc<dyn Fn(&mut App)> = Rc::new(move |app: &mut App| {
            let weak = weak_dismiss.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.close_all_bookmarks_bar_menus(false, cx);
                    cx.notify();
                });
            })
            .detach();
        });
        let size_logical = (attach.popup_w, attach.popup_h);
        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-bbar-menu", false, None),
            move |_win, cx| {
                cx.new(|cx| {
                    BookmarksBarMenuView::new(
                        BookmarksBarMenuProps {
                            palette,
                            language,
                            depth,
                            entries,
                            open_subfolder_id: None,
                            animations_enabled,
                            size_logical,
                            needs_scroll,
                        },
                        on_event,
                        on_dismiss,
                        cx,
                    )
                })
            },
        );
        Self::attach_bookmarks_bar_menu_window(open_task, attach, cx);
    }
}
