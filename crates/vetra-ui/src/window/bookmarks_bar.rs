use super::menus::{ScreenAreaPx, initial_popup_slide_y};
use super::*;
use crate::dialogs::{
    BOOKMARKS_BAR_MENU_GAP_PX, BOOKMARKS_BAR_MENU_LEADING_ICON_OFFSET_X_PX,
    BOOKMARKS_BAR_MENU_MAX_HEIGHT_PX, BookmarkPopupOpenProps, BookmarksBarContextAction,
    BookmarksBarContextMenuProps, BookmarksBarContextMenuView, BookmarksBarContextTarget,
    BookmarksBarMenuEntry, BookmarksBarMenuEvent, BookmarksBarMenuProps, BookmarksBarMenuView,
    clamp_submenu_origin, compute_bookmarks_bar_context_menu_height,
    compute_bookmarks_bar_menu_height, measure_bookmarks_bar_context_menu_width,
    measure_bookmarks_bar_menu_width,
};
use crate::widgets::menu_popup_height;
use vetra_core::{
    AppSettings, BookmarkId, BookmarkNode, BookmarkStore, BookmarksBarDisplayMode,
    ChromePanelConfig, InternalPage, ToolbarItem,
};

pub(super) const BOOKMARKS_BAR_DRAG_THRESHOLD_PX: f32 = 5.0;
pub(super) const BOOKMARKS_BAR_ITEM_GAP_PX: f32 = 4.0;
pub(super) const BOOKMARKS_BAR_ICON_SIZE_PX: f32 = 14.0;
pub(super) const BOOKMARKS_BAR_PILL_PAD_X_PX: f32 = 7.0;
pub(super) const BOOKMARKS_BAR_OVERFLOW_BTN_WIDTH_PX: f32 = 26.0;
pub(super) const BOOKMARKS_BAR_ITEM_MAX_WIDTH_PX: f32 = 152.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BookmarksBarRootAnchor {
    Folder(BookmarkId),
    Overflow,
}

pub(super) struct BookmarksBarMenuSlot {
    pub(super) depth: usize,
    pub(super) opening: bool,
    pub(super) open_gen: u64,
    pub(super) window: Option<WindowHandle<BookmarksBarMenuView>>,
    pub(super) hwnd: usize,
    pub(super) rect_px: Option<(i32, i32, i32, i32, f32)>,
    pub(super) area_px: Option<ScreenAreaPx>,
    pub(super) open_subfolder_id: Option<BookmarkId>,
}

pub(super) struct ClosingBookmarksBarMenuSlot {
    pub(super) window: WindowHandle<BookmarksBarMenuView>,
    pub(super) hwnd: usize,
}

#[derive(Default)]
pub(super) struct BookmarksBarContextMenuSlot {
    pub(super) opening: bool,
    pub(super) open_gen: u64,
    pub(super) window: Option<WindowHandle<BookmarksBarContextMenuView>>,
    pub(super) closing_window: Option<WindowHandle<BookmarksBarContextMenuView>>,
    pub(super) hwnd: usize,
    pub(super) closing_hwnd: usize,
}

#[derive(Debug, Clone)]
pub(super) struct BookmarksBarDragState {
    pub(super) dragged_id: BookmarkId,
    pub(super) dragged_is_folder: bool,
    pub(super) is_vertical: bool,
    pub(super) start_local: Point<Pixels>,
    pub(super) start_screen: (i32, i32),
    pub(super) active: bool,
    pub(super) drop_target: Option<BookmarkDropTarget>,
    pub(super) resting_bounds: HashMap<BookmarkId, (Bounds<Pixels>, bool)>,
    pub(super) ordered_ids: Vec<BookmarkId>,
}

pub(super) struct BookmarksBarUiState {
    pub(super) container_width_px: Rc<Cell<f32>>,
    pub(super) vertical_scroll: ScrollHandle,
    pub(super) vertical_smooth_scroll: SmoothScrollHandle,
    pub(super) item_bounds: Rc<RefCell<HashMap<BookmarkId, Bounds<Pixels>>>>,
    pub(super) overflow_btn_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    pub(super) bar_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    pub(super) expanded_folders: HashSet<BookmarkId>,
    pub(super) closing_tree_folders: Rc<RefCell<HashSet<BookmarkId>>>,
    pub(super) menu_stack: Vec<BookmarksBarMenuSlot>,
    pub(super) closing_menus: Vec<ClosingBookmarksBarMenuSlot>,
    pub(super) active_root_anchor: Option<BookmarksBarRootAnchor>,
    pub(super) root_menu_closed_at: Option<(BookmarksBarRootAnchor, Instant)>,
    pub(super) suppress_next_click_anchor: Option<BookmarksBarRootAnchor>,
    pub(super) next_menu_gen: u64,
    pub(super) context_menu: BookmarksBarContextMenuSlot,
    pub(super) right_pressed_target: Option<BookmarksBarContextTarget>,
    pub(super) middle_pressed_bookmark: Option<(BookmarkId, String)>,
    pub(super) drag: Option<BookmarksBarDragState>,
    pub(super) drag_generation: u64,
    pub(super) slide_offsets: HashMap<BookmarkId, ToolbarSlideOffset>,
    pub(super) slide_last_step: Option<Instant>,
}

impl Default for BookmarksBarUiState {
    fn default() -> Self {
        Self {
            container_width_px: Rc::new(Cell::new(0.0)),
            vertical_scroll: ScrollHandle::new(),
            vertical_smooth_scroll: new_smooth_scroll_handle(),
            item_bounds: Rc::new(RefCell::new(HashMap::new())),
            overflow_btn_bounds: Rc::new(RefCell::new(None)),
            bar_bounds: Rc::new(RefCell::new(None)),
            expanded_folders: HashSet::new(),
            closing_tree_folders: Rc::new(RefCell::new(HashSet::new())),
            menu_stack: Vec::new(),
            closing_menus: Vec::new(),
            active_root_anchor: None,
            root_menu_closed_at: None,
            suppress_next_click_anchor: None,
            next_menu_gen: 1,
            context_menu: BookmarksBarContextMenuSlot::default(),
            right_pressed_target: None,
            middle_pressed_bookmark: None,
            drag: None,
            drag_generation: 0,
            slide_offsets: HashMap::new(),
            slide_last_step: None,
        }
    }
}

/// Resolves whether the bookmarks bar widget should currently be visible.
///
/// Always visible in Customize mode so the user can move, configure, or remove it.
/// Outside Customize mode, requires `bookmarks_bar_visible == true` and either
/// `!hide_bookmarks_bar_when_empty` or at least one item in the configured folder.
#[must_use]
pub(in crate::window) const fn is_bookmarks_bar_visible_for(
    customizing: bool,
    settings: &AppSettings,
    has_items: bool,
) -> bool {
    if customizing {
        return true;
    }
    if !settings.bookmarks_bar_visible {
        return false;
    }
    !settings.hide_bookmarks_bar_when_empty || has_items
}

/// Returns `true` when `panel` should smoothly collapse as a whole because its only
/// non-spacer/non-separator widget is a currently hidden `BookmarksBar`.
#[must_use]
pub(in crate::window) fn should_collapse_panel_for_hidden_bookmarks_bar(
    panel: &ChromePanelConfig,
    customizing: bool,
    bookmarks_bar_visible: bool,
) -> bool {
    if customizing || bookmarks_bar_visible {
        return false;
    }
    if !panel.items.contains(&ToolbarItem::BookmarksBar) {
        return false;
    }
    panel.items.iter().all(|item| {
        matches!(
            item,
            ToolbarItem::BookmarksBar
                | ToolbarItem::Spacer
                | ToolbarItem::FlexibleSpacer
                | ToolbarItem::Separator
        )
    })
}

/// Returns how many leading bookmarks fit inside `available_width` without clipping.
///
/// When all items fit, returns `item_widths.len()` (no overflow button needed).
/// Otherwise reserves space for the `»` overflow button plus one inter-item gap.
#[must_use]
pub(in crate::window) fn compute_horizontal_bookmarks_visible_count(
    item_widths: &[f32],
    available_width: f32,
    gap_px: f32,
    overflow_btn_width: f32,
) -> usize {
    if item_widths.is_empty() {
        return 0;
    }
    if available_width <= 1.0 {
        return item_widths.len();
    }
    let gap = gap_px.max(0.0);
    let total_all: f32 = item_widths
        .iter()
        .enumerate()
        .map(|(i, &w)| w + if i > 0 { gap } else { 0.0 })
        .sum();
    if total_all <= available_width + 0.5 {
        return item_widths.len();
    }
    let budget = (available_width - overflow_btn_width).max(0.0);
    let mut used = 0.0_f32;
    let mut count = 0usize;
    for &w in item_widths {
        let next = used + w + gap;
        if next <= budget + 0.5 {
            used = next;
            count += 1;
        } else {
            break;
        }
    }
    count
}

/// Hit-tests a pointer position against bookmarks bar items during a drag gesture.
#[must_use]
pub(in crate::window) fn hit_test_bookmarks_bar_drag(
    dragged_id: BookmarkId,
    dragged_is_folder: bool,
    cursor_local: Point<Pixels>,
    is_vertical: bool,
    ordered_ids: &[BookmarkId],
    resting_bounds: &HashMap<BookmarkId, (Bounds<Pixels>, bool)>,
    store: &BookmarkStore,
) -> Option<BookmarkDropTarget> {
    if ordered_ids.is_empty() {
        return None;
    }
    let cx = f32::from(cursor_local.x);
    let cy = f32::from(cursor_local.y);

    // Check direct hover over any visible item first.
    for &id in ordered_ids {
        let Some(&(b, is_folder)) = resting_bounds.get(&id) else {
            continue;
        };
        let left = f32::from(b.origin.x);
        let top = f32::from(b.origin.y);
        let w = f32::from(b.size.width).max(1.0);
        let h = f32::from(b.size.height).max(1.0);
        let in_primary = if is_vertical {
            cy >= top - 4.0 && cy <= top + h + 4.0
        } else {
            cx >= left - 4.0 && cx <= left + w + 4.0
        };
        let in_cross = if is_vertical {
            cx >= left - 24.0 && cx <= left + w + 24.0
        } else {
            cy >= top - 16.0 && cy <= top + h + 16.0
        };
        if !in_primary || !in_cross {
            continue;
        }
        if id == dragged_id {
            return None;
        }
        let frac = if is_vertical {
            ((cy - top) / h).clamp(0.0, 1.0)
        } else {
            ((cx - left) / w).clamp(0.0, 1.0)
        };
        let candidate = if is_folder && (0.25..=0.75).contains(&frac) {
            if dragged_is_folder && store.is_ancestor_or_self(dragged_id, id) {
                continue;
            }
            BookmarkDropTarget::IntoFolder(id)
        } else if frac < 0.5 {
            BookmarkDropTarget::Before(id)
        } else {
            BookmarkDropTarget::After(id)
        };
        if is_valid_bookmarks_bar_drop(dragged_id, candidate, store) {
            return Some(candidate);
        }
        return None;
    }

    // Leading / trailing edge fallback along the strip.
    let first_id = *ordered_ids.first()?;
    let last_id = *ordered_ids.last()?;
    let (first_b, _) = resting_bounds.get(&first_id)?;
    let (last_b, _) = resting_bounds.get(&last_id)?;
    let (first_start, last_end, cursor_axis, in_band) = if is_vertical {
        let top = f32::from(first_b.origin.y);
        let bottom = f32::from(last_b.origin.y + last_b.size.height);
        let band = cx >= f32::from(first_b.origin.x) - 24.0
            && cx <= f32::from(first_b.origin.x + first_b.size.width) + 24.0;
        (top, bottom, cy, band)
    } else {
        let left = f32::from(first_b.origin.x);
        let right = f32::from(last_b.origin.x + last_b.size.width);
        let band = cy >= f32::from(first_b.origin.y) - 18.0
            && cy <= f32::from(first_b.origin.y + first_b.size.height) + 18.0;
        (left, right, cx, band)
    };
    if !in_band {
        return None;
    }
    if cursor_axis < first_start {
        let candidate = BookmarkDropTarget::Before(first_id);
        return is_valid_bookmarks_bar_drop(dragged_id, candidate, store).then_some(candidate);
    }
    if cursor_axis > last_end {
        let candidate = BookmarkDropTarget::After(last_id);
        return is_valid_bookmarks_bar_drop(dragged_id, candidate, store).then_some(candidate);
    }
    None
}

fn is_valid_bookmarks_bar_drop(
    dragged_id: BookmarkId,
    target: BookmarkDropTarget,
    store: &BookmarkStore,
) -> bool {
    match target {
        BookmarkDropTarget::Before(sib) => {
            store.would_move_relative_to_sibling_change(dragged_id, sib, false)
        }
        BookmarkDropTarget::After(sib) => {
            store.would_move_relative_to_sibling_change(dragged_id, sib, true)
        }
        BookmarkDropTarget::IntoFolder(folder_id) => {
            if dragged_id == folder_id || !store.is_folder(folder_id) {
                return false;
            }
            if let Some(src) = store.get(dragged_id) {
                if src.parent_id == folder_id {
                    return false;
                }
                if src.is_folder() && store.is_ancestor_or_self(dragged_id, folder_id) {
                    return false;
                }
                true
            } else {
                false
            }
        }
    }
}

fn compute_bookmarks_bar_root_menu_local_origin(
    edge: PanelEdge,
    anchor: BookmarksBarRootAnchor,
    b: Bounds<Pixels>,
    popup_w: f32,
    popup_h: f32,
    pill_icon_offset_x: f32,
) -> (f32, f32) {
    let bx = f32::from(b.origin.x);
    let by = f32::from(b.origin.y);
    let bw = f32::from(b.size.width);
    let bh = f32::from(b.size.height);
    let horizontal_x = || {
        if anchor == BookmarksBarRootAnchor::Overflow {
            (bx + bw - popup_w).max(4.0)
        } else {
            (bx + pill_icon_offset_x - BOOKMARKS_BAR_MENU_LEADING_ICON_OFFSET_X_PX).max(2.0)
        }
    };
    match edge {
        PanelEdge::Left => (bx + bw + BOOKMARKS_BAR_MENU_GAP_PX, by.max(4.0)),
        PanelEdge::Right => (
            (bx - popup_w - BOOKMARKS_BAR_MENU_GAP_PX).max(4.0),
            by.max(4.0),
        ),
        PanelEdge::Bottom => {
            let x = horizontal_x();
            let y = if by >= popup_h + BOOKMARKS_BAR_MENU_GAP_PX + 4.0 {
                by - popup_h - BOOKMARKS_BAR_MENU_GAP_PX
            } else {
                by + bh + BOOKMARKS_BAR_MENU_GAP_PX
            };
            (x, y)
        }
        PanelEdge::Top => (horizontal_x(), by + bh + BOOKMARKS_BAR_MENU_GAP_PX),
    }
}

struct BookmarksBarMenuAttach {
    depth: usize,
    open_gen: u64,
    popup_w: f32,
    popup_h: f32,
    fallback_x: f32,
    fallback_y: f32,
    anchor_screen_px: Option<(i32, i32)>,
    submenu_parent_rect: Option<(i32, i32, i32, i32, f32)>,
    submenu_row_top_y: f32,
    area_px: ScreenAreaPx,
    animations_enabled: bool,
    bg_test: bool,
}

struct BookmarksBarContextMenuCallbacks {
    action: crate::dialogs::BookmarksBarContextActionHandler,
    dismiss: Rc<dyn Fn(&mut App)>,
}

impl VetraWindow {
    pub(super) fn resolved_bookmarks_bar_folder_id(&self) -> BookmarkId {
        let candidate = self.settings.bookmarks_bar_folder_id;
        let guard = self
            .shared_bookmarks
            .lock()
            .expect("shared_bookmarks mutex poisoned");
        if guard.store.is_folder(candidate) {
            candidate
        } else {
            BookmarkId::ROOT
        }
    }

    pub(super) fn bookmarks_bar_items(&self) -> Vec<BookmarkNode> {
        let folder_id = self.resolved_bookmarks_bar_folder_id();
        self.bookmarks_bar_children_of(folder_id)
    }

    pub(super) fn bookmarks_bar_children_of(&self, folder_id: BookmarkId) -> Vec<BookmarkNode> {
        let guard = self
            .shared_bookmarks
            .lock()
            .expect("shared_bookmarks mutex poisoned");
        guard
            .store
            .children_of(folder_id)
            .into_iter()
            .cloned()
            .collect()
    }

    pub(super) fn bookmarks_bar_visible_tree_ids(&self) -> Vec<BookmarkId> {
        fn collect_dfs(
            store: &BookmarkStore,
            folder_id: BookmarkId,
            expanded: &HashSet<BookmarkId>,
            out: &mut Vec<BookmarkId>,
        ) {
            for node in store.children_of(folder_id) {
                out.push(node.id);
                if node.is_folder() && expanded.contains(&node.id) {
                    collect_dfs(store, node.id, expanded, out);
                }
            }
        }
        let root_id = self.resolved_bookmarks_bar_folder_id();
        let guard = self
            .shared_bookmarks
            .lock()
            .expect("shared_bookmarks mutex poisoned");
        let mut ids = Vec::new();
        collect_dfs(
            &guard.store,
            root_id,
            &self.bookmarks_bar.expanded_folders,
            &mut ids,
        );
        ids
    }

    pub(super) fn toggle_bookmarks_bar_tree_folder(
        &mut self,
        folder_id: BookmarkId,
        cx: &mut Context<Self>,
    ) {
        if self.bookmarks_bar.expanded_folders.remove(&folder_id) {
            if !should_reduce_motion(&self.settings) {
                self.bookmarks_bar
                    .closing_tree_folders
                    .borrow_mut()
                    .insert(folder_id);
            }
        } else {
            self.bookmarks_bar
                .closing_tree_folders
                .borrow_mut()
                .remove(&folder_id);
            self.bookmarks_bar.expanded_folders.insert(folder_id);
        }
        self.bump_animation_pacing();
        cx.notify();
    }

    pub(super) fn has_bookmarks_bar_items(&self) -> bool {
        let folder_id = self.resolved_bookmarks_bar_folder_id();
        let guard = self
            .shared_bookmarks
            .lock()
            .expect("shared_bookmarks mutex poisoned");
        guard.store.count_direct_children(folder_id) > 0
    }

    pub(super) fn is_bookmarks_bar_currently_visible(&self) -> bool {
        is_bookmarks_bar_visible_for(
            self.toolbar.customize_active,
            &self.settings,
            self.has_bookmarks_bar_items(),
        )
    }

    pub(super) fn toggle_bookmarks_bar(&mut self, cx: &mut Context<Self>) {
        if !self
            .settings
            .contains_toolbar_item(ToolbarItem::BookmarksBar)
        {
            return;
        }
        self.settings.bookmarks_bar_visible = !self.settings.bookmarks_bar_visible;
        if !self.settings.bookmarks_bar_visible {
            self.close_all_bookmarks_bar_menus(false, cx);
            self.close_bookmarks_bar_context_menu(false, cx);
        }
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(super) fn set_bookmarks_bar_folder(
        &mut self,
        folder_id: BookmarkId,
        cx: &mut Context<Self>,
    ) {
        if self.settings.bookmarks_bar_folder_id == folder_id {
            return;
        }
        if self.toolbar.customize_active {
            self.push_customize_undo();
        }
        self.settings.bookmarks_bar_folder_id = folder_id;
        self.bookmarks_bar.expanded_folders.clear();
        self.bookmarks_bar.closing_tree_folders.borrow_mut().clear();
        self.close_all_bookmarks_bar_menus(false, cx);
        self.persist_and_sync_settings(cx);
        self.sync_customize_palette_state(cx);
        self.sync_widget_popover_settings(cx);
        cx.notify();
    }

    pub(super) fn set_bookmarks_bar_display(
        &mut self,
        mode: BookmarksBarDisplayMode,
        cx: &mut Context<Self>,
    ) {
        if self.settings.bookmarks_bar_display == mode {
            return;
        }
        if self.toolbar.customize_active {
            self.push_customize_undo();
        }
        self.settings.bookmarks_bar_display = mode;
        self.persist_and_sync_settings(cx);
        self.sync_customize_palette_state(cx);
        self.sync_widget_popover_settings(cx);
        cx.notify();
    }

    pub(super) fn toggle_hide_bookmarks_bar_when_empty(&mut self, cx: &mut Context<Self>) {
        if self.toolbar.customize_active {
            self.push_customize_undo();
        }
        self.settings.hide_bookmarks_bar_when_empty = !self.settings.hide_bookmarks_bar_when_empty;
        self.persist_and_sync_settings(cx);
        self.sync_customize_palette_state(cx);
        self.sync_widget_popover_settings(cx);
        cx.notify();
    }

    pub(super) fn is_bookmarks_bar_menu_open(&self, cx: &App) -> bool {
        self.bookmarks_bar
            .menu_stack
            .iter()
            .any(|slot| Self::is_popup_window_open(slot.opening, slot.window, cx))
    }

    pub(super) fn is_bookmarks_bar_context_menu_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(
            self.bookmarks_bar.context_menu.opening,
            self.bookmarks_bar.context_menu.window,
            cx,
        )
    }

    pub(super) fn close_bookmarks_bar_menus_from_depth(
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

    pub(super) fn close_all_bookmarks_bar_menus(
        &mut self,
        immediate: bool,
        cx: &mut Context<Self>,
    ) {
        self.close_bookmarks_bar_menus_from_depth(0, immediate, cx);
    }

    pub(super) fn close_bookmarks_bar_context_menu(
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

    pub(super) fn resolve_bookmarks_bar_context_target(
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

    pub(super) fn open_bookmark_url_with_disposition(
        &mut self,
        url: &str,
        disp: LinkClickDisposition,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let resolved = disp.resolve_link_click(&self.settings.link_clicks, None);
        match resolved {
            ResolvedLinkClick::Open(open_disp) => {
                self.open_url_from_link(self.state.active_tab, url, open_disp, Some(window), cx);
            }
            ResolvedLinkClick::Default => {
                if self.state.active_tab.is_some() {
                    self.address.input.set_text(url.to_string());
                    self.address.blur();
                    self.navigate_active(url, cx);
                } else {
                    self.open_new_tab(url.to_string(), cx);
                }
            }
            ResolvedLinkClick::Ignored => {}
        }
        cx.notify();
    }

    pub(super) fn toggle_bookmarks_bar_folder_menu(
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

    pub(super) fn toggle_bookmarks_bar_overflow_menu(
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

    fn compute_bookmarks_bar_menu_target_origin(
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

    pub(super) fn open_bookmarks_bar_context_menu(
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

    fn open_bookmarks_bar_context_menu_at(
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
        if !super::render_viewport::should_use_side_panel_overlay(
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

    pub(super) fn begin_bookmarks_bar_drag(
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

    pub(super) fn update_bookmarks_bar_drag_at_local(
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

    pub(super) fn finish_bookmarks_bar_drag(&mut self, cx: &mut Context<Self>) -> bool {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visibility_policy_hides_empty_bar_by_default_and_always_shows_in_customize() {
        let mut settings = AppSettings::default();
        assert!(!is_bookmarks_bar_visible_for(false, &settings, false));
        assert!(is_bookmarks_bar_visible_for(false, &settings, true));
        assert!(is_bookmarks_bar_visible_for(true, &settings, false));

        settings.hide_bookmarks_bar_when_empty = false;
        assert!(is_bookmarks_bar_visible_for(false, &settings, false));

        settings.bookmarks_bar_visible = false;
        assert!(!is_bookmarks_bar_visible_for(false, &settings, true));
        assert!(!is_bookmarks_bar_visible_for(false, &settings, false));
        assert!(is_bookmarks_bar_visible_for(true, &settings, false));
    }

    #[test]
    fn dedicated_panel_collapses_when_hidden_while_shared_panel_stays_open() {
        let dedicated = ChromePanelConfig {
            id: "bookmarks-bar".to_string(),
            edge: PanelEdge::Top,
            auto_hide: false,
            items: vec![ToolbarItem::BookmarksBar],
            width_px: None,
            full_height: false,
        };
        let dedicated_with_spacer = ChromePanelConfig {
            id: "bookmarks-bar".to_string(),
            edge: PanelEdge::Top,
            auto_hide: false,
            items: vec![ToolbarItem::BookmarksBar, ToolbarItem::FlexibleSpacer],
            width_px: None,
            full_height: false,
        };
        let shared = ChromePanelConfig {
            id: "url-bar".to_string(),
            edge: PanelEdge::Top,
            auto_hide: false,
            items: vec![ToolbarItem::AddressBar, ToolbarItem::BookmarksBar],
            width_px: None,
            full_height: false,
        };

        assert!(should_collapse_panel_for_hidden_bookmarks_bar(
            &dedicated, false, false
        ));
        assert!(should_collapse_panel_for_hidden_bookmarks_bar(
            &dedicated_with_spacer,
            false,
            false
        ));
        assert!(!should_collapse_panel_for_hidden_bookmarks_bar(
            &dedicated, true, false
        ));
        assert!(!should_collapse_panel_for_hidden_bookmarks_bar(
            &dedicated, false, true
        ));
        assert!(!should_collapse_panel_for_hidden_bookmarks_bar(
            &shared, false, false
        ));
    }

    #[test]
    fn horizontal_overflow_computes_exact_prefix_with_overflow_button_budget() {
        // 3 items of 100px + 2*4px gaps = 308px -> all fit in 310px
        assert_eq!(
            compute_horizontal_bookmarks_visible_count(&[100.0, 100.0, 100.0], 310.0, 4.0, 26.0),
            3
        );
        // Available 260px -> budget after 26px overflow button = 234px; 2 items need 2*(100+4)=208px
        assert_eq!(
            compute_horizontal_bookmarks_visible_count(&[100.0, 100.0, 100.0], 260.0, 4.0, 26.0),
            2
        );
        // Very narrow 80px -> 0 items fit, all move to overflow
        assert_eq!(
            compute_horizontal_bookmarks_visible_count(&[100.0, 100.0], 80.0, 4.0, 26.0),
            0
        );
    }

    #[test]
    fn drag_hit_test_distinguishes_reorder_and_folder_drop_and_prevents_cycles() {
        let mut store = BookmarkStore::new();
        let b1 = store
            .add_bookmark(BookmarkId::ROOT, "One", "https://one.test", 1)
            .unwrap();
        let f1 = store.add_folder(BookmarkId::ROOT, "Folder", 2).unwrap();
        let b2 = store
            .add_bookmark(BookmarkId::ROOT, "Two", "https://two.test", 3)
            .unwrap();
        let ordered = vec![b1, f1, b2];
        let mut bounds_map = HashMap::new();
        bounds_map.insert(
            b1,
            (
                bounds(point(px(0.0), px(0.0)), size(px(80.0), px(26.0))),
                false,
            ),
        );
        bounds_map.insert(
            f1,
            (
                bounds(point(px(84.0), px(0.0)), size(px(80.0), px(26.0))),
                true,
            ),
        );
        bounds_map.insert(
            b2,
            (
                bounds(point(px(168.0), px(0.0)), size(px(80.0), px(26.0))),
                false,
            ),
        );

        // Dragging b1 onto middle of f1 -> IntoFolder(f1)
        assert_eq!(
            hit_test_bookmarks_bar_drag(
                b1,
                false,
                point(px(124.0), px(12.0)),
                false,
                &ordered,
                &bounds_map,
                &store,
            ),
            Some(BookmarkDropTarget::IntoFolder(f1))
        );
        // Dragging b1 onto right half of b2 -> After(b2)
        assert_eq!(
            hit_test_bookmarks_bar_drag(
                b1,
                false,
                point(px(230.0), px(12.0)),
                false,
                &ordered,
                &bounds_map,
                &store,
            ),
            Some(BookmarkDropTarget::After(b2))
        );
        // Dragging b1 right before f1 is a no-op (already immediately before f1) -> None
        assert_eq!(
            hit_test_bookmarks_bar_drag(
                b1,
                false,
                point(px(90.0), px(12.0)),
                false,
                &ordered,
                &bounds_map,
                &store,
            ),
            None
        );
    }

    fn open_test_bookmarks_bar_window(
        cx: &mut gpui::TestAppContext,
        store: BookmarkStore,
    ) -> (
        gpui::Entity<VetraWindow>,
        &mut gpui::VisualTestContext,
        PathBuf,
    ) {
        static TEST_DIR_COUNTER: std::sync::atomic::AtomicU64 =
            std::sync::atomic::AtomicU64::new(1);
        let dir = std::env::temp_dir().join(format!(
            "vetra-bbar-test-{}-{}",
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
            initial_urls: vec![InternalPage::NewTab.url().to_string()],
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
        vcx.simulate_resize(size(px(1100.0), px(720.0)));
        vcx.run_until_parked();
        (view, vcx, dir)
    }

    #[gpui::test]
    fn bookmarks_bar_click_navigates_shortcut_toggles_and_removed_widget_is_noop(
        cx: &mut gpui::TestAppContext,
    ) {
        let mut store = BookmarkStore::new();
        let b1 = store
            .add_bookmark(BookmarkId::ROOT, "Rust", "https://www.rust-lang.org", 1)
            .unwrap();
        let b2 = store
            .add_bookmark(BookmarkId::ROOT, "Docs", "https://docs.rs", 2)
            .unwrap();

        let (view, vcx, dir) = open_test_bookmarks_bar_window(cx, store);

        // Both bookmark pills must be rendered when non-empty and visible.
        assert_eq!(b1.0, 1);
        assert_eq!(b2.0, 2);
        let b1_bounds = vcx
            .debug_bounds("bbar-item-1")
            .expect("first bookmark pill must be visible on bookmarks bar");
        assert!(vcx.debug_bounds("bbar-item-2").is_some());

        // Real left-click gesture on first bookmark pill navigates active tab.
        let center = b1_bounds.center();
        vcx.simulate_mouse_move(center, None, gpui::Modifiers::default());
        vcx.simulate_mouse_down(center, gpui::MouseButton::Left, gpui::Modifiers::default());
        vcx.simulate_mouse_up(center, gpui::MouseButton::Left, gpui::Modifiers::default());
        vcx.run_until_parked();

        let active_url = view.read_with(vcx, |w, _| {
            w.state.active_tab().map_or_default(|t| t.url.clone())
        });
        assert_eq!(active_url, "https://www.rust-lang.org");

        // Ctrl+Shift+B toggles bookmarks_bar_visible off and back on.
        view.update(vcx, |w, cx| {
            w.toggle_bookmarks_bar(cx);
        });
        vcx.run_until_parked();
        view.read_with(vcx, |w, _| {
            assert!(!w.settings.bookmarks_bar_visible);
            assert!(!w.is_bookmarks_bar_currently_visible());
        });

        view.update(vcx, |w, cx| {
            w.toggle_bookmarks_bar(cx);
        });
        vcx.run_until_parked();
        view.read_with(vcx, |w, _| {
            assert!(w.settings.bookmarks_bar_visible);
            assert!(w.is_bookmarks_bar_currently_visible());
        });

        // Removing BookmarksBar from all panels makes Ctrl+Shift+B a strict no-op (no auto-creation).
        view.update(vcx, |w, cx| {
            w.settings
                .panels
                .retain(|p| !p.items.contains(&ToolbarItem::BookmarksBar));
            let panel_count_before = w.settings.panels.len();
            let visible_before = w.settings.bookmarks_bar_visible;
            w.toggle_bookmarks_bar(cx);
            assert_eq!(w.settings.panels.len(), panel_count_before);
            assert_eq!(w.settings.bookmarks_bar_visible, visible_before);
            assert!(!w.settings.contains_toolbar_item(ToolbarItem::BookmarksBar));
        });
        let _ = std::fs::remove_dir_all(dir);
    }

    #[gpui::test]
    fn bookmarks_bar_pointer_drag_reorders_items_in_store(cx: &mut gpui::TestAppContext) {
        let mut store = BookmarkStore::new();
        let b1 = store
            .add_bookmark(BookmarkId::ROOT, "Alpha", "https://alpha.test", 1)
            .unwrap();
        let b2 = store
            .add_bookmark(BookmarkId::ROOT, "Beta", "https://beta.test", 2)
            .unwrap();
        let b3 = store
            .add_bookmark(BookmarkId::ROOT, "Gamma", "https://gamma.test", 3)
            .unwrap();

        let (view, vcx, dir) = open_test_bookmarks_bar_window(cx, store);
        assert_eq!(b1.0, 1);
        assert_eq!(b3.0, 3);
        let b1_bounds = vcx.debug_bounds("bbar-item-1").expect("b1 visible");
        let b3_bounds = vcx.debug_bounds("bbar-item-3").expect("b3 visible");

        let start = b1_bounds.center();
        let drop_pt = point(
            b3_bounds.origin.x + b3_bounds.size.width - px(4.0),
            b3_bounds.center().y,
        );
        vcx.simulate_mouse_down(start, gpui::MouseButton::Left, gpui::Modifiers::default());
        vcx.simulate_mouse_move(
            drop_pt,
            Some(gpui::MouseButton::Left),
            gpui::Modifiers::default(),
        );
        vcx.simulate_mouse_up(drop_pt, gpui::MouseButton::Left, gpui::Modifiers::default());
        vcx.run_until_parked();

        let ids: Vec<BookmarkId> = view.read_with(vcx, |w, _| {
            let guard = w.shared_bookmarks.lock().unwrap();
            guard
                .store
                .children_of(BookmarkId::ROOT)
                .into_iter()
                .map(|n| n.id)
                .collect()
        });
        assert_eq!(ids, vec![b2, b3, b1]);
        let _ = std::fs::remove_dir_all(dir);
    }

    fn step_animation_frames(
        view: &gpui::Entity<VetraWindow>,
        vcx: &mut gpui::VisualTestContext,
        frames: usize,
        step_ms: u64,
    ) {
        for _ in 0..frames {
            std::thread::sleep(Duration::from_millis(step_ms));
            view.update(vcx, |_, cx| cx.notify());
            vcx.run_until_parked();
        }
    }

    #[gpui::test]
    fn dedicated_side_panel_bookmarks_bar_slides_smoothly_and_hides_chrome_cleanly(
        cx: &mut gpui::TestAppContext,
    ) {
        let mut store = BookmarkStore::new();
        store
            .add_bookmark(BookmarkId::ROOT, "Rust", "https://www.rust-lang.org", 1)
            .unwrap();
        let (view, vcx, dir) = open_test_bookmarks_bar_window(cx, store);

        view.update(vcx, |w, cx| {
            w.settings.animations = true;
            if let Some(p) = w.settings.panel_by_id_mut("bookmarks-bar") {
                p.edge = PanelEdge::Left;
                p.auto_hide = false;
                p.set_width_px(220);
            }
            cx.notify();
        });
        vcx.run_until_parked();
        step_animation_frames(&view, vcx, 25, 20);

        let expanded_right_x = view
            .read_with(vcx, |w, _| *w.chrome_metrics.left_chrome_right_x.borrow())
            .expect("dedicated left bookmarks panel must report width when visible");
        assert!(
            expanded_right_x >= 215.0,
            "expected expanded side panel width >= 215px, got {expanded_right_x}"
        );

        // Toggle hidden: mid-animation width must smoothly shrink instead of staying frozen at 220px.
        view.update(vcx, |w, cx| {
            w.toggle_bookmarks_bar(cx);
        });
        vcx.run_until_parked();
        let mut saw_mid_width = false;
        for _ in 0..30 {
            std::thread::sleep(Duration::from_millis(20));
            view.update(vcx, |_, cx| cx.notify());
            vcx.run_until_parked();
            let cur_x = view
                .read_with(vcx, |w, _| *w.chrome_metrics.left_chrome_right_x.borrow())
                .unwrap_or(0.0);
            if cur_x > 10.0 && cur_x < expanded_right_x - 15.0 {
                saw_mid_width = true;
            }
            if cur_x <= 0.5 {
                break;
            }
        }
        assert!(
            saw_mid_width,
            "expected dedicated side panel to pass through intermediate widths while sliding closed"
        );

        // Once settled closed, no empty #chrome-left border strip may remain.
        step_animation_frames(&view, vcx, 10, 20);
        let closed_right_x =
            view.read_with(vcx, |w, _| *w.chrome_metrics.left_chrome_right_x.borrow());
        assert!(
            closed_right_x.is_none(),
            "expected no leftover #chrome-left container when hidden, got {closed_right_x:?}"
        );

        let _ = std::fs::remove_dir_all(dir);
    }

    #[gpui::test]
    fn auto_hide_dedicated_side_panel_bookmarks_bar_hides_rail_smoothly(
        cx: &mut gpui::TestAppContext,
    ) {
        let mut store = BookmarkStore::new();
        store
            .add_bookmark(BookmarkId::ROOT, "Rust", "https://www.rust-lang.org", 1)
            .unwrap();
        let (view, vcx, dir) = open_test_bookmarks_bar_window(cx, store);

        view.update(vcx, |w, cx| {
            w.settings.animations = true;
            if let Some(p) = w.settings.panel_by_id_mut("bookmarks-bar") {
                p.edge = PanelEdge::Left;
                p.auto_hide = true;
                p.set_width_px(220);
            }
            cx.notify();
        });
        vcx.run_until_parked();
        step_animation_frames(&view, vcx, 20, 20);

        let rail_right_x = view
            .read_with(vcx, |w, _| *w.chrome_metrics.left_chrome_right_x.borrow())
            .expect("auto-hide left bookmarks rail must be visible while enabled");
        assert!(
            (45.0..=55.0).contains(&rail_right_x),
            "expected ~50px collapsed rail width, got {rail_right_x}"
        );

        // Hiding the bookmarks bar must smoothly slide the 50px rail out to 0px and unmount it.
        view.update(vcx, |w, cx| {
            w.toggle_bookmarks_bar(cx);
        });
        vcx.run_until_parked();
        let mut saw_mid_rail = false;
        for _ in 0..30 {
            std::thread::sleep(Duration::from_millis(20));
            view.update(vcx, |_, cx| cx.notify());
            vcx.run_until_parked();
            let cur_x = view
                .read_with(vcx, |w, _| *w.chrome_metrics.left_chrome_right_x.borrow())
                .unwrap_or(0.0);
            if cur_x > 2.0 && cur_x < rail_right_x - 3.0 {
                saw_mid_rail = true;
            }
            if cur_x <= 0.5 {
                break;
            }
        }
        assert!(
            saw_mid_rail,
            "expected auto-hide rail to pass through intermediate widths while sliding closed"
        );

        step_animation_frames(&view, vcx, 10, 20);
        let closed_right_x =
            view.read_with(vcx, |w, _| *w.chrome_metrics.left_chrome_right_x.borrow());
        assert!(
            closed_right_x.is_none(),
            "expected auto-hide rail to hide completely when bookmarks bar is off, got {closed_right_x:?}"
        );

        let _ = std::fs::remove_dir_all(dir);
    }

    #[gpui::test]
    fn shared_side_panel_bookmarks_bar_measures_and_collapses_smoothly(
        cx: &mut gpui::TestAppContext,
    ) {
        let mut store = BookmarkStore::new();
        store
            .add_bookmark(BookmarkId::ROOT, "Alpha", "https://alpha.test", 1)
            .unwrap();
        store
            .add_bookmark(BookmarkId::ROOT, "Beta", "https://beta.test", 2)
            .unwrap();
        store
            .add_bookmark(BookmarkId::ROOT, "Gamma", "https://gamma.test", 3)
            .unwrap();
        let (view, vcx, dir) = open_test_bookmarks_bar_window(cx, store);

        view.update(vcx, |w, cx| {
            w.settings.animations = true;
            w.settings
                .panels
                .retain(|p| p.id != "bookmarks-bar" && p.id != "tab-bar");
            w.settings.panels.push(vetra_core::ChromePanelConfig {
                id: "left-shared".to_string(),
                edge: PanelEdge::Left,
                items: vec![ToolbarItem::BookmarksBar, ToolbarItem::TabStrip],
                auto_hide: false,
                width_px: Some(220),
                full_height: false,
            });
            cx.notify();
        });
        vcx.run_until_parked();
        step_animation_frames(&view, vcx, 25, 20);

        let expanded_bar_h = view
            .read_with(vcx, |w, _| {
                w.bookmarks_bar
                    .bar_bounds
                    .borrow()
                    .map(|b| f32::from(b.size.height))
            })
            .unwrap_or(0.0);
        assert!(
            expanded_bar_h >= 60.0,
            "expected shared side panel bookmarks bar to show all 3 pills (>= 60px), got {expanded_bar_h}"
        );
        assert!(vcx.debug_bounds("bbar-item-1").is_some());

        // Toggle hidden: item stays mounted during the collapse animation, then unmounts cleanly.
        view.update(vcx, |w, cx| {
            w.toggle_bookmarks_bar(cx);
        });
        vcx.run_until_parked();
        step_animation_frames(&view, vcx, 2, 20);
        assert!(
            vcx.debug_bounds("bbar-item-1").is_some(),
            "shared side panel bookmarks bar must animate out instead of disappearing on frame 1"
        );
        step_animation_frames(&view, vcx, 35, 20);

        // Bookmarks bar collapses while the shared left side panel remains visible for TabStrip.
        assert!(vcx.debug_bounds("bbar-item-1").is_none());
        let left_x = view
            .read_with(vcx, |w, _| *w.chrome_metrics.left_chrome_right_x.borrow())
            .expect("shared side panel must stay visible for TabStrip");
        assert!(left_x >= 215.0);

        let _ = std::fs::remove_dir_all(dir);
    }

    #[gpui::test]
    fn clicking_left_side_of_wide_vertical_folder_with_1px_wiggle_does_not_trigger_drag(
        cx: &mut gpui::TestAppContext,
    ) {
        let mut store = BookmarkStore::new();
        let folder = store.add_folder(BookmarkId::ROOT, "Test", 1).unwrap();
        store
            .add_bookmark(folder, "Child", "https://child.test", 2)
            .unwrap();
        let (view, vcx, dir) = open_test_bookmarks_bar_window(cx, store);

        view.update(vcx, |w, cx| {
            w.settings.animations = false;
            if let Some(p) = w.settings.panel_by_id_mut("bookmarks-bar") {
                p.edge = PanelEdge::Right;
                p.auto_hide = false;
                p.set_width_px(220);
            }
            cx.notify();
        });
        vcx.run_until_parked();

        assert_eq!(folder.0, 1);
        let b = vcx
            .debug_bounds("bbar-item-1")
            .expect("vertical folder pill must be rendered");
        // Click near the left edge of the 220px-wide pill (far from its horizontal center)
        // and move by just 1px — must NOT cross the drag threshold.
        let press_pt = point(b.origin.x + px(16.0), b.center().y);
        let wiggle_pt = point(press_pt.x + px(1.0), press_pt.y);
        vcx.simulate_mouse_down(
            press_pt,
            gpui::MouseButton::Left,
            gpui::Modifiers::default(),
        );
        vcx.simulate_mouse_move(
            wiggle_pt,
            Some(gpui::MouseButton::Left),
            gpui::Modifiers::default(),
        );

        let drag_active = view.read_with(vcx, |w, _| {
            w.bookmarks_bar.drag.as_ref().is_some_and(|d| d.active)
        });
        assert!(
            !drag_active,
            "1px pointer wiggle on left side of wide pill must not activate drag"
        );
        vcx.simulate_mouse_up(
            wiggle_pt,
            gpui::MouseButton::Left,
            gpui::Modifiers::default(),
        );
        vcx.run_until_parked();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[gpui::test]
    fn vertical_bookmarks_bar_expands_folder_inline_as_tree_instead_of_popup(
        cx: &mut gpui::TestAppContext,
    ) {
        let mut store = BookmarkStore::new();
        let folder = store.add_folder(BookmarkId::ROOT, "Work", 1).unwrap();
        let child = store
            .add_bookmark(folder, "Rust", "https://www.rust-lang.org", 2)
            .unwrap();
        let (view, vcx, dir) = open_test_bookmarks_bar_window(cx, store);

        view.update(vcx, |w, cx| {
            w.settings.animations = true;
            if let Some(p) = w.settings.panel_by_id_mut("bookmarks-bar") {
                p.edge = PanelEdge::Right;
                p.auto_hide = false;
                p.set_width_px(220);
            }
            cx.notify();
        });
        vcx.run_until_parked();
        step_animation_frames(&view, vcx, 20, 20);

        assert_eq!(folder.0, 1);
        assert_eq!(child.0, 2);
        assert!(vcx.debug_bounds("bbar-item-1").is_some());
        assert!(vcx.debug_bounds("bbar-item-2").is_none());

        // Click folder: must expand inline as a tree without opening a popup window.
        let click_pt = vcx.debug_bounds("bbar-item-1").unwrap().center();
        vcx.simulate_mouse_down(
            click_pt,
            gpui::MouseButton::Left,
            gpui::Modifiers::default(),
        );
        vcx.simulate_mouse_up(
            click_pt,
            gpui::MouseButton::Left,
            gpui::Modifiers::default(),
        );
        vcx.run_until_parked();
        step_animation_frames(&view, vcx, 20, 20);

        assert!(
            !view.read_with(vcx, VetraWindow::is_bookmarks_bar_menu_open),
            "expanded vertical bookmarks bar must not open a popup menu for folders"
        );
        let child_b = vcx
            .debug_bounds("bbar-item-2")
            .expect("clicking folder in vertical bookmarks bar must reveal child inline");
        assert!(
            f32::from(child_b.size.height) >= 20.0,
            "inline child bookmark row must have standard height, got {:?}",
            child_b.size.height
        );

        // Clicking the child bookmark opens its URL.
        vcx.simulate_mouse_down(
            child_b.center(),
            gpui::MouseButton::Left,
            gpui::Modifiers::default(),
        );
        vcx.simulate_mouse_up(
            child_b.center(),
            gpui::MouseButton::Left,
            gpui::Modifiers::default(),
        );
        vcx.run_until_parked();
        let active_url = view.read_with(vcx, |w, _| {
            w.state.active_tab().map_or_default(|t| t.url.clone())
        });
        assert_eq!(active_url, "https://www.rust-lang.org");

        // Clicking the folder again collapses it smoothly and unmounts the child after settling.
        let click_pt = vcx.debug_bounds("bbar-item-1").unwrap().center();
        vcx.simulate_mouse_down(
            click_pt,
            gpui::MouseButton::Left,
            gpui::Modifiers::default(),
        );
        vcx.simulate_mouse_up(
            click_pt,
            gpui::MouseButton::Left,
            gpui::Modifiers::default(),
        );
        vcx.run_until_parked();
        step_animation_frames(&view, vcx, 30, 20);
        assert!(
            vcx.debug_bounds("bbar-item-2").is_none(),
            "collapsing folder in vertical bookmarks bar must hide child after animation settles"
        );

        let _ = std::fs::remove_dir_all(dir);
    }

    #[gpui::test]
    fn auto_hide_side_panel_delays_collapse_when_cursor_leaves(cx: &mut gpui::TestAppContext) {
        let mut store = BookmarkStore::new();
        store
            .add_bookmark(BookmarkId::ROOT, "Rust", "https://www.rust-lang.org", 1)
            .unwrap();
        let (view, vcx, dir) = open_test_bookmarks_bar_window(cx, store);

        view.update(vcx, |w, cx| {
            w.settings.animations = true;
            if let Some(p) = w.settings.panel_by_id_mut("bookmarks-bar") {
                p.edge = PanelEdge::Left;
                p.auto_hide = true;
                p.set_width_px(220);
            }
            w.state.set_panel_visible("bookmarks-bar", false);
            w.chrome_metrics.pointer_near_left = true;
            cx.notify();
        });
        vcx.run_until_parked();
        step_animation_frames(&view, vcx, 25, 20);

        let open_phase = view.read_with(vcx, |w, _| {
            w.chrome_metrics
                .panel_slides
                .get("bookmarks-bar")
                .map_or(0.0, crate::motion::TabBarSlideState::phase)
        });
        assert!(
            open_phase > 0.9,
            "expected auto-hide side panel to expand after hover dwell, got phase={open_phase}"
        );

        // Move cursor away: panel must stay open during the 100ms collapse dwell pause.
        view.update(vcx, |w, cx| {
            w.chrome_metrics.pointer_near_left = false;
            cx.notify();
        });
        vcx.run_until_parked();
        step_animation_frames(&view, vcx, 2, 20);
        let during_pause_phase = view.read_with(vcx, |w, _| {
            w.chrome_metrics
                .panel_slides
                .get("bookmarks-bar")
                .map_or(0.0, crate::motion::TabBarSlideState::phase)
        });
        assert!(
            during_pause_phase > 0.95,
            "panel must wait for collapse dwell pause instead of collapsing immediately, got phase={during_pause_phase}"
        );

        // After the 100ms pause + slide duration, panel must collapse cleanly.
        step_animation_frames(&view, vcx, 30, 20);
        let closed_phase = view.read_with(vcx, |w, _| {
            w.chrome_metrics
                .panel_slides
                .get("bookmarks-bar")
                .map_or(1.0, crate::motion::TabBarSlideState::phase)
        });
        assert!(
            closed_phase < 0.05,
            "panel must collapse once collapse dwell pause elapses, got phase={closed_phase}"
        );

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn root_menu_local_origin_opens_to_side_for_vertical_rails_and_above_for_bottom() {
        let anchor_b = bounds(point(px(10.0), px(120.0)), size(px(34.0), px(24.0)));
        let (lx, ly) = compute_bookmarks_bar_root_menu_local_origin(
            PanelEdge::Left,
            BookmarksBarRootAnchor::Folder(BookmarkId(1)),
            anchor_b,
            200.0,
            100.0,
            8.0,
        );
        assert!((lx - (10.0 + 34.0 + BOOKMARKS_BAR_MENU_GAP_PX)).abs() < 0.01);
        assert!((ly - 120.0).abs() < 0.01);

        let right_b = bounds(point(px(950.0), px(120.0)), size(px(34.0), px(24.0)));
        let (rx, ry) = compute_bookmarks_bar_root_menu_local_origin(
            PanelEdge::Right,
            BookmarksBarRootAnchor::Folder(BookmarkId(1)),
            right_b,
            200.0,
            100.0,
            8.0,
        );
        assert!((rx - (950.0 - 200.0 - BOOKMARKS_BAR_MENU_GAP_PX)).abs() < 0.01);
        assert!((ry - 120.0).abs() < 0.01);

        let bottom_b = bounds(point(px(80.0), px(700.0)), size(px(90.0), px(24.0)));
        let (bx, by) = compute_bookmarks_bar_root_menu_local_origin(
            PanelEdge::Bottom,
            BookmarksBarRootAnchor::Folder(BookmarkId(1)),
            bottom_b,
            200.0,
            100.0,
            8.0,
        );
        assert!(((bx + BOOKMARKS_BAR_MENU_LEADING_ICON_OFFSET_X_PX) - (80.0 + 8.0)).abs() < 0.01);
        assert!((by - (700.0 - 100.0 - BOOKMARKS_BAR_MENU_GAP_PX)).abs() < 0.01);
    }

    #[gpui::test]
    fn bookmarks_bar_context_menu_from_side_panel_overlay_enters_customize_mode(
        cx: &mut gpui::TestAppContext,
    ) {
        let mut store = BookmarkStore::new();
        store
            .add_bookmark(BookmarkId::ROOT, "Google", "https://google.com", 1)
            .unwrap();
        let (view, dir) = {
            let (view, vcx, dir) = open_test_bookmarks_bar_window(cx, store);
            view.update(vcx, |w, cx| {
                w.settings.animations = false;
                if let Some(p) = w.settings.panel_by_id_mut("bookmarks-bar") {
                    p.edge = PanelEdge::Right;
                    p.auto_hide = true;
                    p.set_width_px(220);
                }
                w.state.set_panel_visible("bookmarks-bar", false);
                w.chrome_metrics.pointer_near_right = true;
                cx.notify();
            });
            vcx.run_until_parked();
            (view, dir)
        };

        // Open a real SidePanelOverlayView window (whose WindowHandle is NOT VetraWindow),
        // matching live auto-hide side panels, and open the bookmarks bar context menu from it.
        {
            let parent_entity = view.clone();
            let (_overlay_view, overlay_vcx) = cx.add_window_view(move |_win, cx| {
                super::render_viewport::SidePanelOverlayView::new(
                    parent_entity,
                    PanelEdge::Right,
                    cx,
                )
            });
            overlay_vcx.simulate_resize(size(px(236.0), px(640.0)));
            overlay_vcx.run_until_parked();

            overlay_vcx.update(|overlay_win, app| {
                view.update(app, |w, cx| {
                    w.open_bookmarks_bar_context_menu(
                        BookmarksBarContextTarget::Bar {
                            folder_id: BookmarkId::ROOT,
                        },
                        point(px(120.0), px(300.0)),
                        overlay_win,
                        cx,
                    );
                });
            });
            overlay_vcx.run_until_parked();
        }
        cx.run_until_parked();

        let menu_handle = cx
            .read_entity(&view, |w, _| w.bookmarks_bar.context_menu.window)
            .expect("context menu popup window must open from SidePanelOverlayView");
        {
            let mut menu_vcx = gpui::VisualTestContext::from_window(menu_handle.into(), cx);
            menu_vcx.run_until_parked();

            let customize_bounds = menu_vcx
                .debug_bounds("bbar-ctx-customize")
                .expect("Customize interface row must be present in bookmarks bar context menu");
            let click_pt = customize_bounds.center();
            menu_vcx.simulate_mouse_down(
                click_pt,
                gpui::MouseButton::Left,
                gpui::Modifiers::default(),
            );
            menu_vcx.simulate_mouse_up(
                click_pt,
                gpui::MouseButton::Left,
                gpui::Modifiers::default(),
            );
            menu_vcx.run_until_parked();
        }
        cx.run_until_parked();

        let customize_active = cx.read_entity(&view, |w, _| w.toolbar.customize_active);
        assert!(
            customize_active,
            "clicking 'Customize interface' in a context menu opened from SidePanelOverlayView must enter customize mode"
        );

        let _ = std::fs::remove_dir_all(dir);
    }

    #[gpui::test]
    fn single_click_on_empty_bar_window_or_open_folder_pill_closes_folder_popup(
        cx: &mut gpui::TestAppContext,
    ) {
        let click_at = |vcx: &mut gpui::VisualTestContext, pt: Point<Pixels>| {
            vcx.simulate_mouse_down(pt, gpui::MouseButton::Left, gpui::Modifiers::default());
            vcx.simulate_mouse_up(pt, gpui::MouseButton::Left, gpui::Modifiers::default());
            vcx.run_until_parked();
        };

        let mut store = BookmarkStore::new();
        let folder_id = store.add_folder(BookmarkId::ROOT, "Test", 1).unwrap();
        store
            .add_bookmark(folder_id, "Popup Block Test", "https://example.com", 2)
            .unwrap();
        store
            .add_bookmark(BookmarkId::ROOT, "Google", "https://google.com", 3)
            .unwrap();

        let (view, vcx, dir) = open_test_bookmarks_bar_window(cx, store);
        view.update(vcx, |w, cx| {
            w.settings.animations = false;
            cx.notify();
        });
        vcx.run_until_parked();

        let folder_bounds = view
            .read_with(vcx, |w, _| {
                w.bookmarks_bar
                    .item_bounds
                    .borrow()
                    .get(&folder_id)
                    .copied()
            })
            .expect("folder pill must be rendered on the bookmarks bar");
        let bar_bounds = view
            .read_with(vcx, |w, _| *w.bookmarks_bar.bar_bounds.borrow())
            .expect("bookmarks bar bounds must be measured");

        // 1. Click folder pill to open its dropdown popup.
        click_at(vcx, folder_bounds.center());
        assert!(
            view.read_with(vcx, VetraWindow::is_bookmarks_bar_menu_open),
            "clicking folder pill must open its popup menu"
        );

        // 2. Single-click empty space on the bookmarks bar to the right of all pills: must close.
        let empty_bar_pt = point(
            bar_bounds.origin.x + bar_bounds.size.width - px(24.0),
            bar_bounds.center().y,
        );
        click_at(vcx, empty_bar_pt);
        assert!(
            !view.read_with(vcx, VetraWindow::is_bookmarks_bar_menu_open),
            "single-clicking empty space on the bookmarks bar must close the open folder popup"
        );

        // 3. Reopen folder popup, then single-click empty viewport/window area below chrome.
        click_at(vcx, folder_bounds.center());
        assert!(view.read_with(vcx, VetraWindow::is_bookmarks_bar_menu_open));

        let viewport_pt = point(bar_bounds.center().x, bar_bounds.bottom() + px(80.0));
        click_at(vcx, viewport_pt);
        assert!(
            !view.read_with(vcx, VetraWindow::is_bookmarks_bar_menu_open),
            "single-clicking inside the window below chrome must close the open folder popup"
        );

        // 4. Reopen folder popup, then press & release on the open folder pill itself:
        //    must close immediately on mouse-down and stay closed after mouse-up.
        click_at(vcx, folder_bounds.center());
        assert!(view.read_with(vcx, VetraWindow::is_bookmarks_bar_menu_open));

        vcx.simulate_mouse_down(
            folder_bounds.center(),
            gpui::MouseButton::Left,
            gpui::Modifiers::default(),
        );
        vcx.run_until_parked();
        assert!(
            !view.read_with(vcx, VetraWindow::is_bookmarks_bar_menu_open),
            "pressing the open folder pill must close its popup immediately on mouse-down"
        );
        vcx.simulate_mouse_up(
            folder_bounds.center(),
            gpui::MouseButton::Left,
            gpui::Modifiers::default(),
        );
        vcx.run_until_parked();
        assert!(
            !view.read_with(vcx, VetraWindow::is_bookmarks_bar_menu_open),
            "releasing the mouse after closing the open folder pill must not reopen it"
        );

        let _ = std::fs::remove_dir_all(dir);
    }

    #[gpui::test]
    fn bookmarks_bar_pill_recorded_bounds_match_outer_border_box(cx: &mut gpui::TestAppContext) {
        let mut store = BookmarkStore::new();
        let folder_id = store.add_folder(BookmarkId::ROOT, "Test", 1).unwrap();
        assert_eq!(folder_id, BookmarkId(1));
        let (view, vcx, dir) = open_test_bookmarks_bar_window(cx, store);

        let outer = vcx
            .debug_bounds("bbar-item-1")
            .expect("folder pill outer bounds must be present");
        let recorded = view.read_with(vcx, |w, _| {
            w.bookmarks_bar
                .item_bounds
                .borrow()
                .get(&folder_id)
                .copied()
                .expect("folder pill bounds must be recorded")
        });

        assert!(
            (f32::from(recorded.origin.x) - f32::from(outer.origin.x)).abs() < 0.01,
            "recorded origin.x ({:?}) must match outer border-box ({:?})",
            recorded.origin.x,
            outer.origin.x
        );
        assert!(
            (f32::from(recorded.origin.y) - f32::from(outer.origin.y)).abs() < 0.01,
            "recorded origin.y ({:?}) must match outer border-box ({:?})",
            recorded.origin.y,
            outer.origin.y
        );
        assert!(
            (f32::from(recorded.size.width) - f32::from(outer.size.width)).abs() < 0.01,
            "recorded width ({:?}) must match outer border-box ({:?})",
            recorded.size.width,
            outer.size.width
        );
        assert!(
            (f32::from(recorded.size.height) - f32::from(outer.size.height)).abs() < 0.01,
            "recorded height ({:?}) must match outer border-box ({:?})",
            recorded.size.height,
            outer.size.height
        );

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn root_menu_local_origin_aligns_popup_leading_icon_with_folder_pill_icon() {
        let folder_b = bounds(point(px(80.0), px(72.0)), size(px(90.0), px(24.0)));
        // Default `.bookmark-item`: 1px border + 7px left padding = 8px to leading icon.
        let (top_x, top_y) = compute_bookmarks_bar_root_menu_local_origin(
            PanelEdge::Top,
            BookmarksBarRootAnchor::Folder(BookmarkId(1)),
            folder_b,
            200.0,
            100.0,
            8.0,
        );
        assert!(
            ((top_x + BOOKMARKS_BAR_MENU_LEADING_ICON_OFFSET_X_PX) - (80.0 + 8.0)).abs() < 0.01,
            "top folder popup icon x ({}) must match folder pill icon x ({})",
            top_x + BOOKMARKS_BAR_MENU_LEADING_ICON_OFFSET_X_PX,
            80.0 + 8.0
        );
        assert!((top_y - (72.0 + 24.0 + BOOKMARKS_BAR_MENU_GAP_PX)).abs() < 0.01);

        // IconOnly horizontal pill: 28px wide with 14px centered icon -> 7px to leading icon.
        let icon_only_b = bounds(point(px(40.0), px(72.0)), size(px(28.0), px(24.0)));
        let (icon_only_x, _) = compute_bookmarks_bar_root_menu_local_origin(
            PanelEdge::Top,
            BookmarksBarRootAnchor::Folder(BookmarkId(2)),
            icon_only_b,
            200.0,
            100.0,
            7.0,
        );
        assert!(
            ((icon_only_x + BOOKMARKS_BAR_MENU_LEADING_ICON_OFFSET_X_PX) - (40.0 + 7.0)).abs()
                < 0.01
        );

        // Overflow button remains right-aligned to the outer right border of the `»` pill.
        let overflow_b = bounds(point(px(500.0), px(72.0)), size(px(26.0), px(24.0)));
        let (ov_x, _) = compute_bookmarks_bar_root_menu_local_origin(
            PanelEdge::Top,
            BookmarksBarRootAnchor::Overflow,
            overflow_b,
            200.0,
            100.0,
            8.0,
        );
        assert!((ov_x - (500.0 + 26.0 - 200.0)).abs() < 0.01);
    }
}
