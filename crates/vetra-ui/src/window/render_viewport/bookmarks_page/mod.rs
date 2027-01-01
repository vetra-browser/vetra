mod actions;
mod drag;
#[cfg(test)]
mod tests;

use super::super::*;
use crate::pages::{
    BookmarkDragGhostView, BookmarkEditorViewData, BookmarkListRowView, BookmarkTreeNodeView,
    BookmarksDropVisual, BookmarksPageActions, BookmarksPageData, render_bookmarks_page,
};
use vetra_core::{BookmarkId, BookmarkStore};

#[cfg(test)]
pub(in crate::window) use drag::resolve_bookmark_drop_target;

fn build_folder_tree_view(
    store: &BookmarkStore,
    folder_id: BookmarkId,
    title: String,
    depth: usize,
    expanded_folders: &HashSet<BookmarkId>,
    newly_added_ids: &HashSet<BookmarkId>,
    closing_nodes: &[vetra_core::BookmarkNode],
) -> BookmarkTreeNodeView {
    let subfolders = store.subfolders_of(folder_id);
    let mut children: Vec<BookmarkTreeNodeView> = subfolders
        .into_iter()
        .map(|sub| {
            build_folder_tree_view(
                store,
                sub.id,
                sub.title.clone(),
                depth + 1,
                expanded_folders,
                newly_added_ids,
                closing_nodes,
            )
        })
        .collect();
    for closing in closing_nodes {
        if closing.is_folder()
            && closing.parent_id == folder_id
            && store.get(closing.id).is_none()
            && !children.iter().any(|c| c.id == closing.id)
        {
            children.push(BookmarkTreeNodeView {
                id: closing.id,
                title: closing.title.clone(),
                depth: depth + 1,
                has_children: false,
                expanded: false,
                item_count: 0,
                is_closing: true,
                animate_on_mount: false,
                children: Vec::new(),
            });
        }
    }
    let has_children = children.iter().any(|c| !c.is_closing);
    let expanded = folder_id.is_root() || expanded_folders.contains(&folder_id);
    let item_count = store.count_direct_children(folder_id);
    BookmarkTreeNodeView {
        id: folder_id,
        title,
        depth,
        has_children,
        expanded,
        item_count,
        is_closing: false,
        animate_on_mount: !folder_id.is_root() && newly_added_ids.contains(&folder_id),
        children,
    }
}

impl VetraWindow {
    fn reset_bookmarks_content_scroll(&self) {
        self.internal_pages
            .bookmarks
            .content_smooth_scroll
            .borrow_mut()
            .sync_direct(0.0);
        self.internal_pages
            .bookmarks
            .content_scroll
            .set_offset(point(px(0.0), px(0.0)));
    }

    fn build_bookmark_row_view(
        &self,
        store: &BookmarkStore,
        node: &vetra_core::BookmarkNode,
        search_folder_path: Option<String>,
        slide_y: f32,
        is_closing: bool,
        cx: &mut Context<Self>,
    ) -> BookmarkListRowView {
        let lang = self.settings.language;
        let is_folder = node.is_folder();
        let (folder_summary, favicon) = if is_folder {
            let summary = (!is_closing).then(|| {
                let (b, f) = store.count_descendants(node.id);
                lang.format_bookmark_folder_summary(b, f)
            });
            (summary, None)
        } else {
            let fav = node
                .url()
                .and_then(|u| self.resolve_cached_favicon_image(u, cx));
            (None, fav)
        };
        let (copy_anim_nonce, is_copied) = if is_closing {
            (0, false)
        } else {
            self.internal_pages
                .bookmarks
                .copied_feedback
                .get(&node.id)
                .copied()
                .unwrap_or((0, false))
        };
        let animate_on_mount = !is_closing
            && self
                .internal_pages
                .bookmarks
                .newly_added_ids
                .contains(&node.id);
        BookmarkListRowView {
            id: node.id,
            title: node.title.clone(),
            is_folder,
            url: node.url().map(str::to_string),
            folder_summary,
            search_folder_path,
            favicon,
            slide_y,
            is_copied,
            copy_anim_nonce,
            is_closing,
            animate_on_mount,
        }
    }

    fn build_bookmarks_page_rows(
        &self,
        store: &BookmarkStore,
        search_query: &str,
        cx: &mut Context<Self>,
    ) -> (Vec<BookmarkListRowView>, bool) {
        let root_label = self.settings.language.strings().bookmarks_root_folder;
        let trimmed = search_query.trim();
        let is_searching = !trimmed.is_empty();
        let mut rows = Vec::new();

        if is_searching {
            for hit in store.search(trimmed, root_label) {
                rows.push(self.build_bookmark_row_view(
                    store,
                    &hit.node,
                    Some(hit.folder_path),
                    0.0,
                    false,
                    cx,
                ));
            }
        } else {
            let folder_id = self.internal_pages.bookmarks.selected_folder_id;
            for node in store.children_of(folder_id) {
                let slide_y = self
                    .internal_pages
                    .bookmarks
                    .row_slide_offsets
                    .get(&node.id)
                    .map_or(0.0, |s| s.x);
                rows.push(self.build_bookmark_row_view(store, node, None, slide_y, false, cx));
            }
            for closing in &self.internal_pages.bookmarks.closing_nodes {
                if closing.parent_id == folder_id && !rows.iter().any(|r| r.id == closing.id) {
                    rows.push(self.build_bookmark_row_view(store, closing, None, 0.0, true, cx));
                }
            }
        }

        (rows, is_searching)
    }

    fn build_bookmarks_page_actions(
        settled_slot: Rc<RefCell<Vec<BookmarkId>>>,
        cx: &mut Context<Self>,
    ) -> BookmarksPageActions {
        BookmarksPageActions {
            search_mouse_down: Rc::new(cx.listener(Self::handle_bookmarks_search_mouse_down)),
            clear_search: Rc::new(cx.listener(|this, _, window, cx| {
                this.internal_pages.bookmarks.search.input.set_text("");
                this.internal_pages.bookmarks.search.focused = true;
                this.internal_pages.bookmarks.search.caret_active_at = Instant::now();
                this.reset_bookmarks_content_scroll();
                this.focus_handle.focus(window, cx);
                cx.notify();
            })),
            select_folder: Rc::new(cx.listener(|this, &id: &BookmarkId, _, cx| {
                this.handle_bookmarks_select_folder(id, cx);
            })),
            toggle_folder_expand: Rc::new(cx.listener(|this, &id: &BookmarkId, _, cx| {
                this.handle_bookmarks_toggle_folder_expand(id, cx);
            })),
            start_add_bookmark: Rc::new(cx.listener(|this, _, window, cx| {
                this.handle_bookmarks_open_create_editor(false, window, cx);
            })),
            start_new_folder: Rc::new(cx.listener(|this, _, window, cx| {
                this.handle_bookmarks_open_create_editor(true, window, cx);
            })),
            start_edit_item: Rc::new(cx.listener(|this, &id: &BookmarkId, window, cx| {
                this.handle_bookmarks_start_edit_item(id, window, cx);
            })),
            delete_item: Rc::new(cx.listener(|this, &id: &BookmarkId, window, cx| {
                this.request_delete_bookmark_item(id, window, cx);
            })),
            open_bookmark: Rc::new(cx.listener(
                |this, (url, disp): &(String, LinkClickDisposition), window, cx| {
                    this.handle_bookmarks_open_url(url, *disp, window, cx);
                },
            )),
            copy_bookmark_url: Rc::new(cx.listener(
                |this, (id, url): &(BookmarkId, String), _window, cx| {
                    this.handle_bookmarks_copy_url(*id, url, cx);
                },
            )),
            editor_title_mouse_down: Rc::new(cx.listener(|this, ev, window, cx| {
                this.handle_bookmarks_editor_field_mouse_down(
                    BookmarkEditorField::Title,
                    ev,
                    window,
                    cx,
                );
            })),
            editor_url_mouse_down: Rc::new(cx.listener(|this, ev, window, cx| {
                this.handle_bookmarks_editor_field_mouse_down(
                    BookmarkEditorField::Url,
                    ev,
                    window,
                    cx,
                );
            })),
            editor_toggle_folder_select: Rc::new(cx.listener(|this, _, _, cx| {
                if let Some(ref mut ed) = this.internal_pages.bookmarks.editor {
                    ed.folder_select_open = !ed.folder_select_open;
                    cx.notify();
                }
            })),
            editor_dismiss_folder_select: Rc::new(cx.listener(|this, _, _, cx| {
                if let Some(ref mut ed) = this.internal_pages.bookmarks.editor
                    && ed.folder_select_open
                {
                    ed.folder_select_open = false;
                    cx.notify();
                }
            })),
            editor_select_folder: Rc::new(cx.listener(|this, &fid: &BookmarkId, _, cx| {
                if let Some(ref mut ed) = this.internal_pages.bookmarks.editor {
                    ed.parent_folder_id = fid;
                    ed.folder_select_open = false;
                    cx.notify();
                }
            })),
            editor_submit: Rc::new(cx.listener(|this, _, _, cx| {
                this.submit_bookmarks_inline_editor(cx);
            })),
            editor_cancel: Rc::new(cx.listener(|this, _, _, cx| {
                this.cancel_bookmarks_inline_editor(cx);
            })),
            start_drag: Rc::new(cx.listener(
                |this,
                 (id, title, is_folder, pos): &(BookmarkId, String, bool, Point<Pixels>),
                 window,
                 cx| {
                    this.begin_bookmark_drag(*id, title.clone(), *is_folder, *pos, window, cx);
                },
            )),
            on_row_closed: Rc::new(move |id| {
                settled_slot.borrow_mut().push(id);
            }),
        }
    }

    fn build_bookmarks_editor_view_data(
        &self,
        store: &BookmarkStore,
    ) -> Option<BookmarkEditorViewData> {
        let s = self.settings.language.strings();
        let root_label = s.bookmarks_root_folder;
        self.internal_pages.bookmarks.editor.as_ref().map(|ed| {
            let (heading, submit_label, exclude_subtree) = match ed.kind {
                BookmarkInlineEditorKind::CreateBookmark => {
                    (s.bookmarks_add_bookmark, s.bookmarks_add_button, None)
                }
                BookmarkInlineEditorKind::EditBookmark(_) => {
                    (s.bookmarks_edit_bookmark, s.bookmarks_save_button, None)
                }
                BookmarkInlineEditorKind::CreateFolder => {
                    (s.bookmarks_new_folder, s.bookmarks_create_button, None)
                }
                BookmarkInlineEditorKind::EditFolder(fid) => {
                    (s.bookmarks_edit_folder, s.bookmarks_save_button, Some(fid))
                }
            };
            BookmarkEditorViewData {
                heading,
                submit_label,
                show_url_field: ed.has_url_field(),
                title_value: ed.title_input.input.text().to_string(),
                title_focused: ed.title_input.focused,
                title_cursor: ed.title_input.input.cursor(),
                title_selection: ed.title_input.input.selected_range(),
                title_caret_at: ed.title_input.caret_active_at,
                title_line: ed.title_input.shaped_line.clone(),
                title_origin_x: ed.title_input.text_origin_x.clone(),
                url_value: ed.url_input.input.text().to_string(),
                url_focused: ed.url_input.focused,
                url_cursor: ed.url_input.input.cursor(),
                url_selection: ed.url_input.input.selected_range(),
                url_caret_at: ed.url_input.caret_active_at,
                url_line: ed.url_input.shaped_line.clone(),
                url_origin_x: ed.url_input.text_origin_x.clone(),
                selected_folder_id: ed.parent_folder_id,
                folder_options: store.folder_tree_options(exclude_subtree, root_label),
                folder_select_open: ed.folder_select_open,
                error: ed.error.clone(),
            }
        })
    }

    fn build_bookmarks_drag_ghost_view(&self) -> Option<BookmarkDragGhostView> {
        self.internal_pages
            .bookmarks
            .drag
            .as_ref()
            .filter(|d| d.active)
            .map(|d| BookmarkDragGhostView {
                dragged_id: d.dragged_id,
                title: d.dragged_title.clone(),
                is_folder: d.dragged_is_folder,
                cursor_pos: d.cursor_pos,
                drop_target: d.drop_target.map(|t| match t {
                    BookmarkDropTarget::Before(id) => BookmarksDropVisual::Before(id),
                    BookmarkDropTarget::After(id) => BookmarksDropVisual::After(id),
                    BookmarkDropTarget::IntoFolder(id) => BookmarksDropVisual::IntoFolder(id),
                }),
            })
    }

    fn prepare_bookmarks_page_for_render(&mut self, active_folder_id: BookmarkId) -> BookmarkStore {
        let settled_ids: Vec<BookmarkId> = self
            .internal_pages
            .bookmarks
            .settled_closing_ids
            .borrow_mut()
            .drain(..)
            .collect();
        if !settled_ids.is_empty() {
            self.internal_pages
                .bookmarks
                .closing_nodes
                .retain(|n| !settled_ids.contains(&n.id));
        }

        let store = self
            .shared_bookmarks
            .lock()
            .map_or_else(|_| BookmarkStore::new(), |g| g.store.clone());
        let effective_folder = if store.is_folder(active_folder_id) {
            active_folder_id
        } else {
            BookmarkId::ROOT
        };
        if self.internal_pages.bookmarks.selected_folder_id != effective_folder {
            self.internal_pages.bookmarks.selected_folder_id = effective_folder;
            self.expand_bookmark_folder_ancestors(&store, effective_folder);
            self.reset_bookmarks_content_scroll();
        }
        self.internal_pages
            .bookmarks
            .row_bounds
            .borrow_mut()
            .clear();
        self.internal_pages
            .bookmarks
            .tree_folder_bounds
            .borrow_mut()
            .clear();
        self.internal_pages
            .bookmarks
            .breadcrumb_folder_bounds
            .borrow_mut()
            .clear();
        store
    }

    pub(super) fn render_bookmarks_internal_page(
        &mut self,
        active_folder_id: BookmarkId,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let store = self.prepare_bookmarks_page_for_render(active_folder_id);

        let lang = self.settings.language;
        let root_label = lang.strings().bookmarks_root_folder;
        let search_query = self
            .internal_pages
            .bookmarks
            .search
            .input
            .text()
            .to_string();
        let (rows, is_searching) = self.build_bookmarks_page_rows(&store, &search_query, cx);
        let tree_root = build_folder_tree_view(
            &store,
            BookmarkId::ROOT,
            root_label.to_string(),
            0,
            &self.internal_pages.bookmarks.expanded_folders,
            &self.internal_pages.bookmarks.newly_added_ids,
            &self.internal_pages.bookmarks.closing_nodes,
        );
        let breadcrumbs =
            store.folder_breadcrumbs(self.internal_pages.bookmarks.selected_folder_id, root_label);
        let editor = self.build_bookmarks_editor_view_data(&store);
        let drag_ghost = self.build_bookmarks_drag_ghost_view();

        let data = BookmarksPageData {
            palette: self.ui_palette(),
            language: lang,
            animations_enabled: self.settings.animations,
            sidebar_scroll: self.internal_pages.bookmarks.sidebar_scroll.clone(),
            sidebar_smooth_scroll: self.internal_pages.bookmarks.sidebar_smooth_scroll.clone(),
            content_scroll: self.internal_pages.bookmarks.content_scroll.clone(),
            content_smooth_scroll: self.internal_pages.bookmarks.content_smooth_scroll.clone(),
            overlay_scrollbars: self.prefers_overlay_scrollbars,
            selected_folder_id: self.internal_pages.bookmarks.selected_folder_id,
            breadcrumbs,
            tree_root,
            rows,
            is_searching,
            search_query,
            search_focused: self.internal_pages.bookmarks.search.focused,
            search_cursor: self.internal_pages.bookmarks.search.input.cursor(),
            search_selection: self.internal_pages.bookmarks.search.input.selected_range(),
            search_caret_active_at: self.internal_pages.bookmarks.search.caret_active_at,
            search_text_line: self.internal_pages.bookmarks.search.shaped_line.clone(),
            search_text_origin_x: self.internal_pages.bookmarks.search.text_origin_x.clone(),
            editor_open: self.internal_pages.bookmarks.editor_open,
            editor,
            drag_ghost,
            drop_slot_epoch: self.internal_pages.bookmarks.drop_slot_epoch,
            row_bounds: self.internal_pages.bookmarks.row_bounds.clone(),
            tree_folder_bounds: self.internal_pages.bookmarks.tree_folder_bounds.clone(),
            breadcrumb_folder_bounds: self
                .internal_pages
                .bookmarks
                .breadcrumb_folder_bounds
                .clone(),
            page_origin: self.internal_pages.bookmarks.content_origin.clone(),
        };

        let settled_slot = self.internal_pages.bookmarks.settled_closing_ids.clone();
        let actions = Self::build_bookmarks_page_actions(settled_slot, cx);
        render_bookmarks_page(data, actions).into_any_element()
    }
}
