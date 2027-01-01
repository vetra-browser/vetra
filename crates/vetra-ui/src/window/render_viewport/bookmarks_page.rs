use super::super::*;
use crate::pages::{
    BookmarkDragGhostView, BookmarkEditorViewData, BookmarkListRowView, BookmarkTreeNodeView,
    BookmarksDropVisual, BookmarksPageActions, BookmarksPageData, render_bookmarks_page,
};
use vetra_core::{BookmarkError, BookmarkId, BookmarkStore};

const BOOKMARK_DRAG_THRESHOLD_PX: f32 = 4.0;
const BOOKMARK_LIST_EDGE_REACH_PX: f32 = 16.0;
const BOOKMARK_COPY_FEEDBACK_DURATION: Duration = Duration::from_millis(1600);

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

struct BookmarkDropHitTest<'a> {
    store: &'a BookmarkStore,
    dragged_id: BookmarkId,
    dragged_is_folder: bool,
    cursor_pos: Point<Pixels>,
    is_searching: bool,
    tree_folder_bounds: &'a HashMap<BookmarkId, Bounds<Pixels>>,
    breadcrumb_folder_bounds: &'a HashMap<BookmarkId, Bounds<Pixels>>,
    row_bounds: &'a HashMap<BookmarkId, (Bounds<Pixels>, bool)>,
    sidebar_scroll_dy: f32,
    content_scroll_dy: f32,
}

impl BookmarkDropHitTest<'_> {
    fn hit_test_folder_map(
        &self,
        bounds_map: &HashMap<BookmarkId, Bounds<Pixels>>,
        scroll_dy: f32,
    ) -> Option<BookmarkDropTarget> {
        let cx = f32::from(self.cursor_pos.x);
        let cy = f32::from(self.cursor_pos.y) - scroll_dy;
        for (&folder_id, bounds) in bounds_map {
            let left = f32::from(bounds.origin.x);
            let top = f32::from(bounds.origin.y);
            let right = left + f32::from(bounds.size.width);
            let bottom = top + f32::from(bounds.size.height);
            if cx >= left && cx <= right && cy >= top && cy <= bottom {
                if folder_id == self.dragged_id {
                    return None;
                }
                if self.dragged_is_folder
                    && self.store.is_ancestor_or_self(self.dragged_id, folder_id)
                {
                    return None;
                }
                if self
                    .store
                    .get(self.dragged_id)
                    .is_some_and(|n| n.parent_id == folder_id)
                {
                    return None;
                }
                return Some(BookmarkDropTarget::IntoFolder(folder_id));
            }
        }
        None
    }

    fn hit_test_sidebar_tree(&self) -> Option<BookmarkDropTarget> {
        self.hit_test_folder_map(self.tree_folder_bounds, self.sidebar_scroll_dy)
    }

    fn hit_test_breadcrumbs(&self) -> Option<BookmarkDropTarget> {
        if self.is_searching {
            return None;
        }
        self.hit_test_folder_map(self.breadcrumb_folder_bounds, self.content_scroll_dy)
    }

    fn hit_test_row_list(&self) -> Option<BookmarkDropTarget> {
        if self.is_searching || self.row_bounds.is_empty() {
            return None;
        }
        let cx = f32::from(self.cursor_pos.x);
        let content_cy = f32::from(self.cursor_pos.y) - self.content_scroll_dy;
        let mut ordered: Vec<(BookmarkId, Bounds<Pixels>, bool)> = self
            .row_bounds
            .iter()
            .map(|(&id, &(b, is_folder))| (id, b, is_folder))
            .collect();
        ordered.sort_by(|a, b| f32::from(a.1.origin.y).total_cmp(&f32::from(b.1.origin.y)));

        let len = ordered.len();
        for (idx, &(row_id, bounds, row_is_folder)) in ordered.iter().enumerate() {
            let left = f32::from(bounds.origin.x);
            let top = f32::from(bounds.origin.y);
            let height = f32::from(bounds.size.height);
            let right = left + f32::from(bounds.size.width);
            let bottom = top + height;
            let zone_top = if idx == 0 {
                top - BOOKMARK_LIST_EDGE_REACH_PX
            } else {
                let prev = ordered[idx - 1].1;
                f32::midpoint(f32::from(prev.origin.y) + f32::from(prev.size.height), top)
            };
            let zone_bottom = if idx + 1 == len {
                bottom + BOOKMARK_LIST_EDGE_REACH_PX
            } else {
                f32::midpoint(bottom, f32::from(ordered[idx + 1].1.origin.y))
            };
            if cx >= left && cx <= right && content_cy >= zone_top && content_cy <= zone_bottom {
                return self.resolve_row_hit(
                    &ordered,
                    idx,
                    row_id,
                    bounds,
                    row_is_folder,
                    content_cy,
                );
            }
        }
        None
    }

    fn resolve_row_hit(
        &self,
        ordered: &[(BookmarkId, Bounds<Pixels>, bool)],
        idx: usize,
        row_id: BookmarkId,
        bounds: Bounds<Pixels>,
        row_is_folder: bool,
        content_cy: f32,
    ) -> Option<BookmarkDropTarget> {
        if row_id == self.dragged_id {
            return None;
        }
        let top = f32::from(bounds.origin.y);
        let height = f32::from(bounds.size.height);
        if row_is_folder && content_cy >= top + height * 0.25 && content_cy <= top + height * 0.75 {
            if self.dragged_is_folder && self.store.is_ancestor_or_self(self.dragged_id, row_id) {
                return None;
            }
            return Some(BookmarkDropTarget::IntoFolder(row_id));
        }
        let is_after = content_cy >= top + height * 0.5;
        if !self
            .store
            .would_move_relative_to_sibling_change(self.dragged_id, row_id, is_after)
        {
            return None;
        }
        if is_after
            && idx + 1 < ordered.len()
            && self.store.would_move_relative_to_sibling_change(
                self.dragged_id,
                ordered[idx + 1].0,
                false,
            )
        {
            return Some(BookmarkDropTarget::Before(ordered[idx + 1].0));
        }
        Some(if is_after {
            BookmarkDropTarget::After(row_id)
        } else {
            BookmarkDropTarget::Before(row_id)
        })
    }

    fn resolve(&self) -> Option<BookmarkDropTarget> {
        self.hit_test_sidebar_tree()
            .or_else(|| self.hit_test_breadcrumbs())
            .or_else(|| self.hit_test_row_list())
    }
}

#[cfg(test)]
pub(in crate::window) fn resolve_bookmark_drop_target(
    store: &BookmarkStore,
    dragged_id: BookmarkId,
    dragged_is_folder: bool,
    cursor_pos: Point<Pixels>,
    is_searching: bool,
    tree_folder_bounds: &HashMap<BookmarkId, Bounds<Pixels>>,
    row_bounds: &HashMap<BookmarkId, (Bounds<Pixels>, bool)>,
) -> Option<BookmarkDropTarget> {
    let empty_breadcrumbs = HashMap::new();
    BookmarkDropHitTest {
        store,
        dragged_id,
        dragged_is_folder,
        cursor_pos,
        is_searching,
        tree_folder_bounds,
        breadcrumb_folder_bounds: &empty_breadcrumbs,
        row_bounds,
        sidebar_scroll_dy: 0.0,
        content_scroll_dy: 0.0,
    }
    .resolve()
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

    pub(in crate::window) fn submit_bookmarks_inline_editor(&mut self, cx: &mut Context<Self>) {
        let Some(ref editor) = self.internal_pages.bookmarks.editor else {
            return;
        };
        let kind = editor.kind.clone();
        let title = editor.title_input.input.text().to_string();
        let url = editor.url_input.input.text().to_string();
        let parent_id = editor.parent_folder_id;
        let s = self.settings.language.strings();
        let now_ms = current_unix_ms();

        let result: Result<Option<BookmarkId>, BookmarkError> =
            self.mutate_bookmarks(cx, |store| match kind {
                BookmarkInlineEditorKind::CreateBookmark => store
                    .add_bookmark(parent_id, &title, &url, now_ms)
                    .map(Some),
                BookmarkInlineEditorKind::EditBookmark(id) => store
                    .update_bookmark(id, &title, &url, parent_id, now_ms)
                    .map(|_| None),
                BookmarkInlineEditorKind::CreateFolder => {
                    store.add_folder(parent_id, &title, now_ms).map(Some)
                }
                BookmarkInlineEditorKind::EditFolder(id) => store
                    .update_folder(id, &title, parent_id, now_ms)
                    .map(|_| None),
            });

        match result {
            Ok(created_id) => {
                if let Some(new_id) = created_id {
                    self.internal_pages.bookmarks.newly_added_ids.insert(new_id);
                    self.internal_pages
                        .bookmarks
                        .expanded_folders
                        .insert(parent_id);
                }
                self.internal_pages.bookmarks.discard_inline_editor();
                cx.notify();
            }
            Err(err) => {
                let msg = match err {
                    BookmarkError::EmptyFolderTitle => s.bookmarks_error_empty_folder_name,
                    _ => s.bookmarks_error_empty_url,
                };
                if let Some(ref mut ed) = self.internal_pages.bookmarks.editor {
                    ed.error = Some(SharedString::from(msg));
                }
                cx.notify();
            }
        }
    }

    pub(in crate::window) fn cancel_bookmarks_inline_editor(&mut self, cx: &mut Context<Self>) {
        self.internal_pages.bookmarks.discard_inline_editor();
        cx.notify();
    }

    fn delete_bookmark_node_immediately(&mut self, id: BookmarkId, cx: &mut Context<Self>) {
        let snapshot = self
            .shared_bookmarks
            .lock()
            .ok()
            .and_then(|g| g.store.get(id).cloned());
        if let Some(node) = snapshot
            && !self
                .internal_pages
                .bookmarks
                .closing_nodes
                .iter()
                .any(|c| c.id == id)
        {
            self.internal_pages.bookmarks.closing_nodes.push(node);
        }
        self.internal_pages.bookmarks.newly_added_ids.remove(&id);
        let selected_was_deleted = self.shared_bookmarks.lock().is_ok_and(|g| {
            g.store
                .is_ancestor_or_self(id, self.internal_pages.bookmarks.selected_folder_id)
        });
        self.mutate_bookmarks(cx, |store| {
            store.delete_node(id);
        });
        if selected_was_deleted {
            self.internal_pages.bookmarks.selected_folder_id = BookmarkId::ROOT;
            if let Some(active_id) = self.state.active_tab
                && self
                    .state
                    .active_tab()
                    .and_then(vetra_core::Tab::internal_page)
                    .is_some_and(InternalPage::is_bookmarks)
            {
                let root_url = InternalPage::BOOKMARKS_ROOT.url();
                self.navigate_tab_normalized(active_id, &root_url, Some(cx));
            }
        }
        if let Some(ref ed) = self.internal_pages.bookmarks.editor
            && matches!(
                ed.kind,
                BookmarkInlineEditorKind::EditBookmark(eid)
                    | BookmarkInlineEditorKind::EditFolder(eid)
                    if eid == id
            )
        {
            self.internal_pages.bookmarks.editor_open = false;
        }
    }

    pub(in crate::window) fn request_delete_bookmark_item(
        &mut self,
        id: BookmarkId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let folder_info = self.shared_bookmarks.lock().ok().and_then(|g| {
            let node = g.store.get(id)?;
            if node.is_folder() {
                let (b, f) = g.store.count_descendants(id);
                Some((node.title.clone(), b, f))
            } else {
                None
            }
        });
        let Some((folder_name, b_count, f_count)) = folder_info else {
            self.delete_bookmark_node_immediately(id, cx);
            return;
        };
        if b_count == 0 && f_count == 0 {
            self.delete_bookmark_node_immediately(id, cx);
            return;
        }

        let lang = self.settings.language;
        let s = lang.strings();
        let weak_confirm = cx.entity().downgrade();
        let weak_cancel = cx.entity().downgrade();
        let spec = ModalConfirmSpec {
            dialog_id: "bookmarks-delete-folder-confirm",
            title: s.bookmarks_delete_folder_confirm_title.into(),
            message: lang
                .format_bookmark_folder_delete_confirm_message(&folder_name, b_count, f_count)
                .into(),
            cancel_id: "bookmarks-delete-folder-cancel",
            cancel_label: s.bookmarks_cancel_button.into(),
            on_cancel: Rc::new(move |app| {
                let weak = weak_cancel.clone();
                app.spawn(async move |cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.dismiss_modal_confirm_dialog(cx);
                    });
                })
                .detach();
            }),
            actions: vec![ModalConfirmActionSpec {
                id: "bookmarks-delete-folder-confirm-btn",
                label: s.bookmarks_delete_folder_confirm_button.into(),
                variant: ButtonVariant::Danger,
                on_confirm: Rc::new(move |app| {
                    let weak = weak_confirm.clone();
                    app.spawn(async move |cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.dismiss_modal_confirm_dialog(cx);
                            this.delete_bookmark_node_immediately(id, cx);
                        });
                    })
                    .detach();
                }),
            }],
            initial_focus: 0,
            placement: ModalConfirmPlacement::WindowCenter,
        };
        self.open_modal_confirm_dialog(spec, window, cx);
    }

    pub(in crate::window) fn update_bookmark_drag_move(
        &mut self,
        cursor_pos: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(ref mut drag) = self.internal_pages.bookmarks.drag else {
            return false;
        };
        let prev_pos = drag.cursor_pos;
        drag.cursor_pos = cursor_pos;
        let just_activated = if drag.active {
            false
        } else {
            let dx = f32::from(cursor_pos.x) - f32::from(drag.start_pos.x);
            let dy = f32::from(cursor_pos.y) - f32::from(drag.start_pos.y);
            if dx.hypot(dy) < BOOKMARK_DRAG_THRESHOLD_PX {
                return false;
            }
            drag.active = true;
            true
        };
        let dragged_id = drag.dragged_id;
        let dragged_is_folder = drag.dragged_is_folder;
        let prev_target = drag.drop_target;
        let sidebar_scroll_dy = f32::from(self.internal_pages.bookmarks.sidebar_scroll.offset().y)
            - drag.start_sidebar_scroll_y;
        let content_scroll_dy = f32::from(self.internal_pages.bookmarks.content_scroll.offset().y)
            - drag.start_content_scroll_y;
        let is_searching = !self
            .internal_pages
            .bookmarks
            .search
            .input
            .text()
            .trim()
            .is_empty();
        let next_target = self.shared_bookmarks.lock().ok().and_then(|g| {
            let drag_ref = self.internal_pages.bookmarks.drag.as_ref()?;
            BookmarkDropHitTest {
                store: &g.store,
                dragged_id,
                dragged_is_folder,
                cursor_pos,
                is_searching,
                tree_folder_bounds: &drag_ref.resting_tree_folder_bounds,
                breadcrumb_folder_bounds: &drag_ref.resting_breadcrumb_folder_bounds,
                row_bounds: &drag_ref.resting_row_bounds,
                sidebar_scroll_dy,
                content_scroll_dy,
            }
            .resolve()
        });
        if let Some(ref mut drag) = self.internal_pages.bookmarks.drag {
            drag.drop_target = next_target;
        }
        if just_activated || prev_target != next_target {
            self.bump_animation_pacing();
        }
        if just_activated || prev_pos != cursor_pos || prev_target != next_target {
            cx.notify();
        }
        true
    }

    fn begin_bookmark_drag(
        &mut self,
        id: BookmarkId,
        title: String,
        is_folder: bool,
        pos: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_handle.focus(window, cx);
        let resting_row_bounds: HashMap<BookmarkId, (Bounds<Pixels>, bool)> = self
            .internal_pages
            .bookmarks
            .row_bounds
            .borrow()
            .iter()
            .map(|(&row_id, &(mut b, row_is_folder))| {
                let slide_y = self
                    .internal_pages
                    .bookmarks
                    .row_slide_offsets
                    .get(&row_id)
                    .map_or(0.0, |s| s.x);
                b.origin.y -= px(slide_y);
                (row_id, (b, row_is_folder))
            })
            .collect();
        let resting_tree_folder_bounds = self
            .internal_pages
            .bookmarks
            .tree_folder_bounds
            .borrow()
            .clone();
        let resting_breadcrumb_folder_bounds = self
            .internal_pages
            .bookmarks
            .breadcrumb_folder_bounds
            .borrow()
            .clone();
        let start_content_scroll_y =
            f32::from(self.internal_pages.bookmarks.content_scroll.offset().y);
        let start_sidebar_scroll_y =
            f32::from(self.internal_pages.bookmarks.sidebar_scroll.offset().y);
        let generation = self
            .internal_pages
            .bookmarks
            .drag_generation
            .wrapping_add(1);
        self.internal_pages.bookmarks.drag_generation = generation;
        self.internal_pages.bookmarks.drag = Some(BookmarkDragState {
            dragged_id: id,
            dragged_title: title,
            dragged_is_folder: is_folder,
            start_pos: pos,
            cursor_pos: pos,
            active: false,
            drop_target: None,
            resting_row_bounds,
            resting_tree_folder_bounds,
            resting_breadcrumb_folder_bounds,
            start_content_scroll_y,
            start_sidebar_scroll_y,
        });
        cx.notify();
        #[cfg(not(test))]
        {
            let weak_this = cx.entity().downgrade();
            cx.spawn(async move |_, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(16))
                        .await;
                    let keep_watching = weak_this
                        .update(cx, |this, cx| {
                            if this.internal_pages.bookmarks.drag_generation != generation
                                || this.internal_pages.bookmarks.drag.is_none()
                            {
                                return false;
                            }
                            if !left_mouse_button_down() {
                                this.finish_bookmark_drag(cx);
                                return false;
                            }
                            true
                        })
                        .unwrap_or(false);
                    if !keep_watching {
                        break;
                    }
                }
            })
            .detach();
        }
    }

    fn seed_bookmark_reorder_slide_offsets(
        &mut self,
        drag: &BookmarkDragState,
        live_row_bounds: &HashMap<BookmarkId, (Bounds<Pixels>, bool)>,
        content_scroll_dy: f32,
    ) {
        if !self.settings.animations {
            return;
        }
        let Some(base_top) = drag
            .resting_row_bounds
            .values()
            .map(|(b, _)| f32::from(b.origin.y))
            .min_by(f32::total_cmp)
            .map(|min_y| min_y + content_scroll_dy)
        else {
            return;
        };
        let folder_id = self.internal_pages.bookmarks.selected_folder_id;
        let new_order: Vec<BookmarkId> = self.shared_bookmarks.lock().map_or_default(|g| {
            g.store
                .children_of(folder_id)
                .into_iter()
                .map(|n| n.id)
                .collect()
        });
        let mut cursor_y = base_top;
        let mut seeded_any = false;
        for id in new_order {
            let row_h = drag
                .resting_row_bounds
                .get(&id)
                .or_else(|| live_row_bounds.get(&id))
                .map_or(60.0, |(b, _)| f32::from(b.size.height));
            let y_new = cursor_y;
            cursor_y += row_h + crate::pages::BOOKMARK_ROW_GAP_PX;
            let y_old = live_row_bounds
                .get(&id)
                .or_else(|| drag.resting_row_bounds.get(&id))
                .map(|(b, _)| f32::from(b.origin.y));
            if let Some(y_old) = y_old {
                let delta = y_old - y_new;
                if delta.abs() > 0.5 {
                    self.internal_pages
                        .bookmarks
                        .row_slide_offsets
                        .entry(id)
                        .or_default()
                        .set_exact(delta);
                    seeded_any = true;
                }
            }
        }
        if seeded_any {
            self.internal_pages.bookmarks.row_slide_last_step = None;
        }
    }

    pub(in crate::window) fn finish_bookmark_drag(&mut self, cx: &mut Context<Self>) -> bool {
        self.internal_pages.bookmarks.drag_generation = self
            .internal_pages
            .bookmarks
            .drag_generation
            .wrapping_add(1);
        let Some(drag) = self.internal_pages.bookmarks.drag.take() else {
            return false;
        };
        if !drag.active {
            return false;
        }
        if let Some(target) = drag.drop_target {
            let live_row_bounds = self.internal_pages.bookmarks.row_bounds.borrow().clone();
            let content_scroll_dy =
                f32::from(self.internal_pages.bookmarks.content_scroll.offset().y)
                    - drag.start_content_scroll_y;
            let dragged_snapshot = self
                .shared_bookmarks
                .lock()
                .ok()
                .and_then(|g| g.store.get(drag.dragged_id).cloned());
            let moved = self.mutate_bookmarks(cx, |store| match target {
                BookmarkDropTarget::IntoFolder(folder_id) => {
                    store.move_node_into_folder(drag.dragged_id, folder_id)
                }
                BookmarkDropTarget::Before(sib_id) => {
                    store.move_node_relative_to_sibling(drag.dragged_id, sib_id, false)
                }
                BookmarkDropTarget::After(sib_id) => {
                    store.move_node_relative_to_sibling(drag.dragged_id, sib_id, true)
                }
            });
            if moved {
                self.internal_pages.bookmarks.drop_slot_epoch = self
                    .internal_pages
                    .bookmarks
                    .drop_slot_epoch
                    .wrapping_add(1);
                match target {
                    BookmarkDropTarget::IntoFolder(folder_id) => {
                        self.internal_pages
                            .bookmarks
                            .expanded_folders
                            .insert(folder_id);
                        self.internal_pages
                            .bookmarks
                            .row_slide_offsets
                            .remove(&drag.dragged_id);
                        if let Some(node) = dragged_snapshot
                            && !self
                                .internal_pages
                                .bookmarks
                                .closing_nodes
                                .iter()
                                .any(|c| c.id == node.id)
                        {
                            self.internal_pages.bookmarks.closing_nodes.push(node);
                        }
                    }
                    BookmarkDropTarget::Before(_) | BookmarkDropTarget::After(_) => {
                        self.seed_bookmark_reorder_slide_offsets(
                            &drag,
                            &live_row_bounds,
                            content_scroll_dy,
                        );
                    }
                }
            }
        }
        self.bump_animation_pacing();
        cx.notify();
        true
    }

    pub(in crate::window) fn cancel_bookmark_drag(&mut self, cx: &mut Context<Self>) -> bool {
        self.internal_pages.bookmarks.drag_generation = self
            .internal_pages
            .bookmarks
            .drag_generation
            .wrapping_add(1);
        if self.internal_pages.bookmarks.drag.take().is_some() {
            self.bump_animation_pacing();
            cx.notify();
            return true;
        }
        false
    }

    fn handle_bookmarks_search_mouse_down(
        &mut self,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.address.blur();
        self.blur_active_settings_inputs();
        self.internal_pages.history_search.blur();
        self.internal_pages.downloads_search.blur();
        if let Some(ref mut ed) = self.internal_pages.bookmarks.editor {
            ed.blur();
        }
        self.internal_pages.bookmarks.search.handle_mouse_down(
            f32::from(event.position.x),
            event.click_count,
            event.modifiers.shift,
            Instant::now(),
        );
        self.focus_handle.focus(window, cx);
        self.sync_engine_keyboard_focus_claim();
        cx.notify();
    }

    fn handle_bookmarks_open_url(
        &mut self,
        url: &str,
        disp: LinkClickDisposition,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let resolved = disp.resolve_link_click(&self.settings.link_clicks, None);
        let leaves_current_tab = matches!(resolved, ResolvedLinkClick::Default);
        if leaves_current_tab && let Some(active_id) = self.state.active_tab {
            if self.has_unsaved_bookmarks_changes(active_id) {
                self.request_settings_before_unload(
                    active_id,
                    PendingSettingsLeaveAction::NavigateUrl {
                        url: url.to_string(),
                        clear_search: false,
                    },
                    cx,
                );
                cx.notify();
                return;
            }
            if self.internal_pages.bookmarks.editor_open {
                self.internal_pages.bookmarks.discard_inline_editor();
            }
        }
        match resolved {
            ResolvedLinkClick::Open(open_disp) => {
                self.open_url_from_link(self.state.active_tab, url, open_disp, Some(window), cx);
            }
            ResolvedLinkClick::Default => {
                if let Some(active_id) = self.state.active_tab {
                    self.address.input.set_text(url.to_string());
                    self.address.blur();
                    self.navigate_tab_normalized(active_id, url, Some(cx));
                    self.sync_session_persistence(Instant::now(), false);
                    cx.notify();
                }
            }
            ResolvedLinkClick::Ignored => {}
        }
    }

    fn handle_bookmarks_copy_url(&mut self, id: BookmarkId, url: &str, cx: &mut Context<Self>) {
        if self
            .internal_pages
            .bookmarks
            .copied_feedback
            .get(&id)
            .is_some_and(|&(_, active)| active)
        {
            return;
        }
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(url.to_string()));
        let prev_nonce = self
            .internal_pages
            .bookmarks
            .copied_feedback
            .get(&id)
            .map_or(0, |&(nonce, _)| nonce);
        let next_nonce = prev_nonce.wrapping_add(1).max(1);
        self.internal_pages
            .bookmarks
            .copied_feedback
            .insert(id, (next_nonce, true));
        self.bump_animation_pacing();
        cx.notify();

        let weak = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            cx.background_executor()
                .timer(BOOKMARK_COPY_FEEDBACK_DURATION)
                .await;
            let _ = weak.update(cx, |this, cx| {
                if this.internal_pages.bookmarks.copied_feedback.get(&id)
                    == Some(&(next_nonce, true))
                {
                    let revert_nonce = next_nonce.wrapping_add(1).max(1);
                    this.internal_pages
                        .bookmarks
                        .copied_feedback
                        .insert(id, (revert_nonce, false));
                    this.bump_animation_pacing();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn handle_bookmarks_start_edit_item(
        &mut self,
        id: BookmarkId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let node = self
            .shared_bookmarks
            .lock()
            .ok()
            .and_then(|g| g.store.get(id).cloned());
        let Some(node) = node else {
            return;
        };
        self.address.blur();
        self.internal_pages.bookmarks.search.blur();
        let ed = if node.is_folder() {
            BookmarkInlineEditorState::edit_folder(&node, Instant::now())
        } else {
            BookmarkInlineEditorState::edit_bookmark(&node, Instant::now())
        };
        self.internal_pages.bookmarks.editor = Some(ed);
        self.internal_pages.bookmarks.editor_open = true;
        self.internal_pages.bookmarks.editor_tab_id = self.state.active_tab;
        self.focus_handle.focus(window, cx);
        self.sync_engine_keyboard_focus_claim();
        cx.notify();
    }

    fn handle_bookmarks_editor_field_mouse_down(
        &mut self,
        field: BookmarkEditorField,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.address.blur();
        self.internal_pages.bookmarks.search.blur();
        if let Some(ref mut ed) = self.internal_pages.bookmarks.editor {
            ed.folder_select_open = false;
            ed.set_active_field(field, false);
            ed.active_controller_mut().handle_mouse_down(
                f32::from(event.position.x),
                event.click_count,
                event.modifiers.shift,
                Instant::now(),
            );
        }
        self.focus_handle.focus(window, cx);
        self.sync_engine_keyboard_focus_claim();
        cx.notify();
    }

    fn expand_bookmark_folder_ancestors(&mut self, store: &BookmarkStore, folder_id: BookmarkId) {
        let mut cursor = folder_id;
        let mut guard = 0usize;
        while !cursor.is_root() && guard < 64 {
            self.internal_pages
                .bookmarks
                .expanded_folders
                .insert(cursor);
            let Some(parent) = store.get(cursor).map(|n| n.parent_id) else {
                break;
            };
            cursor = parent;
            guard += 1;
        }
    }

    pub(in crate::window) fn sync_bookmarks_page_folder_from_url(&mut self, folder_id: BookmarkId) {
        let store = self.shared_bookmarks.lock().ok().map(|g| g.store.clone());
        let resolved = store.as_ref().map_or(BookmarkId::ROOT, |s| {
            if s.is_folder(folder_id) {
                folder_id
            } else {
                BookmarkId::ROOT
            }
        });
        if let Some(ref s) = store {
            self.expand_bookmark_folder_ancestors(s, resolved);
        }
        if !self.internal_pages.bookmarks.search.input.is_empty() {
            self.internal_pages.bookmarks.search.input.set_text("");
        }
        if !self.internal_pages.bookmarks.has_unsaved_editor_changes() {
            self.internal_pages.bookmarks.discard_inline_editor();
        }
        if self.internal_pages.bookmarks.selected_folder_id != resolved {
            self.internal_pages.bookmarks.selected_folder_id = resolved;
            self.internal_pages.bookmarks.clear_row_slides();
            self.reset_bookmarks_content_scroll();
        }
    }

    fn handle_bookmarks_select_folder(&mut self, folder_id: BookmarkId, cx: &mut Context<Self>) {
        if self
            .internal_pages
            .bookmarks
            .drag
            .as_ref()
            .is_some_and(|d| d.active)
        {
            return;
        }
        self.internal_pages.bookmarks.drag = None;
        let changed_folder = self.internal_pages.bookmarks.selected_folder_id != folder_id;
        let had_search = !self.internal_pages.bookmarks.search.input.is_empty();
        if !changed_folder && !had_search {
            return;
        }
        if self.internal_pages.bookmarks.editor_open {
            if self.internal_pages.bookmarks.has_unsaved_editor_changes() {
                if let Some(active_id) = self.state.active_tab {
                    let target_url = InternalPage::Bookmarks(folder_id).url();
                    self.request_settings_before_unload(
                        active_id,
                        PendingSettingsLeaveAction::NavigateUrl {
                            url: target_url.to_string(),
                            clear_search: true,
                        },
                        cx,
                    );
                    cx.notify();
                    return;
                }
            } else {
                self.internal_pages.bookmarks.discard_inline_editor();
            }
        }
        if had_search {
            self.internal_pages.bookmarks.search.input.set_text("");
        }
        let store_opt = self.shared_bookmarks.lock().ok().map(|g| g.store.clone());
        if let Some(store) = store_opt {
            self.expand_bookmark_folder_ancestors(&store, folder_id);
        }
        self.internal_pages.bookmarks.selected_folder_id = folder_id;
        if changed_folder {
            self.internal_pages.bookmarks.clear_row_slides();
            self.reset_bookmarks_content_scroll();
        }
        if let Some(active_id) = self.state.active_tab {
            let target_url = InternalPage::Bookmarks(folder_id).url();
            let already_at_url = self
                .state
                .active_tab()
                .is_some_and(|t| t.url == target_url.as_ref());
            if !already_at_url {
                self.navigate_tab_normalized(active_id, &target_url, Some(cx));
                self.sync_session_persistence(Instant::now(), false);
            }
        }
        cx.notify();
    }

    fn handle_bookmarks_toggle_folder_expand(
        &mut self,
        folder_id: BookmarkId,
        cx: &mut Context<Self>,
    ) {
        if !folder_id.is_root()
            && !self
                .internal_pages
                .bookmarks
                .expanded_folders
                .remove(&folder_id)
        {
            self.internal_pages
                .bookmarks
                .expanded_folders
                .insert(folder_id);
        }
        cx.notify();
    }

    fn handle_bookmarks_open_create_editor(
        &mut self,
        is_folder: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let parent = self.internal_pages.bookmarks.selected_folder_id;
        self.address.blur();
        self.internal_pages.bookmarks.search.blur();
        let editor = if is_folder {
            BookmarkInlineEditorState::new_folder(parent, Instant::now())
        } else {
            BookmarkInlineEditorState::new_bookmark(parent, Instant::now())
        };
        self.internal_pages.bookmarks.editor = Some(editor);
        self.internal_pages.bookmarks.editor_open = true;
        self.internal_pages.bookmarks.editor_tab_id = self.state.active_tab;
        self.focus_handle.focus(window, cx);
        self.sync_engine_keyboard_focus_claim();
        cx.notify();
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

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Modifiers, MouseButton};

    #[test]
    fn bookmark_drop_target_resolves_sidebar_folders_row_reorder_and_cycle_guard() {
        let mut store = BookmarkStore::new();
        let parent_folder = store.add_folder(BookmarkId::ROOT, "Parent", 1).unwrap();
        let child_folder = store.add_folder(parent_folder, "Child", 2).unwrap();
        let bm = store
            .add_bookmark(BookmarkId::ROOT, "Rust", "https://rust-lang.org", 3)
            .unwrap();

        let mut tree_bounds = HashMap::new();
        tree_bounds.insert(
            parent_folder,
            gpui::bounds(point(px(10.0), px(100.0)), size(px(200.0), px(32.0))),
        );
        tree_bounds.insert(
            child_folder,
            gpui::bounds(point(px(24.0), px(136.0)), size(px(186.0), px(32.0))),
        );

        let mut row_bounds = HashMap::new();
        row_bounds.insert(
            parent_folder,
            (
                gpui::bounds(point(px(300.0), px(100.0)), size(px(500.0), px(60.0))),
                true,
            ),
        );
        row_bounds.insert(
            bm,
            (
                gpui::bounds(point(px(300.0), px(170.0)), size(px(500.0), px(60.0))),
                false,
            ),
        );

        let hit = |dragged, is_folder, x: f32, y: f32| {
            resolve_bookmark_drop_target(
                &store,
                dragged,
                is_folder,
                point(px(x), px(y)),
                false,
                &tree_bounds,
                &row_bounds,
            )
        };

        // Dragging bookmark over sidebar folder -> IntoFolder.
        assert_eq!(
            hit(bm, false, 50.0, 115.0),
            Some(BookmarkDropTarget::IntoFolder(parent_folder))
        );
        // Dragging parent_folder over its own descendant child_folder -> rejected (cycle guard).
        assert_eq!(hit(parent_folder, true, 50.0, 150.0), None);

        // Middle 50% of a folder row -> IntoFolder; top 25% -> Before; bottom 25% is a no-op
        // because `bm` is already immediately after `parent_folder`; top gap -> Before.
        assert_eq!(
            hit(bm, false, 400.0, 130.0),
            Some(BookmarkDropTarget::IntoFolder(parent_folder))
        );
        assert_eq!(
            hit(bm, false, 400.0, 105.0),
            Some(BookmarkDropTarget::Before(parent_folder))
        );
        assert_eq!(
            hit(bm, false, 400.0, 155.0),
            None,
            "dropping `bm` immediately after its current predecessor is a no-op"
        );
        assert_eq!(
            hit(bm, false, 400.0, 90.0),
            Some(BookmarkDropTarget::Before(parent_folder))
        );
    }

    #[test]
    fn bookmark_drop_target_skips_noops_and_canonicalizes_adjacent_seams() {
        let mut store = BookmarkStore::new();
        let parent_folder = store.add_folder(BookmarkId::ROOT, "Parent", 1).unwrap();
        let bm = store
            .add_bookmark(BookmarkId::ROOT, "Rust", "https://rust-lang.org", 2)
            .unwrap();
        let bm2 = store
            .add_bookmark(BookmarkId::ROOT, "GPUI", "https://gpui.rs", 3)
            .unwrap();

        let tree_bounds = HashMap::new();
        let mut row_bounds = HashMap::new();
        row_bounds.insert(
            parent_folder,
            (
                gpui::bounds(point(px(300.0), px(100.0)), size(px(500.0), px(60.0))),
                true,
            ),
        );
        row_bounds.insert(
            bm,
            (
                gpui::bounds(point(px(300.0), px(170.0)), size(px(500.0), px(60.0))),
                false,
            ),
        );
        row_bounds.insert(
            bm2,
            (
                gpui::bounds(point(px(300.0), px(240.0)), size(px(500.0), px(60.0))),
                false,
            ),
        );

        assert_eq!(
            resolve_bookmark_drop_target(
                &store,
                bm2,
                false,
                point(px(400.0), px(155.0)),
                false,
                &tree_bounds,
                &row_bounds,
            ),
            Some(BookmarkDropTarget::Before(bm)),
            "bottom of row 0 and top of row 1 must share one canonical seam target"
        );
        assert_eq!(
            resolve_bookmark_drop_target(
                &store,
                bm2,
                false,
                point(px(400.0), px(180.0)),
                false,
                &tree_bounds,
                &row_bounds,
            ),
            Some(BookmarkDropTarget::Before(bm))
        );
        assert_eq!(
            resolve_bookmark_drop_target(
                &store,
                parent_folder,
                true,
                point(px(400.0), px(180.0)),
                false,
                &tree_bounds,
                &row_bounds,
            ),
            None,
            "dropping `parent_folder` before its current successor `bm` is a no-op"
        );
        assert_eq!(
            resolve_bookmark_drop_target(
                &store,
                parent_folder,
                true,
                point(px(400.0), px(285.0)),
                false,
                &tree_bounds,
                &row_bounds,
            ),
            Some(BookmarkDropTarget::After(bm2))
        );
    }

    fn open_test_bookmarks_window_at(
        cx: &mut gpui::TestAppContext,
        store: BookmarkStore,
        initial_folder: BookmarkId,
    ) -> (
        gpui::Entity<VetraWindow>,
        &mut gpui::VisualTestContext,
        PathBuf,
    ) {
        static TEST_DIR_COUNTER: std::sync::atomic::AtomicU64 =
            std::sync::atomic::AtomicU64::new(1);
        let dir = std::env::temp_dir().join(format!(
            "vetra-bm-dnd-test-{}-{}",
            std::process::id(),
            TEST_DIR_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::create_dir_all(&dir);
        let config = AppConfig {
            theme_path: dir.join("theme.css"),
            script_path: dir.join("init.js"),
            settings_path: dir.join("settings.cfg"),
            session_path: dir.join("session.cfg"),
            app_version: "test".to_string(),
            initial_urls: vec![InternalPage::Bookmarks(initial_folder).url().to_string()],
        };
        let (view, vcx) = cx.add_window_view(move |window, cx| {
            hub::create_test_vetra_window(config, Some(store), window, cx)
        });
        let handle = vcx
            .window_handle()
            .downcast::<VetraWindow>()
            .expect("test window handle must downcast to VetraWindow");
        view.read_with(vcx, |w, _| {
            hub::register_test_vetra_window(w, handle);
        });
        vcx.simulate_resize(size(px(1100.0), px(760.0)));
        vcx.run_until_parked();
        (view, vcx, dir)
    }

    fn open_test_bookmarks_window(
        cx: &mut gpui::TestAppContext,
        store: BookmarkStore,
    ) -> (
        gpui::Entity<VetraWindow>,
        &mut gpui::VisualTestContext,
        PathBuf,
    ) {
        open_test_bookmarks_window_at(cx, store, BookmarkId::ROOT)
    }

    fn settle_bookmark_row_slides(
        view: &gpui::Entity<VetraWindow>,
        vcx: &mut gpui::VisualTestContext,
    ) {
        view.update(vcx, |w, cx| {
            for state in w.internal_pages.bookmarks.row_slide_offsets.values_mut() {
                state.step(1.0, true);
            }
            w.internal_pages.bookmarks.clear_row_slides();
            cx.notify();
        });
        vcx.run_until_parked();
    }

    fn root_child_ids(
        view: &gpui::Entity<VetraWindow>,
        vcx: &mut gpui::VisualTestContext,
    ) -> Vec<BookmarkId> {
        view.read_with(vcx, |w, _| {
            w.shared_bookmarks
                .lock()
                .unwrap()
                .store
                .children_of(BookmarkId::ROOT)
                .into_iter()
                .map(|n| n.id)
                .collect()
        })
    }

    fn begin_drag_past_threshold(
        vcx: &mut gpui::VisualTestContext,
        start_pos: Point<Pixels>,
        delta_x: f32,
    ) {
        vcx.simulate_mouse_down(start_pos, MouseButton::Left, Modifiers::default());
        vcx.run_until_parked();
        vcx.simulate_mouse_move(
            point(start_pos.x + px(delta_x), start_pos.y),
            Some(MouseButton::Left),
            Modifiers::default(),
        );
        vcx.run_until_parked();
    }

    fn drag_and_drop(vcx: &mut gpui::VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
        begin_drag_past_threshold(vcx, from, 10.0);
        vcx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::default());
        vcx.run_until_parked();
        vcx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
        vcx.run_until_parked();
    }

    #[gpui::test]
    fn bookmarks_drag_reorder_moves_ghost_and_reorders_items_while_drag_shield_is_mounted(
        cx: &mut gpui::TestAppContext,
    ) {
        let mut store = BookmarkStore::new();
        let folder_id = store.add_folder(BookmarkId::ROOT, "Test", 1).unwrap();
        let bm_id = store
            .add_bookmark(BookmarkId::ROOT, "Google", "https://www.google.com/", 2)
            .unwrap();
        assert_eq!(folder_id, BookmarkId(1));
        assert_eq!(bm_id, BookmarkId(2));

        let (view, vcx, dir) = open_test_bookmarks_window(cx, store);
        assert_eq!(root_child_ids(&view, vcx), vec![folder_id, bm_id]);

        let folder_bounds = vcx
            .debug_bounds("bm-row-card:1")
            .expect("folder card must be laid out");
        let bm_bounds = vcx
            .debug_bounds("bm-row-card:2")
            .expect("bookmark card must be laid out");

        // 1. Start dragging `Google` past the 4px threshold so `bookmarks-drag-shield` mounts.
        begin_drag_past_threshold(vcx, bm_bounds.center(), 12.0);
        assert!(
            vcx.debug_bounds("bookmarks-drag-shield").is_some(),
            "occluding drag shield must be mounted once drag is active"
        );
        let ghost_pos_1 = vcx
            .debug_bounds("bookmarks-drag-ghost")
            .expect("drag ghost must be visible once drag is active")
            .origin;

        // 2. While `bookmarks-drag-shield` is mounted, move to the no-op seam right below `Test`.
        let noop_pos = point(folder_bounds.center().x, folder_bounds.bottom() - px(4.0));
        vcx.simulate_mouse_move(noop_pos, Some(MouseButton::Left), Modifiers::default());
        vcx.run_until_parked();
        let ghost_pos_2 = vcx
            .debug_bounds("bookmarks-drag-ghost")
            .expect("drag ghost must stay visible while moving over shield")
            .origin;
        assert_ne!(
            ghost_pos_2, ghost_pos_1,
            "drag ghost MUST keep tracking cursor moves even while occluding drag shield is mounted"
        );
        assert_eq!(
            view.read_with(vcx, |w, _| {
                w.internal_pages
                    .bookmarks
                    .drag
                    .as_ref()
                    .and_then(|d| d.drop_target)
            }),
            None,
            "moving over the no-op seam immediately after predecessor must not produce a drop target"
        );

        // 3. Move to the top edge of `Test` -> drop target must become `Before(Test)`.
        let before_folder_pos = point(folder_bounds.center().x, folder_bounds.origin.y + px(4.0));
        vcx.simulate_mouse_move(
            before_folder_pos,
            Some(MouseButton::Left),
            Modifiers::default(),
        );
        vcx.run_until_parked();
        assert_eq!(
            view.read_with(vcx, |w, _| {
                w.internal_pages
                    .bookmarks
                    .drag
                    .as_ref()
                    .and_then(|d| d.drop_target)
            }),
            Some(BookmarkDropTarget::Before(folder_id)),
            "dragging over top of folder card must target Before(folder)"
        );

        // 4. Release mouse over the shield -> drag finishes and reorders `[Google, Test]`.
        vcx.simulate_mouse_up(before_folder_pos, MouseButton::Left, Modifiers::default());
        vcx.run_until_parked();
        assert!(
            vcx.debug_bounds("bookmarks-drag-shield").is_none(),
            "drag shield must unmount on mouse up"
        );
        assert_eq!(
            root_child_ids(&view, vcx),
            vec![bm_id, folder_id],
            "dropping Google before Test must persist the reordered sequence"
        );

        // 5. Let the reorder slide settle, then drag `Google` (now row 0) back below `Test` (row 1).
        settle_bookmark_row_slides(&view, vcx);
        let bm_bounds_after = vcx
            .debug_bounds("bm-row-card:2")
            .expect("bookmark card after reorder");
        let folder_bounds_after = vcx
            .debug_bounds("bm-row-card:1")
            .expect("folder card after reorder");
        drag_and_drop(
            vcx,
            bm_bounds_after.center(),
            point(
                folder_bounds_after.center().x,
                folder_bounds_after.bottom() + px(4.0),
            ),
        );
        assert_eq!(
            root_child_ids(&view, vcx),
            vec![folder_id, bm_id],
            "dragging Google below Test must restore [Test, Google]"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    fn bookmark_parent_id(
        view: &gpui::Entity<VetraWindow>,
        vcx: &mut gpui::VisualTestContext,
        id: BookmarkId,
    ) -> Option<BookmarkId> {
        view.read_with(vcx, |w, _| {
            w.shared_bookmarks
                .lock()
                .unwrap()
                .store
                .get(id)
                .map(|n| n.parent_id)
        })
    }

    #[gpui::test]
    fn bookmarks_drag_into_folder_card_and_self_drop_vs_click_behave_cleanly(
        cx: &mut gpui::TestAppContext,
    ) {
        let mut store = BookmarkStore::new();
        let folder_id = store.add_folder(BookmarkId::ROOT, "Test", 1).unwrap();
        let bm1 = store
            .add_bookmark(BookmarkId::ROOT, "Google", "https://www.google.com/", 2)
            .unwrap();
        assert_eq!(folder_id, BookmarkId(1));
        assert_eq!(bm1, BookmarkId(2));

        let (view, vcx, dir) = open_test_bookmarks_window(cx, store);

        // 1. Drag folder `Test` >= 4px and drop back onto itself -> must NOT open the folder.
        let folder_bounds = vcx
            .debug_bounds("bm-row-card:1")
            .expect("folder card bounds");
        drag_and_drop(vcx, folder_bounds.center(), folder_bounds.center());
        assert_eq!(
            view.read_with(vcx, |w, _| w.internal_pages.bookmarks.selected_folder_id),
            BookmarkId::ROOT,
            "releasing an active drag on a folder card must not enter the folder"
        );

        // 2. Drag `bm1` onto folder card center (surviving a synthetic off-window hover-clear).
        let bm1_bounds = vcx.debug_bounds("bm-row-card:2").expect("bm1 card bounds");
        begin_drag_past_threshold(vcx, bm1_bounds.center(), 10.0);
        vcx.simulate_mouse_move(
            point(
                px(crate::widgets::OFF_WINDOW_CURSOR_COORD),
                px(crate::widgets::OFF_WINDOW_CURSOR_COORD),
            ),
            None,
            Modifiers::default(),
        );
        vcx.run_until_parked();
        assert!(
            view.read_with(vcx, |w, _| w.internal_pages.bookmarks.drag.is_some()),
            "synthetic off-window hover-clear move must not abort active bookmark drag"
        );
        vcx.simulate_mouse_move(
            folder_bounds.center(),
            Some(MouseButton::Left),
            Modifiers::default(),
        );
        vcx.run_until_parked();
        vcx.simulate_mouse_up(
            folder_bounds.center(),
            MouseButton::Left,
            Modifiers::default(),
        );
        vcx.run_until_parked();
        assert_eq!(
            bookmark_parent_id(&view, vcx, bm1),
            Some(folder_id),
            "dropping bookmark onto folder card center must move it into that folder"
        );

        // 3. Plain click (< 4px) on folder card `Test` must still enter the folder.
        let folder_bounds_final = vcx
            .debug_bounds("bm-row-card:1")
            .expect("folder card bounds before click");
        vcx.simulate_click(folder_bounds_final.center(), Modifiers::default());
        vcx.run_until_parked();
        assert_eq!(
            view.read_with(vcx, |w, _| w.internal_pages.bookmarks.selected_folder_id),
            folder_id,
            "plain click on folder card must still enter the folder"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui::test]
    fn bookmarks_drag_into_sidebar_folder_and_escape_cancel_behave_cleanly(
        cx: &mut gpui::TestAppContext,
    ) {
        let mut store = BookmarkStore::new();
        let folder_id = store.add_folder(BookmarkId::ROOT, "Test", 1).unwrap();
        let bm = store
            .add_bookmark(BookmarkId::ROOT, "Rust", "https://www.rust-lang.org/", 2)
            .unwrap();
        assert_eq!(folder_id, BookmarkId(1));
        assert_eq!(bm, BookmarkId(2));

        let (view, vcx, dir) = open_test_bookmarks_window(cx, store);
        let bm_bounds = vcx.debug_bounds("bm-row-card:2").expect("bm card bounds");
        let tree_folder_bounds = vcx
            .debug_bounds("bm-tree-row:1")
            .expect("sidebar folder row bounds");

        // 1. Drag `bm` onto sidebar tree row `Test`, then cancel with Escape -> stays in ROOT.
        begin_drag_past_threshold(vcx, bm_bounds.center(), -10.0);
        vcx.simulate_mouse_move(
            tree_folder_bounds.center(),
            Some(MouseButton::Left),
            Modifiers::default(),
        );
        vcx.run_until_parked();
        assert_eq!(
            view.read_with(vcx, |w, _| {
                w.internal_pages
                    .bookmarks
                    .drag
                    .as_ref()
                    .and_then(|d| d.drop_target)
            }),
            Some(BookmarkDropTarget::IntoFolder(folder_id))
        );
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        assert!(
            view.read_with(vcx, |w, _| w.internal_pages.bookmarks.drag.is_none()),
            "Escape must cancel active bookmark drag"
        );
        assert_eq!(bookmark_parent_id(&view, vcx, bm), Some(BookmarkId::ROOT));

        // 2. Drag `bm` onto sidebar tree row `Test` and release -> moves into `Test`.
        drag_and_drop(vcx, bm_bounds.center(), tree_folder_bounds.center());
        assert_eq!(
            bookmark_parent_id(&view, vcx, bm),
            Some(folder_id),
            "dropping bookmark onto sidebar folder tree row must move it into that folder"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui::test]
    fn bookmarks_drag_into_folder_collapses_departing_row_and_reorder_animates_positions(
        cx: &mut gpui::TestAppContext,
    ) {
        let mut store = BookmarkStore::new();
        let folder_id = store.add_folder(BookmarkId::ROOT, "Test", 1).unwrap();
        let bm_id = store
            .add_bookmark(BookmarkId::ROOT, "Google", "https://www.google.com/", 2)
            .unwrap();
        assert_eq!(folder_id, BookmarkId(1));
        assert_eq!(bm_id, BookmarkId(2));

        let (view, vcx, dir) = open_test_bookmarks_window(cx, store);
        let folder_bounds = vcx
            .debug_bounds("bm-row-card:1")
            .expect("folder card bounds");
        let bm_bounds = vcx.debug_bounds("bm-row-card:2").expect("bm card bounds");

        // Reordering `Google` before `Test` must NOT snap rows instantly to their final Y on
        // the very first frame after drop when animations are enabled: `Google` should still be
        // sliding up from below `Test`, and `Test` sliding down from above `Google`.
        let drop_pos = point(folder_bounds.center().x, folder_bounds.origin.y + px(4.0));
        begin_drag_past_threshold(vcx, bm_bounds.center(), 10.0);
        vcx.simulate_mouse_move(drop_pos, Some(MouseButton::Left), Modifiers::default());
        vcx.run_until_parked();
        vcx.simulate_mouse_up(drop_pos, MouseButton::Left, Modifiers::default());
        vcx.run_until_parked();

        assert_eq!(root_child_ids(&view, vcx), vec![bm_id, folder_id]);
        let bm_after_drop = vcx
            .debug_bounds("bm-row-card:2")
            .expect("bm card bounds right after reorder drop");
        let folder_after_drop = vcx
            .debug_bounds("bm-row-card:1")
            .expect("folder card bounds right after reorder drop");
        assert!(
            bm_after_drop.origin.y > folder_bounds.origin.y + px(8.0),
            "reordered bookmark must animate from its previous lower position instead of snapping immediately (got {:?}, resting top {:?})",
            bm_after_drop.origin.y,
            folder_bounds.origin.y
        );
        assert!(
            folder_after_drop.origin.y < bm_bounds.origin.y - px(8.0),
            "displaced folder must animate from its previous upper position instead of snapping immediately (got {:?}, resting lower {:?})",
            folder_after_drop.origin.y,
            bm_bounds.origin.y
        );

        // Settle the reorder slide, verify the rows reached their swapped resting positions, then
        // move `Google` into `Test` and confirm the departing row keeps a closing snapshot.
        settle_bookmark_row_slides(&view, vcx);
        let bm_settled = vcx
            .debug_bounds("bm-row-card:2")
            .expect("settled bm card bounds");
        let folder_settled = vcx
            .debug_bounds("bm-row-card:1")
            .expect("settled folder card bounds");
        assert!(
            bm_settled.origin.y < folder_settled.origin.y,
            "after slide settles, reordered bookmark must sit above the displaced folder"
        );
        drag_and_drop(vcx, bm_settled.center(), folder_settled.center());
        assert_eq!(bookmark_parent_id(&view, vcx, bm_id), Some(folder_id));
        assert!(
            view.read_with(vcx, |w, _| {
                w.internal_pages
                    .bookmarks
                    .closing_nodes
                    .iter()
                    .any(|n| n.id == bm_id && n.parent_id == BookmarkId::ROOT)
            }),
            "moving a bookmark into a folder must animate the departing row out via closing_nodes"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui::test]
    fn bookmarks_drag_onto_top_breadcrumbs_moves_bookmark_and_folder(
        cx: &mut gpui::TestAppContext,
    ) {
        let mut store = BookmarkStore::new();
        let work_id = store.add_folder(BookmarkId::ROOT, "Work", 1).unwrap();
        let projects_id = store.add_folder(work_id, "Projects", 2).unwrap();
        let spec_id = store
            .add_bookmark(projects_id, "Spec", "https://example.com/spec", 3)
            .unwrap();
        let drafts_id = store.add_folder(projects_id, "Drafts", 4).unwrap();
        assert_eq!(work_id, BookmarkId(1));
        assert_eq!(projects_id, BookmarkId(2));
        assert_eq!(spec_id, BookmarkId(3));
        assert_eq!(drafts_id, BookmarkId(4));

        let (view, vcx, dir) = open_test_bookmarks_window_at(cx, store, projects_id);

        let root_crumb = vcx
            .debug_bounds("bm-crumb:0")
            .expect("root breadcrumb must be laid out as a drop target");
        let work_crumb = vcx
            .debug_bounds("bm-crumb:1")
            .expect("parent breadcrumb `Work` must be laid out as a drop target");
        let spec_card = vcx
            .debug_bounds("bm-row-card:3")
            .expect("Spec bookmark card must be laid out");

        // Drag `Spec` onto `Work` breadcrumb -> highlights as drop target and moves into `Work`.
        begin_drag_past_threshold(vcx, spec_card.center(), 10.0);
        vcx.simulate_mouse_move(
            work_crumb.center(),
            Some(MouseButton::Left),
            Modifiers::default(),
        );
        vcx.run_until_parked();
        assert_eq!(
            view.read_with(vcx, |w, _| {
                w.internal_pages
                    .bookmarks
                    .drag
                    .as_ref()
                    .and_then(|d| d.drop_target)
            }),
            Some(BookmarkDropTarget::IntoFolder(work_id)),
            "hovering a dragged bookmark over a parent breadcrumb must target IntoFolder"
        );
        vcx.simulate_mouse_up(work_crumb.center(), MouseButton::Left, Modifiers::default());
        vcx.run_until_parked();
        assert_eq!(
            bookmark_parent_id(&view, vcx, spec_id),
            Some(work_id),
            "dropping bookmark onto `Work` breadcrumb must move it into `Work`"
        );

        // Drag subfolder `Drafts` onto root `Bookmarks` breadcrumb -> moves into ROOT.
        let drafts_card = vcx
            .debug_bounds("bm-row-card:4")
            .expect("Drafts folder card must be laid out");
        drag_and_drop(vcx, drafts_card.center(), root_crumb.center());
        assert_eq!(
            bookmark_parent_id(&view, vcx, drafts_id),
            Some(BookmarkId::ROOT),
            "dropping folder onto root breadcrumb must move it into root"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui::test]
    fn bookmarks_copy_address_button_turns_into_non_clickable_checkmark_temporarily(
        cx: &mut gpui::TestAppContext,
    ) {
        let mut store = BookmarkStore::new();
        let bm_id = store
            .add_bookmark(BookmarkId::ROOT, "Google", "https://www.google.com/", 1)
            .unwrap();
        assert_eq!(bm_id, BookmarkId(1));

        let (_view, vcx, dir) = open_test_bookmarks_window(cx, store);
        let copy_bounds = vcx
            .debug_bounds("bm-copy:1")
            .expect("copy address button must be laid out");

        // 1. Clicking Copy copies the URL and switches the button into the non-clickable check state.
        vcx.simulate_click(copy_bounds.center(), Modifiers::default());
        vcx.run_until_parked();
        assert_eq!(
            vcx.read_from_clipboard().and_then(|item| item.text()),
            Some("https://www.google.com/".to_string()),
            "clicking Copy must write the bookmark URL to the clipboard"
        );

        // 2. While the temporary checkmark is active, clicking the button again must do nothing.
        vcx.write_to_clipboard(gpui::ClipboardItem::new_string("sentinel".to_string()));
        let check_bounds = vcx
            .debug_bounds("bm-copy:1")
            .expect("copied checkmark slot must stay laid out at the same spot");
        vcx.simulate_click(check_bounds.center(), Modifiers::default());
        vcx.run_until_parked();
        assert_eq!(
            vcx.read_from_clipboard().and_then(|item| item.text()),
            Some("sentinel".to_string()),
            "while showing the temporary checkmark, the copy button must be non-clickable"
        );

        // 3. After the feedback timer elapses, the button reverts to clickable Copy again.
        vcx.background_executor
            .advance_clock(BOOKMARK_COPY_FEEDBACK_DURATION + Duration::from_millis(50));
        vcx.run_until_parked();
        let copy_again_bounds = vcx
            .debug_bounds("bm-copy:1")
            .expect("copy button must remain laid out after revert");
        vcx.simulate_click(copy_again_bounds.center(), Modifiers::default());
        vcx.run_until_parked();
        assert_eq!(
            vcx.read_from_clipboard().and_then(|item| item.text()),
            Some("https://www.google.com/".to_string()),
            "after feedback timeout, Copy must become clickable again"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui::test]
    fn bookmarks_inline_editor_closes_when_clean_and_prompts_before_unload_when_dirty(
        cx: &mut gpui::TestAppContext,
    ) {
        let mut store = BookmarkStore::new();
        let work_id = store.add_folder(BookmarkId::ROOT, "Work", 1).unwrap();
        let _bm_id = store
            .add_bookmark(BookmarkId::ROOT, "Google", "https://www.google.com/", 2)
            .unwrap();
        assert_eq!(work_id, BookmarkId(1));

        let (view, vcx, dir) = open_test_bookmarks_window(cx, store);

        // 1. Clean open form: switching folders must close the form without asking.
        let new_folder_btn = vcx
            .debug_bounds("bookmarks-new-folder-btn")
            .expect("new folder button");
        vcx.simulate_click(new_folder_btn.center(), Modifiers::default());
        vcx.run_until_parked();
        assert!(view.read_with(vcx, |w, _| w.internal_pages.bookmarks.editor_open));

        let work_tree = vcx
            .debug_bounds("bm-tree-row:1")
            .expect("Work sidebar folder");
        vcx.simulate_click(work_tree.center(), Modifiers::default());
        vcx.run_until_parked();
        assert_eq!(
            view.read_with(vcx, |w, _| w.internal_pages.bookmarks.selected_folder_id),
            work_id,
            "switching folders with an untouched form must navigate immediately"
        );
        assert!(
            !view.read_with(vcx, |w, _| w.internal_pages.bookmarks.editor_open),
            "switching folders with an untouched form must close the inline editor"
        );
        assert!(
            view.read_with(vcx, |w, _| w
                .close_confirm
                .active_before_unload_tab
                .is_none()),
            "untouched form must not open a beforeunload confirmation"
        );

        // 2. Dirty open form: switching folders must stay on the current folder and ask beforeunload.
        let new_folder_btn_2 = vcx
            .debug_bounds("bookmarks-new-folder-btn")
            .expect("new folder button in Work");
        vcx.simulate_click(new_folder_btn_2.center(), Modifiers::default());
        vcx.run_until_parked();
        vcx.simulate_keystrokes("Draft");
        vcx.run_until_parked();

        let root_tree = vcx
            .debug_bounds("bm-tree-row:0")
            .expect("root Bookmarks sidebar folder");
        vcx.simulate_click(root_tree.center(), Modifiers::default());
        vcx.run_until_parked();

        let active_tab = view
            .read_with(vcx, |w, _| w.state.active_tab)
            .expect("active tab");
        assert_eq!(
            view.read_with(vcx, |w, _| w.internal_pages.bookmarks.selected_folder_id),
            work_id,
            "dirty inline editor must block immediate folder switch until confirmed"
        );
        assert!(
            view.read_with(vcx, |w, _| w.internal_pages.bookmarks.editor_open),
            "dirty inline editor must remain open while confirmation is pending"
        );
        assert_eq!(
            view.read_with(vcx, |w, _| w.close_confirm.active_before_unload_tab),
            Some(active_tab),
            "dirty inline editor must trigger beforeunload confirmation"
        );

        // 3. Cancelling keeps the folder and unsaved text; confirming discards editor and navigates.
        let leave_action = PendingSettingsLeaveAction::NavigateUrl {
            url: InternalPage::BOOKMARKS_ROOT.url().to_string(),
            clear_search: true,
        };
        view.update(vcx, |w, cx| {
            w.apply_settings_leave_cancel(active_tab, &leave_action, cx);
        });
        vcx.run_until_parked();
        assert_eq!(
            view.read_with(vcx, |w, _| w.internal_pages.bookmarks.selected_folder_id),
            work_id
        );
        assert!(view.read_with(vcx, |w, _| w.has_unsaved_bookmarks_changes(active_tab)));

        view.update(vcx, |w, cx| {
            w.apply_settings_leave_proceed(active_tab, leave_action, cx);
        });
        vcx.run_until_parked();
        assert_eq!(
            view.read_with(vcx, |w, _| w.internal_pages.bookmarks.selected_folder_id),
            BookmarkId::ROOT,
            "confirming beforeunload must navigate to the target folder"
        );
        assert!(
            !view.read_with(vcx, |w, _| w.internal_pages.bookmarks.editor_open),
            "confirming beforeunload must close and discard the inline editor"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
