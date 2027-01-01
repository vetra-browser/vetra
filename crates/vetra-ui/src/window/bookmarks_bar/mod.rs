mod context_menu;
mod drag;
mod menus;
#[cfg(test)]
mod tests;

use super::menus::ScreenAreaPx;
use super::*;
use crate::dialogs::{
    BOOKMARKS_BAR_MENU_GAP_PX, BOOKMARKS_BAR_MENU_LEADING_ICON_OFFSET_X_PX,
    BookmarksBarContextMenuView, BookmarksBarContextTarget, BookmarksBarMenuView,
};
use vetra_core::{
    AppSettings, BookmarkId, BookmarkNode, BookmarkStore, BookmarksBarDisplayMode,
    ChromePanelConfig, ToolbarItem,
};

pub(in crate::window) const BOOKMARKS_BAR_DRAG_THRESHOLD_PX: f32 = 5.0;
pub(in crate::window) const BOOKMARKS_BAR_ITEM_GAP_PX: f32 = 4.0;
pub(in crate::window) const BOOKMARKS_BAR_ICON_SIZE_PX: f32 = 14.0;
pub(in crate::window) const BOOKMARKS_BAR_PILL_PAD_X_PX: f32 = 7.0;
pub(in crate::window) const BOOKMARKS_BAR_OVERFLOW_BTN_WIDTH_PX: f32 = 26.0;
pub(in crate::window) const BOOKMARKS_BAR_ITEM_MAX_WIDTH_PX: f32 = 152.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::window) enum BookmarksBarRootAnchor {
    Folder(BookmarkId),
    Overflow,
}

pub(in crate::window) struct BookmarksBarMenuSlot {
    pub(in crate::window) depth: usize,
    pub(in crate::window) opening: bool,
    pub(in crate::window) open_gen: u64,
    pub(in crate::window) window: Option<WindowHandle<BookmarksBarMenuView>>,
    pub(in crate::window) hwnd: usize,
    pub(in crate::window) rect_px: Option<(i32, i32, i32, i32, f32)>,
    pub(in crate::window) area_px: Option<ScreenAreaPx>,
    pub(in crate::window) open_subfolder_id: Option<BookmarkId>,
}

pub(in crate::window) struct ClosingBookmarksBarMenuSlot {
    pub(in crate::window) window: WindowHandle<BookmarksBarMenuView>,
    pub(in crate::window) hwnd: usize,
}

#[derive(Default)]
pub(in crate::window) struct BookmarksBarContextMenuSlot {
    pub(in crate::window) opening: bool,
    pub(in crate::window) open_gen: u64,
    pub(in crate::window) window: Option<WindowHandle<BookmarksBarContextMenuView>>,
    pub(in crate::window) closing_window: Option<WindowHandle<BookmarksBarContextMenuView>>,
    pub(in crate::window) hwnd: usize,
    pub(in crate::window) closing_hwnd: usize,
}

#[derive(Debug, Clone)]
pub(in crate::window) struct BookmarksBarDragState {
    pub(in crate::window) dragged_id: BookmarkId,
    pub(in crate::window) dragged_is_folder: bool,
    pub(in crate::window) is_vertical: bool,
    pub(in crate::window) start_local: Point<Pixels>,
    pub(in crate::window) start_screen: (i32, i32),
    pub(in crate::window) active: bool,
    pub(in crate::window) drop_target: Option<BookmarkDropTarget>,
    pub(in crate::window) resting_bounds: HashMap<BookmarkId, (Bounds<Pixels>, bool)>,
    pub(in crate::window) ordered_ids: Vec<BookmarkId>,
}

pub(in crate::window) struct BookmarksBarUiState {
    pub(in crate::window) container_width_px: Rc<Cell<f32>>,
    pub(in crate::window) vertical_scroll: ScrollHandle,
    pub(in crate::window) vertical_smooth_scroll: SmoothScrollHandle,
    pub(in crate::window) item_bounds: Rc<RefCell<HashMap<BookmarkId, Bounds<Pixels>>>>,
    pub(in crate::window) overflow_btn_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    pub(in crate::window) bar_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    pub(in crate::window) expanded_folders: HashSet<BookmarkId>,
    pub(in crate::window) closing_tree_folders: Rc<RefCell<HashSet<BookmarkId>>>,
    pub(in crate::window) menu_stack: Vec<BookmarksBarMenuSlot>,
    pub(in crate::window) closing_menus: Vec<ClosingBookmarksBarMenuSlot>,
    pub(in crate::window) active_root_anchor: Option<BookmarksBarRootAnchor>,
    pub(in crate::window) root_menu_closed_at: Option<(BookmarksBarRootAnchor, Instant)>,
    pub(in crate::window) suppress_next_click_anchor: Option<BookmarksBarRootAnchor>,
    pub(in crate::window) next_menu_gen: u64,
    pub(in crate::window) context_menu: BookmarksBarContextMenuSlot,
    pub(in crate::window) right_pressed_target: Option<BookmarksBarContextTarget>,
    pub(in crate::window) middle_pressed_bookmark: Option<(BookmarkId, String)>,
    pub(in crate::window) drag: Option<BookmarksBarDragState>,
    pub(in crate::window) drag_generation: u64,
    pub(in crate::window) slide_offsets: HashMap<BookmarkId, ToolbarSlideOffset>,
    pub(in crate::window) slide_last_step: Option<Instant>,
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

pub(super) struct BookmarksBarMenuAttach {
    pub(super) depth: usize,
    pub(super) open_gen: u64,
    pub(super) popup_w: f32,
    pub(super) popup_h: f32,
    pub(super) fallback_x: f32,
    pub(super) fallback_y: f32,
    pub(super) anchor_screen_px: Option<(i32, i32)>,
    pub(super) submenu_parent_rect: Option<(i32, i32, i32, i32, f32)>,
    pub(super) submenu_row_top_y: f32,
    pub(super) area_px: ScreenAreaPx,
    pub(super) animations_enabled: bool,
    pub(super) bg_test: bool,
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

pub(super) fn compute_bookmarks_bar_root_menu_local_origin(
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

impl VetraWindow {
    pub(in crate::window) fn resolved_bookmarks_bar_folder_id(&self) -> BookmarkId {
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

    pub(in crate::window) fn bookmarks_bar_items(&self) -> Vec<BookmarkNode> {
        let folder_id = self.resolved_bookmarks_bar_folder_id();
        self.bookmarks_bar_children_of(folder_id)
    }

    pub(in crate::window) fn bookmarks_bar_children_of(
        &self,
        folder_id: BookmarkId,
    ) -> Vec<BookmarkNode> {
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

    pub(in crate::window) fn bookmarks_bar_visible_tree_ids(&self) -> Vec<BookmarkId> {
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

    pub(in crate::window) fn toggle_bookmarks_bar_tree_folder(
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

    pub(in crate::window) fn has_bookmarks_bar_items(&self) -> bool {
        let folder_id = self.resolved_bookmarks_bar_folder_id();
        let guard = self
            .shared_bookmarks
            .lock()
            .expect("shared_bookmarks mutex poisoned");
        guard.store.count_direct_children(folder_id) > 0
    }

    pub(in crate::window) fn is_bookmarks_bar_currently_visible(&self) -> bool {
        is_bookmarks_bar_visible_for(
            self.toolbar.customize_active,
            &self.settings,
            self.has_bookmarks_bar_items(),
        )
    }

    pub(in crate::window) fn toggle_bookmarks_bar(&mut self, cx: &mut Context<Self>) {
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

    pub(in crate::window) fn set_bookmarks_bar_folder(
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

    pub(in crate::window) fn set_bookmarks_bar_display(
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

    pub(in crate::window) fn toggle_hide_bookmarks_bar_when_empty(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        if self.toolbar.customize_active {
            self.push_customize_undo();
        }
        self.settings.hide_bookmarks_bar_when_empty = !self.settings.hide_bookmarks_bar_when_empty;
        self.persist_and_sync_settings(cx);
        self.sync_customize_palette_state(cx);
        self.sync_widget_popover_settings(cx);
        cx.notify();
    }

    pub(in crate::window) fn open_bookmark_url_with_disposition(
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
}
