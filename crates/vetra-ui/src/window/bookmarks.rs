use super::*;
use crate::dialogs::{
    BOOKMARK_POPUP_GAP_BELOW_BAR_PX, BOOKMARK_POPUP_SLIDE_OFFSET_PX, BOOKMARK_POPUP_WIDTH_PX,
    BookmarkPopupCallbacks, BookmarkPopupOpenProps, BookmarkPopupSavePayload, BookmarkPopupView,
    bookmark_popup_base_height_for,
};
use crate::platform::is_hwnd_active_or_foreground;
use vetra_core::{BookmarkId, BookmarkNode, BookmarkStore, is_bookmarkable_url};

pub(super) fn bookmarks_file_path(session_path: &Path) -> PathBuf {
    session_path.with_file_name("bookmarks.cfg")
}

pub(super) struct SharedBookmarksStore {
    pub(super) store: BookmarkStore,
    pub(super) revision: u64,
    dirty_since: Option<Instant>,
}

impl SharedBookmarksStore {
    pub(super) fn new(store: BookmarkStore) -> Self {
        Self {
            store,
            revision: 1,
            dirty_since: None,
        }
    }

    pub(super) fn mark_dirty(&mut self, now: Instant) {
        self.revision = self.revision.wrapping_add(1).max(1);
        self.dirty_since.get_or_insert(now);
    }

    pub(super) fn take_due_snapshot(&mut self, force: bool) -> Option<BookmarkStore> {
        if self.dirty_since.is_some() && force {
            self.dirty_since = None;
            Some(self.store.clone())
        } else if self.dirty_since.take().is_some() {
            Some(self.store.clone())
        } else {
            None
        }
    }
}

#[derive(Default)]
pub(super) struct BookmarkPopupUiState {
    pub(super) opening: bool,
    pub(super) activating: bool,
    pub(super) open_gen: u64,
    pub(super) window: Option<WindowHandle<BookmarkPopupView>>,
    pub(super) closing_window: Option<WindowHandle<BookmarkPopupView>>,
    pub(super) hwnd: usize,
    pub(super) closing_hwnd: usize,
    pub(super) closed_at: Option<Instant>,
    pub(super) btn_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct BookmarkPopupActivationSnapshot {
    pub(super) is_open: bool,
    pub(super) transitioning: bool,
    pub(super) active: bool,
}

pub(super) const fn should_keep_bookmark_popup_on_owner_deactivation(
    snapshot: BookmarkPopupActivationSnapshot,
) -> bool {
    snapshot.is_open && (snapshot.transitioning || snapshot.active)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum BookmarkInlineEditorKind {
    CreateBookmark,
    EditBookmark(BookmarkId),
    CreateFolder,
    EditFolder(BookmarkId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BookmarkEditorField {
    Title,
    Url,
}

pub(super) struct BookmarkInlineEditorState {
    pub(super) kind: BookmarkInlineEditorKind,
    pub(super) title_input: TextInputController,
    pub(super) url_input: TextInputController,
    pub(super) active_field: BookmarkEditorField,
    pub(super) parent_folder_id: BookmarkId,
    pub(super) initial_title: String,
    pub(super) initial_url: String,
    pub(super) initial_parent_folder_id: BookmarkId,
    pub(super) folder_select_open: bool,
    pub(super) error: Option<SharedString>,
}

impl BookmarkInlineEditorState {
    pub(super) fn new_bookmark(parent_folder_id: BookmarkId, now: Instant) -> Self {
        let mut title_input = TextInputController::new("", now);
        title_input.focused = true;
        title_input.caret_active_at = now;
        Self {
            kind: BookmarkInlineEditorKind::CreateBookmark,
            title_input,
            url_input: TextInputController::new("", now),
            active_field: BookmarkEditorField::Title,
            parent_folder_id,
            initial_title: String::new(),
            initial_url: String::new(),
            initial_parent_folder_id: parent_folder_id,
            folder_select_open: false,
            error: None,
        }
    }

    pub(super) fn edit_bookmark(node: &BookmarkNode, now: Instant) -> Self {
        let mut title_input = TextInputController::new(node.title.clone(), now);
        title_input.focus_select_all(now);
        let initial_url = node.url().unwrap_or_default().to_string();
        let url_input = TextInputController::new(initial_url.clone(), now);
        Self {
            kind: BookmarkInlineEditorKind::EditBookmark(node.id),
            title_input,
            url_input,
            active_field: BookmarkEditorField::Title,
            parent_folder_id: node.parent_id,
            initial_title: node.title.clone(),
            initial_url,
            initial_parent_folder_id: node.parent_id,
            folder_select_open: false,
            error: None,
        }
    }

    pub(super) fn new_folder(parent_folder_id: BookmarkId, now: Instant) -> Self {
        let mut title_input = TextInputController::new("", now);
        title_input.focused = true;
        title_input.caret_active_at = now;
        Self {
            kind: BookmarkInlineEditorKind::CreateFolder,
            title_input,
            url_input: TextInputController::new("", now),
            active_field: BookmarkEditorField::Title,
            parent_folder_id,
            initial_title: String::new(),
            initial_url: String::new(),
            initial_parent_folder_id: parent_folder_id,
            folder_select_open: false,
            error: None,
        }
    }

    pub(super) fn edit_folder(node: &BookmarkNode, now: Instant) -> Self {
        let mut title_input = TextInputController::new(node.title.clone(), now);
        title_input.focus_select_all(now);
        Self {
            kind: BookmarkInlineEditorKind::EditFolder(node.id),
            title_input,
            url_input: TextInputController::new("", now),
            active_field: BookmarkEditorField::Title,
            parent_folder_id: node.parent_id,
            initial_title: node.title.clone(),
            initial_url: String::new(),
            initial_parent_folder_id: node.parent_id,
            folder_select_open: false,
            error: None,
        }
    }

    pub(super) fn has_unsaved_changes(&self) -> bool {
        let folder_changed = self.parent_folder_id != self.initial_parent_folder_id;
        match self.kind {
            BookmarkInlineEditorKind::CreateBookmark => {
                !self.title_input.input.text().trim().is_empty()
                    || !self.url_input.input.text().trim().is_empty()
                    || folder_changed
            }
            BookmarkInlineEditorKind::CreateFolder => {
                !self.title_input.input.text().trim().is_empty() || folder_changed
            }
            BookmarkInlineEditorKind::EditBookmark(_) => {
                self.title_input.input.text() != self.initial_title
                    || self.url_input.input.text() != self.initial_url
                    || folder_changed
            }
            BookmarkInlineEditorKind::EditFolder(_) => {
                self.title_input.input.text() != self.initial_title || folder_changed
            }
        }
    }

    pub(super) fn has_url_field(&self) -> bool {
        matches!(
            self.kind,
            BookmarkInlineEditorKind::CreateBookmark | BookmarkInlineEditorKind::EditBookmark(_)
        )
    }

    pub(super) fn set_active_field(&mut self, field: BookmarkEditorField, select_all: bool) {
        let now = Instant::now();
        self.active_field = field;
        self.title_input.focused = field == BookmarkEditorField::Title;
        self.url_input.focused = field == BookmarkEditorField::Url && self.has_url_field();
        if !self.title_input.focused {
            self.title_input.stop_dragging();
        }
        if !self.url_input.focused {
            self.url_input.stop_dragging();
        }
        let ctrl = self.active_controller_mut();
        ctrl.caret_active_at = now;
        if select_all {
            ctrl.input.select_all();
        }
    }

    pub(super) fn active_controller_mut(&mut self) -> &mut TextInputController {
        match self.active_field {
            BookmarkEditorField::Title => &mut self.title_input,
            BookmarkEditorField::Url => &mut self.url_input,
        }
    }

    pub(super) fn blur(&mut self) -> bool {
        let a = self.title_input.focused;
        let b = self.url_input.focused;
        self.title_input.blur();
        self.url_input.blur();
        self.folder_select_open = false;
        a || b
    }

    pub(super) fn any_focused(&self) -> bool {
        self.title_input.focused || self.url_input.focused
    }

    pub(super) fn any_dragging(&self) -> bool {
        self.title_input.is_dragging() || self.url_input.is_dragging()
    }

    pub(super) fn stop_dragging(&mut self) -> bool {
        let a = self.title_input.stop_dragging();
        let b = self.url_input.stop_dragging();
        a || b
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BookmarkDropTarget {
    Before(BookmarkId),
    After(BookmarkId),
    IntoFolder(BookmarkId),
}

#[derive(Debug, Clone)]
pub(super) struct BookmarkDragState {
    pub(super) dragged_id: BookmarkId,
    pub(super) dragged_title: String,
    pub(super) dragged_is_folder: bool,
    pub(super) start_pos: gpui::Point<Pixels>,
    pub(super) cursor_pos: gpui::Point<Pixels>,
    pub(super) active: bool,
    pub(super) drop_target: Option<BookmarkDropTarget>,
    pub(super) resting_row_bounds: HashMap<BookmarkId, (Bounds<Pixels>, bool)>,
    pub(super) resting_tree_folder_bounds: HashMap<BookmarkId, Bounds<Pixels>>,
    pub(super) resting_breadcrumb_folder_bounds: HashMap<BookmarkId, Bounds<Pixels>>,
    pub(super) start_content_scroll_y: f32,
    pub(super) start_sidebar_scroll_y: f32,
}

pub(super) struct BookmarksPageUiState {
    pub(super) selected_folder_id: BookmarkId,
    pub(super) expanded_folders: HashSet<BookmarkId>,
    pub(super) search: TextInputController,
    pub(super) sidebar_scroll: ScrollHandle,
    pub(super) sidebar_smooth_scroll: SmoothScrollHandle,
    pub(super) content_scroll: ScrollHandle,
    pub(super) content_smooth_scroll: SmoothScrollHandle,
    pub(super) editor: Option<BookmarkInlineEditorState>,
    pub(super) editor_open: bool,
    pub(super) editor_tab_id: Option<TabId>,
    pub(super) drag: Option<BookmarkDragState>,
    pub(super) drag_generation: u64,
    pub(super) drop_slot_epoch: u64,
    pub(super) row_bounds: crate::pages::BookmarkRowBoundsMap,
    pub(super) tree_folder_bounds: crate::pages::BookmarkFolderBoundsMap,
    pub(super) breadcrumb_folder_bounds: crate::pages::BookmarkFolderBoundsMap,
    pub(super) content_origin: Rc<RefCell<Option<gpui::Point<Pixels>>>>,
    pub(super) row_slide_offsets: HashMap<BookmarkId, crate::toolbar_drag::ToolbarSlideOffset>,
    pub(super) row_slide_last_step: Option<Instant>,
    pub(super) copied_feedback: HashMap<BookmarkId, (u64, bool)>,
    pub(super) closing_nodes: Vec<BookmarkNode>,
    pub(super) settled_closing_ids: Rc<RefCell<Vec<BookmarkId>>>,
    pub(super) newly_added_ids: HashSet<BookmarkId>,
}

impl BookmarksPageUiState {
    pub(super) fn new(now: Instant) -> Self {
        let mut expanded_folders = HashSet::new();
        expanded_folders.insert(BookmarkId::ROOT);
        Self {
            selected_folder_id: BookmarkId::ROOT,
            expanded_folders,
            search: TextInputController::new("", now),
            sidebar_scroll: ScrollHandle::new(),
            sidebar_smooth_scroll: new_smooth_scroll_handle(),
            content_scroll: ScrollHandle::new(),
            content_smooth_scroll: new_smooth_scroll_handle(),
            editor: None,
            editor_open: false,
            editor_tab_id: None,
            drag: None,
            drag_generation: 0,
            drop_slot_epoch: 0,
            row_bounds: Rc::new(RefCell::new(HashMap::new())),
            tree_folder_bounds: Rc::new(RefCell::new(HashMap::new())),
            breadcrumb_folder_bounds: Rc::new(RefCell::new(HashMap::new())),
            content_origin: Rc::new(RefCell::new(None)),
            row_slide_offsets: HashMap::new(),
            row_slide_last_step: None,
            copied_feedback: HashMap::new(),
            closing_nodes: Vec::new(),
            settled_closing_ids: Rc::new(RefCell::new(Vec::new())),
            newly_added_ids: HashSet::new(),
        }
    }

    pub(super) fn has_unsaved_editor_changes(&self) -> bool {
        self.editor_open
            && self
                .editor
                .as_ref()
                .is_some_and(BookmarkInlineEditorState::has_unsaved_changes)
    }

    pub(super) fn discard_inline_editor(&mut self) {
        self.editor_open = false;
        self.editor_tab_id = None;
        if let Some(ref mut ed) = self.editor {
            ed.blur();
            ed.error = None;
        }
    }

    pub(super) fn clear_row_slides(&mut self) {
        self.row_slide_offsets.clear();
        self.row_slide_last_step = None;
    }

    pub(super) fn blur_inputs(&mut self) -> bool {
        let search_was = self.search.focused;
        self.search.blur();
        let editor_was = self
            .editor
            .as_mut()
            .is_some_and(BookmarkInlineEditorState::blur);
        search_was || editor_was
    }

    pub(super) fn any_input_focused(&self) -> bool {
        self.search.focused
            || (self.editor_open
                && self
                    .editor
                    .as_ref()
                    .is_some_and(BookmarkInlineEditorState::any_focused))
    }

    pub(super) fn any_text_dragging(&self) -> bool {
        self.search.is_dragging()
            || self
                .editor
                .as_ref()
                .is_some_and(BookmarkInlineEditorState::any_dragging)
    }

    pub(super) fn stop_text_drags(&mut self) -> bool {
        let a = self.search.stop_dragging();
        let b = self
            .editor
            .as_mut()
            .is_some_and(BookmarkInlineEditorState::stop_dragging);
        a || b
    }

    pub(super) fn handle_text_drag_move(&mut self, x: f32, now: Instant) -> bool {
        if self.search.handle_drag_move(x, now) {
            return true;
        }
        if let Some(ref mut ed) = self.editor {
            return ed.title_input.handle_drag_move(x, now)
                || ed.url_input.handle_drag_move(x, now);
        }
        false
    }
}

impl VetraWindow {
    pub(super) fn has_unsaved_bookmarks_changes(&self, tab_id: TabId) -> bool {
        self.state
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .is_some_and(|t| {
                t.internal_page()
                    .is_some_and(vetra_core::InternalPage::is_bookmarks)
            })
            && self.internal_pages.bookmarks.has_unsaved_editor_changes()
            && self
                .internal_pages
                .bookmarks
                .editor_tab_id
                .is_none_or(|owner| owner == tab_id)
    }

    pub(super) fn active_tab_bookmark_target(&self) -> Option<(String, String)> {
        let tab = self.state.active_tab()?;
        if !is_bookmarkable_url(&tab.url) {
            return None;
        }
        Some((tab.url.clone(), tab.title.clone()))
    }

    pub(super) fn is_active_tab_bookmarked(&self) -> bool {
        let Some((url, _)) = self.active_tab_bookmark_target() else {
            return false;
        };
        self.shared_bookmarks
            .lock()
            .is_ok_and(|g| g.store.is_url_bookmarked(&url))
    }

    pub(super) fn mutate_bookmarks<R>(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut BookmarkStore) -> R,
    ) -> R {
        let (result, snapshot) = {
            let mut guard = self
                .shared_bookmarks
                .lock()
                .expect("shared_bookmarks mutex poisoned");
            let res = f(&mut guard.store);
            guard.mark_dirty(Instant::now());
            (res, guard.store.clone())
        };
        let (writer, executor, other_handles) = {
            let hub = self.window_hub.borrow();
            let handles: Vec<WindowHandle<VetraWindow>> = hub
                .windows
                .iter()
                .filter(|w| w.host_id != self.host_id)
                .map(|w| w.handle)
                .collect();
            (
                hub.bookmarks_writer.clone(),
                hub.background_executor.clone(),
                handles,
            )
        };
        writer.spawn_background_write(snapshot, &executor);
        for handle in other_handles {
            let _ = handle.update(cx, |_view, _win, cx| {
                cx.notify();
            });
        }
        cx.notify();
        result
    }

    pub(super) fn is_bookmark_popup_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(self.bookmark_popup.opening, self.bookmark_popup.window, cx)
    }

    pub(super) fn is_bookmark_popup_holding_activation(&self, cx: &App) -> bool {
        let popup_open = self.is_bookmark_popup_open(cx);
        let hwnd_active_or_fg = is_hwnd_active_or_foreground(self.bookmark_popup.hwnd);
        let tracked_active = self.bookmark_popup.window.is_some_and(|h| {
            h.read_with(cx, |view, _| view.is_window_active_tracked())
                .unwrap_or(false)
        });
        should_keep_bookmark_popup_on_owner_deactivation(BookmarkPopupActivationSnapshot {
            is_open: popup_open,
            transitioning: self.bookmark_popup.opening || self.bookmark_popup.activating,
            active: hwnd_active_or_fg || tracked_active,
        })
    }

    pub(super) fn toggle_bookmark_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_bookmark_popup_open(cx) {
            self.close_bookmark_popup(false, true, cx);
            cx.notify();
            return;
        }
        if let Some(closed_at) = self.bookmark_popup.closed_at
            && closed_at.elapsed() < Duration::from_millis(180)
        {
            self.bookmark_popup.closed_at = None;
            return;
        }
        self.open_bookmark_popup(window, cx);
    }

    fn resolve_bookmark_popup_initial_state(
        &self,
        tab_url: String,
        tab_title: String,
    ) -> BookmarkPopupOpenProps {
        let root_label = self.settings.language.strings().bookmarks_root_folder;
        let (existing_id, initial_title, initial_url, initial_folder_id, folders) = {
            let guard = self
                .shared_bookmarks
                .lock()
                .expect("shared_bookmarks mutex poisoned");
            let folders = guard.store.folder_tree_options(None, root_label);
            if let Some(existing) = guard.store.find_by_url(&tab_url) {
                (
                    Some(existing.id),
                    existing.title.clone(),
                    existing.url().unwrap_or(&tab_url).to_string(),
                    existing.parent_id,
                    folders,
                )
            } else {
                (
                    None,
                    if tab_title.trim().is_empty() {
                        tab_url.clone()
                    } else {
                        tab_title
                    },
                    tab_url,
                    guard.store.last_used_folder_id(),
                    folders,
                )
            }
        };
        BookmarkPopupOpenProps {
            palette: self.ui_palette(),
            language: self.settings.language,
            existing_id,
            is_folder: false,
            initial_title,
            initial_url,
            initial_folder_id,
            folders,
            animations_enabled: self.settings.animations,
        }
    }

    fn compute_bookmark_popup_anchor(&self, parent_bounds: Bounds<Pixels>) -> (f32, f32) {
        let popup_w = BOOKMARK_POPUP_WIDTH_PX;
        match (
            *self.bookmark_popup.btn_bounds.borrow(),
            self.address_bar_bounds_logical(),
        ) {
            (btn_opt, Some(bar_b)) => {
                let anchor_b = btn_opt.unwrap_or(bar_b);
                let right_edge = f32::from(anchor_b.origin.x + anchor_b.size.width);
                (
                    (right_edge - popup_w).max(f32::from(bar_b.origin.x)),
                    f32::from(bar_b.origin.y + bar_b.size.height) + BOOKMARK_POPUP_GAP_BELOW_BAR_PX,
                )
            }
            _ => (
                (f32::from(parent_bounds.size.width) - popup_w - 12.0).max(12.0),
                DEFAULT_EXPANDED_CHROME_BOTTOM_Y,
            ),
        }
    }

    pub(super) fn open_bookmark_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((tab_url, tab_title)) = self.active_tab_bookmark_target() else {
            return;
        };
        let open_props = self.resolve_bookmark_popup_initial_state(tab_url, tab_title);
        self.open_bookmark_popup_with_props(open_props, None, window, cx);
    }

    pub(super) fn open_bookmark_popup_with_props(
        &mut self,
        open_props: BookmarkPopupOpenProps,
        anchor_bounds_override: Option<Bounds<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_all_popup_menus(cx);
        if self.address.focused {
            self.address.blur();
            self.sync_engine_keyboard_focus_claim();
        }

        let parent_bounds = window.bounds();
        let area_bounds = window.display(cx).map_or(parent_bounds, |d| d.bounds());
        let popup_w = BOOKMARK_POPUP_WIDTH_PX;
        let popup_h = bookmark_popup_base_height_for(open_props.is_folder);
        let (anchor_left_logical, anchor_top_logical) = if let Some(b) = anchor_bounds_override {
            (
                f32::from(b.origin.x),
                f32::from(b.origin.y + b.size.height) + BOOKMARK_POPUP_GAP_BELOW_BAR_PX,
            )
        } else {
            self.compute_bookmark_popup_anchor(parent_bounds)
        };

        let (clamped_x, clamped_y) = clamp_context_menu_origin(
            f32::from(parent_bounds.origin.x) + anchor_left_logical,
            f32::from(parent_bounds.origin.y) + anchor_top_logical,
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

        let callbacks = self.build_bookmark_popup_callbacks(window, cx);
        let animations_enabled = self.settings.animations;
        let bg_test = is_background_test_mode();

        self.bookmark_popup.open_gen = self.bookmark_popup.open_gen.wrapping_add(1);
        let open_gen = self.bookmark_popup.open_gen;
        self.bookmark_popup.opening = true;
        self.bump_animation_pacing();
        cx.notify();

        let display_id = window.display(cx).map(|d| d.id());
        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-bookmark-popup", false, display_id),
            move |win, cx| cx.new(|cx| BookmarkPopupView::new(open_props, callbacks, win, cx)),
        );

        let parent_hwnd_raw = raw_window_hwnd_usize(window);
        let parent_scale = window.scale_factor();
        let anchor_screen_px = client_point_to_screen_px(
            parent_hwnd_raw,
            anchor_left_logical,
            anchor_top_logical,
            parent_scale,
        );
        let area_px = PopupAreaPx::from_logical_bounds(area_bounds, parent_scale);

        Self::spawn_bookmark_popup_present(
            open_task,
            open_gen,
            parent_hwnd_raw,
            parent_scale,
            anchor_screen_px,
            (clamped_x, clamped_y),
            popup_h,
            area_px,
            animations_enabled,
            bg_test,
            cx,
        );
    }

    fn build_bookmark_popup_create_folder_callback(
        cx: &Context<Self>,
    ) -> crate::dialogs::BookmarkPopupCreateFolderHandler {
        let weak_folder = cx.entity().downgrade();
        Rc::new(
            move |parent_id: BookmarkId,
                  name: String,
                  app: &mut App|
                  -> Option<(BookmarkId, Vec<vetra_core::BookmarkFolderOption>)> {
                weak_folder
                    .update(app, |this, cx| {
                        let root_label = this.settings.language.strings().bookmarks_root_folder;
                        let now_ms = current_unix_ms();
                        let created = this.mutate_bookmarks(cx, |store| {
                            let new_id = store.add_folder(parent_id, &name, now_ms).ok()?;
                            let opts = store.folder_tree_options(None, root_label);
                            Some((new_id, opts))
                        });
                        if let Some((new_id, _)) = &created {
                            this.internal_pages
                                .bookmarks
                                .newly_added_ids
                                .insert(*new_id);
                            this.internal_pages
                                .bookmarks
                                .expanded_folders
                                .insert(parent_id);
                            this.internal_pages
                                .bookmarks
                                .expanded_folders
                                .insert(*new_id);
                        }
                        created
                    })
                    .ok()
                    .flatten()
            },
        )
    }

    fn build_bookmark_popup_callbacks(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> BookmarkPopupCallbacks {
        let weak_save = cx.entity().downgrade();
        let on_save = Rc::new(move |payload: BookmarkPopupSavePayload, app: &mut App| {
            let weak = weak_save.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.apply_bookmark_popup_save(&payload, cx);
                });
            })
            .detach();
        });

        let weak_delete = cx.entity().downgrade();
        let on_delete = Rc::new(move |id: BookmarkId, app: &mut App| {
            let weak = weak_delete.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.mutate_bookmarks(cx, |store| {
                        store.delete_node(id);
                    });
                    this.close_bookmark_popup(false, true, cx);
                });
            })
            .detach();
        });

        let on_create_folder = Self::build_bookmark_popup_create_folder_callback(cx);

        let weak_dismiss = cx.entity().downgrade();
        let on_dismiss = Rc::new(move |app: &mut App| {
            let weak = weak_dismiss.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.close_bookmark_popup(false, true, cx);
                    cx.notify();
                });
            })
            .detach();
        });

        let weak_deactivate = cx.entity().downgrade();
        let on_deactivate = Rc::new(move |app: &mut App| {
            let weak = weak_deactivate.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    if this.is_bookmark_popup_open(cx) {
                        this.bookmark_popup.closed_at = Some(Instant::now());
                        this.close_bookmark_popup(false, false, cx);
                        cx.notify();
                    }
                });
            })
            .detach();
        });

        let main_handle = self.resolve_main_window_handle(window);
        let on_shortcut = Rc::new(move |shortcut: String, app: &mut App| {
            let Some(h) = main_handle else {
                return;
            };
            app.spawn(async move |cx| {
                let _ = h.update(cx, |this, main_win, cx| {
                    if this.handle_browser_shortcut(&shortcut, main_win, cx) {
                        cx.notify();
                    }
                });
            })
            .detach();
        });

        BookmarkPopupCallbacks {
            save: on_save,
            delete: on_delete,
            create_folder: on_create_folder,
            dismiss: on_dismiss,
            dismiss_on_deactivate: on_deactivate,
            shortcut: on_shortcut,
        }
    }

    pub(in crate::window) fn maybe_fetch_standalone_favicon_for_url(&mut self, url: &str) {
        if self.is_anonymous || self.favicons.cache.get(url).is_some() {
            return;
        }
        let Some(origin_key) = vetra_core::url_origin_key(url) else {
            return;
        };
        let origin = format!("{origin_key}/");
        let now = Instant::now();
        if self.favicons.in_flight_standalone.contains(&origin)
            || self
                .favicons
                .failed_standalone
                .get(&origin)
                .is_some_and(|&retry_at| now < retry_at)
        {
            return;
        }
        let candidates = vetra_core::standalone_favicon_candidate_urls(url);
        if candidates.is_empty() {
            return;
        }
        self.favicons.in_flight_standalone.insert(origin.clone());
        let refs: Vec<&str> = candidates.iter().map(String::as_str).collect();
        let _ = self.engine.fetch_standalone_favicon(&origin, &refs);
    }

    fn apply_bookmark_popup_save(
        &mut self,
        payload: &BookmarkPopupSavePayload,
        cx: &mut Context<Self>,
    ) {
        let now_ms = current_unix_ms();
        let (created_id, saved_bookmark_url) = self.mutate_bookmarks(cx, |store| {
            if payload.is_folder {
                if let Some(id) = payload.existing_id {
                    let _ = store.update_folder(id, &payload.title, payload.folder_id, now_ms);
                    (None, None)
                } else {
                    (
                        store
                            .add_folder(payload.folder_id, &payload.title, now_ms)
                            .ok(),
                        None,
                    )
                }
            } else if let Some(id) = payload.existing_id {
                let updated = store
                    .update_bookmark(id, &payload.title, &payload.url, payload.folder_id, now_ms)
                    .is_ok();
                (None, updated.then(|| payload.url.clone()))
            } else {
                let added = store
                    .add_bookmark(payload.folder_id, &payload.title, &payload.url, now_ms)
                    .ok();
                let url = added.is_some().then(|| payload.url.clone());
                (added, url)
            }
        });
        if let Some(new_id) = created_id {
            self.internal_pages.bookmarks.newly_added_ids.insert(new_id);
        }
        if let Some(url) = saved_bookmark_url {
            self.maybe_fetch_standalone_favicon_for_url(&url);
        }
        self.close_bookmark_popup(false, true, cx);
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "forwards precomputed popup geometry, anchor, and open task to async presenter"
    )]
    fn spawn_bookmark_popup_present(
        open_task: gpui::Task<gpui::Result<WindowHandle<BookmarkPopupView>>>,
        open_gen: u64,
        parent_hwnd_raw: usize,
        parent_scale: f32,
        anchor_screen_px: Option<(i32, i32)>,
        fallback_logical_origin: (f32, f32),
        popup_h: f32,
        area_px: PopupAreaPx,
        animations_enabled: bool,
        bg_test: bool,
        cx: &mut Context<Self>,
    ) {
        let popup_w = BOOKMARK_POPUP_WIDTH_PX;
        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, parent_scale));
                let mut should_close = false;
                let _ = this.update(cx, |view, cx| {
                    if view.bookmark_popup.open_gen != open_gen {
                        view.bookmark_popup.opening = false;
                        should_close = true;
                        return;
                    }
                    view.bookmark_popup.opening = false;
                    view.bookmark_popup.window = Some(handle);
                    view.bookmark_popup.hwnd = popup_hwnd;
                    view.spawn_popup_dismiss_watcher(popup_hwnd, cx);
                    cx.notify();
                });
                if should_close {
                    let _ = handle.update(cx, |_, win, _| {
                        remove_gpui_window_cleanly(win);
                    });
                    return;
                }

                let w_px = vetra_core::num::f32_to_i32((popup_w * sf).round().max(1.0));
                let h_px = vetra_core::num::f32_to_i32((popup_h * sf).round().max(1.0));
                let (raw_x, raw_y) = anchor_screen_px.unwrap_or_else(|| {
                    (
                        vetra_core::num::f32_to_i32((fallback_logical_origin.0 * sf).round()),
                        vetra_core::num::f32_to_i32((fallback_logical_origin.1 * sf).round()),
                    )
                });
                let max_x = area_px.left + ((area_px.right - area_px.left) - w_px).max(0);
                let max_y = area_px.top + ((area_px.bottom - area_px.top) - h_px).max(0);
                let target_left_px = raw_x.clamp(area_px.left, max_x);
                let target_top_px = raw_y.clamp(area_px.top, max_y);
                let initial_y = if animations_enabled {
                    target_top_px
                        - vetra_core::num::f32_to_i32((BOOKMARK_POPUP_SLIDE_OFFSET_PX * sf).round())
                } else {
                    target_top_px
                };

                configure_owned_modal_dialog_hwnd(
                    popup_hwnd,
                    parent_hwnd_raw,
                    target_left_px,
                    initial_y,
                    popup_w,
                    popup_h,
                    sf,
                    bg_test,
                );
                let _ = handle.update(cx, |view, win, cx| {
                    view.begin_enter(popup_hwnd, target_left_px, target_top_px, sf, cx);
                    win.refresh();
                });
                let should_focus = is_app_foreground_on_current_thread();
                let _ = this.update(cx, |view, _| {
                    if view.bookmark_popup.open_gen == open_gen {
                        view.bookmark_popup.activating = should_focus;
                    }
                });
                show_owned_tab_modal_dialog_hwnd(popup_hwnd, should_focus, bg_test);
                let _ = this.update(cx, |view, _| {
                    if view.bookmark_popup.open_gen == open_gen {
                        view.bookmark_popup.activating = false;
                    }
                });
            }
            Err(err) => {
                warn!(%err, "Failed to open bookmark popup");
                let _ = this.update(cx, |view, cx| {
                    if view.bookmark_popup.open_gen == open_gen {
                        view.bookmark_popup.opening = false;
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn close_bookmark_popup(
        &mut self,
        immediate: bool,
        return_focus_to_owner: bool,
        cx: &mut Context<Self>,
    ) {
        self.bookmark_popup.open_gen = self.bookmark_popup.open_gen.wrapping_add(1);
        self.bookmark_popup.opening = false;
        self.bookmark_popup.activating = false;
        let had_window = self.bookmark_popup.window.is_some();
        let closing_hwnd = self.bookmark_popup.hwnd;
        let disposition = advance_popup_close_slots(
            &mut self.bookmark_popup.window,
            &mut self.bookmark_popup.hwnd,
            &mut self.bookmark_popup.closing_window,
            &mut self.bookmark_popup.closing_hwnd,
            &mut self.close_confirm.active_popup_hwnds,
            immediate,
            self.settings.animations,
        );
        self.finish_popup_close_disposition(
            disposition,
            None,
            false,
            |view, closing| {
                if view.bookmark_popup.closing_window == Some(closing) {
                    view.bookmark_popup.closing_window = None;
                    let ch = view.bookmark_popup.closing_hwnd;
                    view.bookmark_popup.closing_hwnd = 0;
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
        if had_window && return_focus_to_owner {
            let parent_hwnd = self.window_hwnd.load(Ordering::Relaxed);
            let bg_test = is_background_test_mode();
            if parent_hwnd != 0 {
                cx.foreground_executor()
                    .spawn(async move {
                        focus_owner_from_modal_popup_hwnd(parent_hwnd, closing_hwnd, bg_test);
                    })
                    .detach();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        BookmarkPopupActivationSnapshot, should_keep_bookmark_popup_on_owner_deactivation,
    };

    #[test]
    fn owner_deactivation_keeps_bookmark_popup_only_when_popup_holds_activation() {
        assert!(!should_keep_bookmark_popup_on_owner_deactivation(
            BookmarkPopupActivationSnapshot {
                is_open: false,
                transitioning: true,
                active: true,
            }
        ));
        assert!(should_keep_bookmark_popup_on_owner_deactivation(
            BookmarkPopupActivationSnapshot {
                is_open: true,
                transitioning: true,
                active: false,
            }
        ));
        assert!(should_keep_bookmark_popup_on_owner_deactivation(
            BookmarkPopupActivationSnapshot {
                is_open: true,
                transitioning: false,
                active: true,
            }
        ));
        assert!(!should_keep_bookmark_popup_on_owner_deactivation(
            BookmarkPopupActivationSnapshot {
                is_open: true,
                transitioning: false,
                active: false,
            }
        ));
    }
}
