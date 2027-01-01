use super::{
    BOOKMARKS_BAR_DRAG_THRESHOLD_PX, BOOKMARKS_BAR_ITEM_GAP_PX, BookmarksBarDragState,
    hit_test_bookmarks_bar_drag,
};
use crate::window::{
    BookmarkDropTarget, Bounds, Context, Duration, HashMap, Instant, Ordering, Pixels, Point,
    ToolbarSlideOffset, VetraWindow, capture_cursor_screen_pos, client_point_to_screen_px,
    left_mouse_button_down, point, px, sanitize_scale_factor,
};
use vetra_core::{BookmarkId, BookmarkNode};

impl VetraWindow {
    pub(in crate::window) fn begin_bookmarks_bar_drag(
        &mut self,
        id: BookmarkId,
        is_folder: bool,
        is_vertical: bool,
        start_local: Point<Pixels>,
        ordered_ids: Vec<BookmarkId>,
        cx: &mut Context<Self>,
    ) {
        if self.toolbar.customize_active {
            return;
        }
        let start_screen = capture_cursor_screen_pos().unwrap_or((0, 0));
        let resting_bounds: HashMap<BookmarkId, (Bounds<Pixels>, bool)> = {
            let bounds_map = self.bookmarks_bar.item_bounds.borrow();
            let guard = self
                .shared_bookmarks
                .lock()
                .expect("shared_bookmarks mutex poisoned");
            ordered_ids
                .iter()
                .filter_map(|&item_id| {
                    let b = *bounds_map.get(&item_id)?;
                    let folder = guard
                        .store
                        .get(item_id)
                        .is_some_and(BookmarkNode::is_folder);
                    Some((item_id, (b, folder)))
                })
                .collect()
        };
        let generation = self.bookmarks_bar.drag_generation.wrapping_add(1);
        self.bookmarks_bar.drag_generation = generation;
        self.bookmarks_bar.drag = Some(BookmarksBarDragState {
            dragged_id: id,
            dragged_is_folder: is_folder,
            is_vertical,
            start_local,
            start_screen,
            active: false,
            drop_target: None,
            resting_bounds,
            ordered_ids,
        });
        let weak_this = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let keep_going = weak_this
                    .update(cx, |this, cx| {
                        if this.bookmarks_bar.drag_generation != generation
                            || this.bookmarks_bar.drag.is_none()
                        {
                            return false;
                        }
                        if !left_mouse_button_down() {
                            this.finish_bookmarks_bar_drag(cx);
                            return false;
                        }
                        if let Some((sx, sy)) = capture_cursor_screen_pos() {
                            this.update_bookmarks_bar_drag_at_screen(sx, sy, cx);
                        }
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        })
        .detach();
    }

    pub(in crate::window) fn update_bookmarks_bar_drag_at_local(
        &mut self,
        cursor_local: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(ref mut drag) = self.bookmarks_bar.drag else {
            return;
        };
        if !drag.active {
            let dx = f32::from(cursor_local.x - drag.start_local.x);
            let dy = f32::from(cursor_local.y - drag.start_local.y);
            if dx.hypot(dy) < BOOKMARKS_BAR_DRAG_THRESHOLD_PX {
                return;
            }
            drag.active = true;
            self.close_all_bookmarks_bar_menus(false, cx);
            self.close_bookmarks_bar_context_menu(false, cx);
        }
        let Some(ref drag) = self.bookmarks_bar.drag else {
            return;
        };
        let next_target = {
            let guard = self
                .shared_bookmarks
                .lock()
                .expect("shared_bookmarks mutex poisoned");
            hit_test_bookmarks_bar_drag(
                drag.dragged_id,
                drag.dragged_is_folder,
                cursor_local,
                drag.is_vertical,
                &drag.ordered_ids,
                &drag.resting_bounds,
                &guard.store,
            )
        };
        if let Some(ref mut drag) = self.bookmarks_bar.drag
            && drag.drop_target != next_target
        {
            drag.drop_target = next_target;
            cx.notify();
        }
    }

    fn update_bookmarks_bar_drag_at_screen(&mut self, sx: i32, sy: i32, cx: &mut Context<Self>) {
        let Some(ref mut drag) = self.bookmarks_bar.drag else {
            return;
        };
        let scale = sanitize_scale_factor(f32::from_bits(
            self.window_scale_bits.load(Ordering::Relaxed),
        ));
        if !drag.active {
            let dx = vetra_core::num::i32_to_f32(sx - drag.start_screen.0) / scale;
            let dy = vetra_core::num::i32_to_f32(sy - drag.start_screen.1) / scale;
            if dx.hypot(dy) < BOOKMARKS_BAR_DRAG_THRESHOLD_PX {
                return;
            }
            drag.active = true;
            self.close_all_bookmarks_bar_menus(false, cx);
            self.close_bookmarks_bar_context_menu(false, cx);
        }
        let hwnd = self.window_hwnd.load(Ordering::Relaxed);
        let Some((origin_x, origin_y)) = client_point_to_screen_px(hwnd, 0.0, 0.0, scale) else {
            return;
        };
        let local_x = vetra_core::num::i32_to_f32(sx - origin_x) / scale;
        let local_y = vetra_core::num::i32_to_f32(sy - origin_y) / scale;
        self.update_bookmarks_bar_drag_at_local(point(px(local_x), px(local_y)), cx);
    }

    pub(in crate::window) fn finish_bookmarks_bar_drag(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(drag) = self.bookmarks_bar.drag.take() else {
            return false;
        };
        self.bookmarks_bar.drag_generation = self.bookmarks_bar.drag_generation.wrapping_add(1);
        if !drag.active {
            return false;
        }
        let Some(target) = drag.drop_target else {
            cx.notify();
            return true;
        };

        let old_positions: HashMap<BookmarkId, f32> = drag
            .resting_bounds
            .iter()
            .map(|(&id, &(b, _))| {
                let pos = if drag.is_vertical {
                    f32::from(b.origin.y)
                } else {
                    f32::from(b.origin.x)
                };
                (id, pos)
            })
            .collect();

        let moved = self.mutate_bookmarks(cx, |store| match target {
            BookmarkDropTarget::Before(sib) => {
                store.move_node_relative_to_sibling(drag.dragged_id, sib, false)
            }
            BookmarkDropTarget::After(sib) => {
                store.move_node_relative_to_sibling(drag.dragged_id, sib, true)
            }
            BookmarkDropTarget::IntoFolder(folder_id) => {
                store.move_node_into_folder(drag.dragged_id, folder_id)
            }
        });

        if moved && !cx.reduce_motion() && !matches!(target, BookmarkDropTarget::IntoFolder(_)) {
            let new_order: Vec<BookmarkId> = if drag.is_vertical {
                self.bookmarks_bar_visible_tree_ids()
            } else {
                self.bookmarks_bar_items()
                    .into_iter()
                    .map(|n| n.id)
                    .collect()
            };
            let mut cursor = old_positions
                .get(drag.ordered_ids.first().unwrap_or(&drag.dragged_id))
                .copied()
                .unwrap_or(0.0);
            for id in new_order {
                let Some(&(old_b, _)) = drag.resting_bounds.get(&id) else {
                    continue;
                };
                let old_pos = old_positions.get(&id).copied().unwrap_or(cursor);
                let delta = old_pos - cursor;
                if delta.abs() > 1.0 {
                    self.bookmarks_bar.slide_offsets.insert(
                        id,
                        ToolbarSlideOffset {
                            x: delta,
                            vx: 0.0,
                            sync_fast: true,
                        },
                    );
                }
                let extent = if drag.is_vertical {
                    f32::from(old_b.size.height) + 2.0
                } else {
                    f32::from(old_b.size.width) + BOOKMARKS_BAR_ITEM_GAP_PX
                };
                cursor += extent;
            }
            self.bookmarks_bar.slide_last_step = Some(Instant::now());
        }
        cx.notify();
        true
    }
}
