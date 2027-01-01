use super::super::super::{
    BookmarkDragState, BookmarkDropTarget, Bounds, Context, HashMap, Pixels, Point, VetraWindow,
    Window, px,
};
#[cfg(not(test))]
use super::super::super::{Duration, left_mouse_button_down};
use vetra_core::{BookmarkId, BookmarkStore};

const BOOKMARK_DRAG_THRESHOLD_PX: f32 = 4.0;
const BOOKMARK_LIST_EDGE_REACH_PX: f32 = 16.0;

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

    pub(super) fn begin_bookmark_drag(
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
}
