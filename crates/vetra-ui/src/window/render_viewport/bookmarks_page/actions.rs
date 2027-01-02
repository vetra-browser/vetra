use super::super::super::*;
use vetra_core::{BookmarkError, BookmarkId, BookmarkStore};

pub(super) const BOOKMARK_COPY_FEEDBACK_DURATION: Duration = Duration::from_millis(1600);

impl VetraWindow {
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
                if matches!(
                    kind,
                    BookmarkInlineEditorKind::CreateBookmark
                        | BookmarkInlineEditorKind::EditBookmark(_)
                ) {
                    self.maybe_fetch_standalone_favicon_for_url(&url);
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

    pub(super) fn handle_bookmarks_search_mouse_down(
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

    pub(super) fn handle_bookmarks_open_url(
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

    pub(super) fn handle_bookmarks_copy_url(
        &mut self,
        id: BookmarkId,
        url: &str,
        cx: &mut Context<Self>,
    ) {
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

    pub(super) fn handle_bookmarks_start_edit_item(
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

    pub(super) fn handle_bookmarks_editor_field_mouse_down(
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

    pub(super) fn expand_bookmark_folder_ancestors(
        &mut self,
        store: &BookmarkStore,
        folder_id: BookmarkId,
    ) {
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

    pub(super) fn handle_bookmarks_select_folder(
        &mut self,
        folder_id: BookmarkId,
        cx: &mut Context<Self>,
    ) {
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

    pub(super) fn handle_bookmarks_toggle_folder_expand(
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

    pub(super) fn handle_bookmarks_open_create_editor(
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
}
