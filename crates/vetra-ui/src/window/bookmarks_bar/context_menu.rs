use super::BookmarksBarMenuAttach;
use crate::dialogs::{
    BookmarkPopupOpenProps, BookmarksBarContextAction, BookmarksBarContextMenuProps,
    BookmarksBarContextMenuView, BookmarksBarContextTarget,
    compute_bookmarks_bar_context_menu_height, measure_bookmarks_bar_context_menu_width,
};
use crate::window::menus::{ScreenAreaPx, initial_popup_slide_y};
use crate::window::{
    App, Bounds, Context, PanelEdge, Pixels, Point, Rc, SharedString, ShortcutAction, VetraWindow,
    Window, WindowHandle, advance_popup_close_slots, bounds, clamp_context_menu_origin,
    client_point_to_screen_px, configure_frameless_popup_menu_hwnd_hidden, is_background_test_mode,
    normalize_url, point, popup_overlay_window_options, px, raw_window_hwnd_usize,
    remove_gpui_window_cleanly, show_noactivate_popup_hwnd, size, warn,
};
use gpui::AppContext;
use vetra_core::{BookmarkId, InternalPage, ToolbarItem};

struct BookmarksBarContextMenuCallbacks {
    action: crate::dialogs::BookmarksBarContextActionHandler,
    dismiss: Rc<dyn Fn(&mut App)>,
}

impl VetraWindow {
    pub(in crate::window) fn is_bookmarks_bar_context_menu_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(
            self.bookmarks_bar.context_menu.opening,
            self.bookmarks_bar.context_menu.window,
            cx,
        )
    }

    pub(in crate::window) fn close_bookmarks_bar_context_menu(
        &mut self,
        immediate: bool,
        cx: &mut Context<Self>,
    ) {
        self.bookmarks_bar.context_menu.open_gen =
            self.bookmarks_bar.context_menu.open_gen.wrapping_add(1);
        self.bookmarks_bar.context_menu.opening = false;
        let disposition = advance_popup_close_slots(
            &mut self.bookmarks_bar.context_menu.window,
            &mut self.bookmarks_bar.context_menu.hwnd,
            &mut self.bookmarks_bar.context_menu.closing_window,
            &mut self.bookmarks_bar.context_menu.closing_hwnd,
            &mut self.close_confirm.active_popup_hwnds,
            immediate,
            self.settings.animations,
        );
        self.finish_popup_close_disposition(
            disposition,
            None,
            false,
            |view, closing| {
                if view.bookmarks_bar.context_menu.closing_window == Some(closing) {
                    view.bookmarks_bar.context_menu.closing_window = None;
                    let ch = view.bookmarks_bar.context_menu.closing_hwnd;
                    view.bookmarks_bar.context_menu.closing_hwnd = 0;
                    if ch != 0 {
                        view.close_confirm.active_popup_hwnds.retain(|&h| h != ch);
                    }
                }
            },
            |view, win, on_done, cx| {
                let started = view.begin_exit(on_done, cx);
                win.refresh();
                started
            },
            cx,
        );
    }

    pub(in crate::window) fn resolve_bookmarks_bar_context_target(
        &self,
        id: BookmarkId,
        is_folder: bool,
    ) -> Option<BookmarksBarContextTarget> {
        let guard = self
            .shared_bookmarks
            .lock()
            .expect("shared_bookmarks mutex poisoned");
        let node = guard.store.get(id)?;
        if is_folder || node.is_folder() {
            let direct_bookmark_count = guard.store.direct_bookmark_urls(id).len();
            Some(BookmarksBarContextTarget::Folder {
                id,
                parent_id: node.parent_id,
                direct_bookmark_count,
            })
        } else {
            Some(BookmarksBarContextTarget::Bookmark {
                id,
                url: node.url().unwrap_or_default().to_string(),
                parent_id: node.parent_id,
            })
        }
    }

    pub(in crate::window) fn open_bookmarks_bar_context_menu(
        &mut self,
        target: BookmarksBarContextTarget,
        click_pos: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_bookmarks_bar_context_menu_at(target, click_pos, None, window, cx);
    }

    fn build_bookmarks_bar_context_menu_callbacks(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> BookmarksBarContextMenuCallbacks {
        let main_handle = self.resolve_main_window_handle(window);
        let action: crate::dialogs::BookmarksBarContextActionHandler =
            Rc::new(move |action: BookmarksBarContextAction, app: &mut App| {
                let Some(h) = main_handle else {
                    return;
                };
                app.spawn(async move |cx| {
                    let _ = h.update(cx, |this, main_win, cx| {
                        this.handle_bookmarks_bar_context_action(action, main_win, cx);
                    });
                })
                .detach();
            });
        let weak_dismiss = cx.entity().downgrade();
        let dismiss: Rc<dyn Fn(&mut App)> = Rc::new(move |app: &mut App| {
            let weak = weak_dismiss.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.close_bookmarks_bar_context_menu(false, cx);
                    cx.notify();
                });
            })
            .detach();
        });
        BookmarksBarContextMenuCallbacks { action, dismiss }
    }

    fn attach_bookmarks_bar_context_menu_window(
        open_task: gpui::Task<gpui::Result<WindowHandle<BookmarksBarContextMenuView>>>,
        attach: BookmarksBarMenuAttach,
        parent_scale: f32,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor().max(0.5))
                    })
                    .unwrap_or((0, parent_scale));
                let mut should_close = false;
                let _ = this.update(cx, |view, cx| {
                    if view.bookmarks_bar.context_menu.open_gen != attach.open_gen {
                        view.bookmarks_bar.context_menu.opening = false;
                        should_close = true;
                        return;
                    }
                    view.bookmarks_bar.context_menu.opening = false;
                    view.bookmarks_bar.context_menu.window = Some(handle);
                    view.bookmarks_bar.context_menu.hwnd = popup_hwnd;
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
                let w_px = vetra_core::num::f32_to_i32((attach.popup_w * sf).round().max(1.0));
                let h_px = vetra_core::num::f32_to_i32((attach.popup_h * sf).round().max(1.0));
                let (target_left_px, target_top_px) =
                    Self::compute_bookmarks_bar_menu_target_origin(&attach, w_px, h_px, sf);
                let initial_ty =
                    initial_popup_slide_y(target_top_px, sf, attach.animations_enabled);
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
                warn!(%err, "Failed to open bookmarks bar context menu");
                let _ = this.update(cx, |view, cx| {
                    if view.bookmarks_bar.context_menu.open_gen == attach.open_gen {
                        view.bookmarks_bar.context_menu.opening = false;
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn open_bookmarks_bar_context_menu_at(
        &mut self,
        target: BookmarksBarContextTarget,
        local_pos: Point<Pixels>,
        screen_px_override: Option<(i32, i32)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_all_popup_menus_inner(false, cx);

        let can_bookmark_active_tab = self.active_tab_bookmark_target().is_some();
        let customizing_toolbar = self.toolbar.customize_active;
        let hide_bar_hint = self
            .settings
            .shortcuts
            .primary_display(ShortcutAction::ToggleBookmarksBar)
            .map(SharedString::from);
        let popup_w = measure_bookmarks_bar_context_menu_width(
            self.settings.language,
            &target,
            can_bookmark_active_tab,
            customizing_toolbar,
            hide_bar_hint.as_deref(),
            window,
        );
        let popup_h = compute_bookmarks_bar_context_menu_height(&target, can_bookmark_active_tab);
        let parent_bounds = window.bounds();
        let area_bounds = window.display(cx).map_or(parent_bounds, |d| d.bounds());
        let parent_scale = window.scale_factor();
        let parent_hwnd_raw = raw_window_hwnd_usize(window);

        let popup_x = f32::from(parent_bounds.origin.x + local_pos.x);
        let popup_y = f32::from(parent_bounds.origin.y + local_pos.y);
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
        let anchor_screen_px = screen_px_override.or_else(|| {
            client_point_to_screen_px(
                parent_hwnd_raw,
                f32::from(local_pos.x),
                f32::from(local_pos.y),
                parent_scale,
            )
        });
        let area_px = ScreenAreaPx::from_bounds(area_bounds, parent_scale);
        let BookmarksBarContextMenuCallbacks {
            action: on_action,
            dismiss: on_dismiss,
        } = self.build_bookmarks_bar_context_menu_callbacks(window, cx);

        let palette = self.ui_palette();
        let language = self.settings.language;
        let animations_enabled = self.settings.animations;

        self.bookmarks_bar.context_menu.open_gen =
            self.bookmarks_bar.context_menu.open_gen.wrapping_add(1);
        let open_gen = self.bookmarks_bar.context_menu.open_gen;
        self.bookmarks_bar.context_menu.opening = true;
        self.bump_animation_pacing();
        cx.notify();

        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-bbar-ctx", false, None),
            move |_win, cx| {
                cx.new(|cx| {
                    BookmarksBarContextMenuView::new(
                        BookmarksBarContextMenuProps {
                            palette,
                            language,
                            target,
                            can_bookmark_active_tab,
                            customizing_toolbar,
                            hide_bar_hint,
                            animations_enabled,
                            size_logical: (popup_w, popup_h),
                        },
                        on_action,
                        on_dismiss,
                        cx,
                    )
                })
            },
        );
        Self::attach_bookmarks_bar_context_menu_window(
            open_task,
            BookmarksBarMenuAttach {
                depth: 0,
                open_gen,
                popup_w,
                popup_h,
                fallback_x: clamped_x,
                fallback_y: clamped_y,
                anchor_screen_px,
                submenu_parent_rect: None,
                submenu_row_top_y: 0.0,
                area_px,
                animations_enabled,
                bg_test: is_background_test_mode(),
            },
            parent_scale,
            cx,
        );
    }

    fn handle_bookmarks_bar_context_action(
        &mut self,
        action: BookmarksBarContextAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_bookmarks_bar_context_menu(false, cx);
        match action {
            BookmarksBarContextAction::OpenNewTab(url) => {
                self.open_url_from_link(
                    self.state.active_tab,
                    &url,
                    vetra_engine::OpenTabDisposition::ForegroundTab,
                    Some(window),
                    cx,
                );
            }
            BookmarksBarContextAction::OpenBackgroundTab(url) => {
                self.open_url_from_link(
                    self.state.active_tab,
                    &url,
                    vetra_engine::OpenTabDisposition::BackgroundTab,
                    Some(window),
                    cx,
                );
            }
            BookmarksBarContextAction::OpenNewWindow(url) => {
                self.open_url_from_link(
                    self.state.active_tab,
                    &url,
                    vetra_engine::OpenTabDisposition::NewWindow,
                    Some(window),
                    cx,
                );
            }
            BookmarksBarContextAction::OpenAnonymousWindow(url) => {
                self.open_new_regular_window(
                    None,
                    vec![normalize_url(&url)],
                    true,
                    false,
                    true,
                    Some(window),
                    cx,
                );
            }
            BookmarksBarContextAction::OpenAllInFolder(folder_id) => {
                let urls = {
                    let guard = self
                        .shared_bookmarks
                        .lock()
                        .expect("shared_bookmarks mutex poisoned");
                    guard.store.direct_bookmark_urls(folder_id)
                };
                for (i, url) in urls.into_iter().enumerate() {
                    let disp = if i == 0 {
                        vetra_engine::OpenTabDisposition::ForegroundTab
                    } else {
                        vetra_engine::OpenTabDisposition::BackgroundTab
                    };
                    self.open_url_from_link(self.state.active_tab, &url, disp, Some(window), cx);
                }
            }
            BookmarksBarContextAction::EditBookmark(id) => {
                self.open_bookmark_edit_popup_from_bar(id, window, cx);
            }
            BookmarksBarContextAction::CopyUrl(url) => {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(url));
            }
            BookmarksBarContextAction::DeleteItem(id) => {
                self.request_delete_bookmark_item(id, window, cx);
            }
            BookmarksBarContextAction::RenameFolder(id) => {
                self.open_folder_edit_popup_from_bar(Some(id), BookmarkId::ROOT, window, cx);
            }
            BookmarksBarContextAction::AddCurrentPage(folder_id) => {
                self.open_add_current_page_popup_from_bar(folder_id, window, cx);
            }
            BookmarksBarContextAction::AddFolder(parent_id) => {
                self.open_folder_edit_popup_from_bar(None, parent_id, window, cx);
            }
            BookmarksBarContextAction::OpenManager(folder_id) => {
                let page = if folder_id.is_root() {
                    InternalPage::BOOKMARKS_ROOT
                } else {
                    InternalPage::Bookmarks(folder_id)
                };
                self.open_internal_tab(page, cx);
            }
            BookmarksBarContextAction::HideBookmarksBar => {
                self.toggle_bookmarks_bar(cx);
            }
            BookmarksBarContextAction::CustomizeToolbar => {
                self.set_customize_toolbar_active(!self.toolbar.customize_active, cx);
            }
        }
        cx.notify();
    }

    fn translate_bookmarks_bar_anchor_to_main_window(
        &self,
        raw: Option<Bounds<Pixels>>,
    ) -> Option<Bounds<Pixels>> {
        let b = raw?;
        let panel = self
            .settings
            .panels
            .iter()
            .find(|p| p.items.contains(&ToolbarItem::BookmarksBar))?;
        if !crate::window::render_viewport::should_use_side_panel_overlay(
            panel.edge,
            panel.auto_hide,
            self.toolbar.customize_active,
        ) {
            return Some(b);
        }
        let slot = if panel.edge == PanelEdge::Left {
            &self.chrome_metrics.left_overlay
        } else {
            &self.chrome_metrics.right_overlay
        };
        let (ox, oy) = slot.last_origin_logical;
        Some(bounds(
            point(b.origin.x + px(ox), b.origin.y + px(oy)),
            b.size,
        ))
    }

    fn open_bookmark_edit_popup_from_bar(
        &mut self,
        id: BookmarkId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root_label = self.settings.language.strings().bookmarks_root_folder;
        let props_opt = {
            let guard = self
                .shared_bookmarks
                .lock()
                .expect("shared_bookmarks mutex poisoned");
            guard.store.get(id).and_then(|node| {
                let url = node.url()?.to_string();
                let folders = guard.store.folder_tree_options(None, root_label);
                Some(BookmarkPopupOpenProps {
                    palette: self.ui_palette(),
                    language: self.settings.language,
                    existing_id: Some(id),
                    is_folder: false,
                    initial_title: node.title.clone(),
                    initial_url: url,
                    initial_folder_id: node.parent_id,
                    folders,
                    animations_enabled: self.settings.animations,
                })
            })
        };
        if let Some(props) = props_opt {
            let anchor = self.translate_bookmarks_bar_anchor_to_main_window(
                self.bookmarks_bar
                    .item_bounds
                    .borrow()
                    .get(&id)
                    .copied()
                    .or(*self.bookmarks_bar.bar_bounds.borrow()),
            );
            self.open_bookmark_popup_with_props(props, anchor, window, cx);
        }
    }

    fn open_add_current_page_popup_from_bar(
        &mut self,
        folder_id: BookmarkId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((tab_url, tab_title)) = self.active_tab_bookmark_target() else {
            return;
        };
        let root_label = self.settings.language.strings().bookmarks_root_folder;
        let folders = {
            let guard = self
                .shared_bookmarks
                .lock()
                .expect("shared_bookmarks mutex poisoned");
            guard.store.folder_tree_options(None, root_label)
        };
        let props = BookmarkPopupOpenProps {
            palette: self.ui_palette(),
            language: self.settings.language,
            existing_id: None,
            is_folder: false,
            initial_title: if tab_title.trim().is_empty() {
                tab_url.clone()
            } else {
                tab_title
            },
            initial_url: tab_url,
            initial_folder_id: folder_id,
            folders,
            animations_enabled: self.settings.animations,
        };
        let anchor = self
            .translate_bookmarks_bar_anchor_to_main_window(*self.bookmarks_bar.bar_bounds.borrow());
        self.open_bookmark_popup_with_props(props, anchor, window, cx);
    }

    fn open_folder_edit_popup_from_bar(
        &mut self,
        existing_id: Option<BookmarkId>,
        default_parent_id: BookmarkId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root_label = self.settings.language.strings().bookmarks_root_folder;
        let props_opt =
            {
                let guard = self
                    .shared_bookmarks
                    .lock()
                    .expect("shared_bookmarks mutex poisoned");
                let folders = guard.store.folder_tree_options(existing_id, root_label);
                if let Some(id) = existing_id {
                    guard.store.get(id).filter(|n| n.is_folder()).map(|node| {
                        BookmarkPopupOpenProps {
                            palette: self.ui_palette(),
                            language: self.settings.language,
                            existing_id: Some(id),
                            is_folder: true,
                            initial_title: node.title.clone(),
                            initial_url: String::new(),
                            initial_folder_id: node.parent_id,
                            folders,
                            animations_enabled: self.settings.animations,
                        }
                    })
                } else {
                    let parent = if guard.store.is_folder(default_parent_id) {
                        default_parent_id
                    } else {
                        BookmarkId::ROOT
                    };
                    Some(BookmarkPopupOpenProps {
                        palette: self.ui_palette(),
                        language: self.settings.language,
                        existing_id: None,
                        is_folder: true,
                        initial_title: String::new(),
                        initial_url: String::new(),
                        initial_folder_id: parent,
                        folders,
                        animations_enabled: self.settings.animations,
                    })
                }
            };
        if let Some(props) = props_opt {
            let anchor = self.translate_bookmarks_bar_anchor_to_main_window(
                existing_id
                    .and_then(|id| self.bookmarks_bar.item_bounds.borrow().get(&id).copied())
                    .or(*self.bookmarks_bar.bar_bounds.borrow()),
            );
            self.open_bookmark_popup_with_props(props, anchor, window, cx);
        }
    }
}
