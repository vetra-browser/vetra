use super::super::*;

struct SettingsViewInputs {
    settings_path: String,
    search_engine_items: Vec<SearchEngineItemView>,
    search_engine_editor: crate::pages::SearchEngineEditorView,
    site_permissions: vetra_core::SitePermissions,
    site_favicons: HashMap<String, Arc<RenderImage>>,
}

struct AddressBarSettingsCallbacks {
    history_suggestions: crate::widgets::ClickHandler,
    bookmark_suggestions: crate::widgets::ClickHandler,
    inline_autocomplete: crate::widgets::ClickHandler,
    search_suggestions: crate::widgets::ClickHandler,
    search_suggestions_anonymous: crate::widgets::ClickHandler,
    toggle_url_part_select: crate::pages::UrlPartToggleHandler,
    dismiss_url_part_select: crate::pages::SelectDismissHandler,
    select_url_part_mode: crate::pages::UrlPartModeSelectHandler,
    reset_url_parts: crate::widgets::ClickHandler,
}

struct SearchEngineSettingsCallbacks {
    inspect: crate::pages::SearchEngineIdHandler,
    set_default: crate::pages::SearchEngineIdHandler,
    start_add: crate::widgets::ClickHandler,
    restore_defaults: crate::widgets::ClickHandler,
    field_mouse_down: crate::pages::SearchEngineFieldMouseDownHandler,
    clear_field: crate::pages::SearchEngineFieldClearHandler,
    delete: crate::widgets::ClickHandler,
    cancel_edit: crate::widgets::ClickHandler,
    save_edit: crate::widgets::ClickHandler,
    toggle_find_bar_position_select: crate::widgets::ClickHandler,
    dismiss_find_bar_position_select: crate::pages::SelectDismissHandler,
    select_find_bar_position: crate::pages::FindBarPositionSelectHandler,
    toggle_find_in_page_toggle_on_shortcut: crate::widgets::ClickHandler,
    reset_find_in_page: crate::widgets::ClickHandler,
}

struct LinkClickSettingsCallbacks {
    toggle_picker: crate::pages::ToggleLinkClickPickerHandler,
    dismiss_picker: crate::pages::LinkClickPickerDismissHandler,
    select_gesture: crate::pages::SelectLinkClickGestureHandler,
    remove_gesture: crate::pages::RemoveLinkClickGestureHandler,
    reset_action: crate::pages::ResetLinkClickActionHandler,
    confirm_conflict: crate::widgets::ClickHandler,
    cancel_edit: crate::widgets::ClickHandler,
}

struct SiteSettingsCallbacks {
    toggle_site_select: crate::pages::ToggleSiteSelectHandler,
    dismiss_site_select: crate::pages::DismissSiteSelectHandler,
    set_site_permission: crate::pages::SetSitePermissionHandler,
    set_site_zoom: crate::pages::SetSiteZoomHandler,
    remove_site_permissions: crate::pages::RemoveSitePermissionsHandler,
    request_clear_all_site_permissions: crate::pages::ClearAllSitePermissionsHandler,
    set_default_permission: crate::pages::SetDefaultPermissionHandler,
    set_default_zoom: crate::pages::SetDefaultZoomHandler,
    reset_default_permissions: crate::pages::ResetDefaultPermissionsHandler,
    toggle_add_site_form: crate::widgets::ClickHandler,
    add_site_mouse_down: crate::widgets::TextInputMouseDownHandler,
    clear_add_site: crate::widgets::ClickHandler,
    submit_add_site: crate::widgets::ClickHandler,
    toggle_site_expanded: crate::pages::ToggleSiteExpandedHandler,
    toggle_default_group_expanded: crate::pages::ToggleDefaultGroupExpandedHandler,
}

struct TabSettingsCallbacks {
    toggle_auto_load_unloaded: crate::widgets::ClickHandler,
    toggle_idle_unload_select: crate::widgets::ClickHandler,
    dismiss_idle_unload_select: crate::pages::SelectDismissHandler,
    select_idle_unload_timeout: crate::pages::IdleUnloadTimeoutSelectHandler,
    toggle_prefer_related_tab_on_close: crate::widgets::ClickHandler,
    toggle_close_tab_activation_select: crate::widgets::ClickHandler,
    dismiss_close_tab_activation_select: crate::pages::SelectDismissHandler,
    select_close_tab_activation: crate::pages::CloseTabActivationSelectHandler,
    reset_tabs_startup: crate::widgets::ClickHandler,
    reset_tabs_background: crate::widgets::ClickHandler,
    reset_tabs_closing: crate::widgets::ClickHandler,
}

type BoxedSettingsCallback<E> = Box<dyn Fn(&E, &mut Window, &mut App)>;
type SharedSettingsCallback<E> = Rc<dyn Fn(&E, &mut Window, &mut App)>;

fn box_cb<E: ?Sized + 'static>(
    cx: &mut Context<VetraWindow>,
    f: impl Fn(&mut VetraWindow, &E, &mut Window, &mut Context<VetraWindow>) + 'static,
) -> BoxedSettingsCallback<E> {
    Box::new(cx.listener(f))
}

fn rc_cb<E: ?Sized + 'static>(
    cx: &mut Context<VetraWindow>,
    f: impl Fn(&mut VetraWindow, &E, &mut Window, &mut Context<VetraWindow>) + 'static,
) -> SharedSettingsCallback<E> {
    Rc::new(cx.listener(f))
}

impl VetraWindow {
    fn build_site_add_input_view(st: &SettingsTabState) -> crate::pages::SiteAddInputView {
        crate::pages::SiteAddInputView {
            open: st.sites_settings_ui.add_site_open,
            value: st.sites_settings_ui.add_site_input.input.text().to_string(),
            invalid: st.sites_settings_ui.add_site_invalid,
            focused: st.sites_settings_ui.add_site_input.focused,
            cursor: st.sites_settings_ui.add_site_input.input.cursor(),
            selection: st.sites_settings_ui.add_site_input.input.selected_range(),
            caret_active_at: st.sites_settings_ui.add_site_input.caret_active_at,
            text_line: st.sites_settings_ui.add_site_input.shaped_line.clone(),
            text_origin_x: st.sites_settings_ui.add_site_input.text_origin_x.clone(),
        }
    }

    fn prepare_settings_view_inputs(
        &mut self,
        settings_tab_id: TabId,
        active_section: SettingsSection,
        cx: &mut Context<Self>,
    ) -> SettingsViewInputs {
        let settings_path = std::path::absolute(&self.config.settings_path)
            .unwrap_or_else(|_| self.config.settings_path.clone())
            .display()
            .to_string();
        let has_search_query = self
            .internal_pages
            .settings_tabs
            .get(&settings_tab_id)
            .is_some_and(|st| !st.settings_search.input.text().trim().is_empty());
        let should_fetch_search_favicons =
            active_section == SettingsSection::Search || has_search_query;
        let (search_engine_items, search_engine_editor) = self
            .collect_search_engine_items_and_editor(
                settings_tab_id,
                should_fetch_search_favicons,
                cx,
            );
        let site_permissions = self.current_site_permissions();
        let is_sites_visible = active_section == SettingsSection::Sites || has_search_query;
        if let Some(st) = self.internal_pages.settings_tabs.get_mut(&settings_tab_id) {
            st.sites_settings_ui
                .reconcile_sites_for_render(&site_permissions, is_sites_visible);
        }
        let st = &self.internal_pages.settings_tabs[&settings_tab_id];
        let site_favicons = site_permissions
            .sites
            .keys()
            .chain(site_permissions.site_zoom.keys())
            .chain(st.sites_settings_ui.added_empty_sites.iter())
            .chain(st.sites_settings_ui.closing_sites.keys())
            .filter_map(|origin| {
                self.resolve_cached_favicon_image(origin, cx)
                    .map(|img| (origin.clone(), img))
            })
            .collect();
        SettingsViewInputs {
            settings_path,
            search_engine_items,
            search_engine_editor,
            site_permissions,
            site_favicons,
        }
    }

    fn build_settings_page_data(
        &mut self,
        settings_tab_id: TabId,
        active_section: SettingsSection,
        cx: &mut Context<Self>,
    ) -> SettingsPageData {
        let inputs = self.prepare_settings_view_inputs(settings_tab_id, active_section, cx);
        let st = &self.internal_pages.settings_tabs[&settings_tab_id];
        let ui = &st.sites_settings_ui;
        let s = &self.settings;
        SettingsPageData {
            palette: self.ui_palette(),
            language: s.language,
            active_section,
            scroll_handle: st.settings_scroll.clone(),
            smooth_scroll: st.settings_smooth_scroll.clone(),
            overlay_scrollbars: self.prefers_overlay_scrollbars,
            language_select_open: self.select_state.is_open("setting-language-select"),
            find_bar_position: s.find_bar_position,
            find_bar_position_select_open: self
                .select_state
                .is_open("setting-find-bar-position-select"),
            find_in_page_toggle_on_shortcut: s.find_in_page_toggle_on_shortcut,
            history_retention_select_open: self
                .select_state
                .is_open("setting-history-retention-select"),
            idle_unload_select_open: self.select_state.is_open("setting-idle-unload-select"),
            close_tab_activation_select_open: self
                .select_state
                .is_open("setting-close-tab-activation-select"),
            search_engines: s.search_engines.clone(),
            search_engine_list_scroll: st.search_engine_list_scroll.clone(),
            search_engine_list_smooth_scroll: st.search_engine_list_smooth_scroll.clone(),
            search_engine_items: inputs.search_engine_items,
            search_engine_editor: inputs.search_engine_editor,
            address_bar_history_suggestions: s.address_bar_history_suggestions,
            address_bar_bookmark_suggestions: s.address_bar_bookmark_suggestions,
            address_bar_inline_autocomplete: s.address_bar_inline_autocomplete,
            address_bar_search_suggestions: s.address_bar_search_suggestions,
            address_bar_search_suggestions_in_anonymous: s
                .address_bar_search_suggestions_in_anonymous,
            url_display: s.url_display,
            open_url_part_select: vetra_core::UrlPart::ALL.into_iter().find(|&part| {
                self.select_state
                    .is_open(crate::pages::url_part_select_id(part))
            }),
            animations: s.animations,
            system_window_frame: s.system_window_frame,
            restore_previous_tabs: s.restore_previous_tabs,
            unload_background_tabs_on_startup: s.unload_background_tabs_on_startup,
            defer_background_tab_media: s.defer_background_tab_media,
            history_retention: s.history_retention,
            downloads_dir_display: self.effective_downloads_dir_display(),
            downloads_dir_is_custom: s.downloads_dir.is_some(),
            ask_where_to_save_downloads: s.ask_where_to_save_downloads,
            auto_load_unloaded_tabs: s.auto_load_unloaded_tabs,
            idle_unload_timeout: s.idle_unload_timeout,
            prefer_related_tab_on_close: s.prefer_related_tab_on_close,
            close_tab_activation: s.close_tab_activation,
            alt_click_toggle_tab_load: s.alt_click_toggle_tab_load,
            middle_click_close_tab: s.middle_click_close_tab,
            tab_drag_reorder: s.tab_drag_reorder,
            tab_bar_wheel_scroll: s.tab_bar_wheel_scroll,
            link_clicks: s.link_clicks.clone(),
            link_click_edit: st.link_click_edit.clone(),
            shortcuts: s.shortcuts.clone(),
            shortcut_edit: st.shortcut_edit.clone(),
            numbered_shortcuts_expanded: st.numbered_shortcuts_expanded,
            restart_required: self.settings_require_restart(),
            settings_path: inputs.settings_path,
            search_query: st.settings_search.input.text().to_string(),
            search_focused: st.settings_search.focused,
            search_cursor: st.settings_search.input.cursor(),
            search_selection: st.settings_search.input.selected_range(),
            search_caret_active_at: st.settings_search.caret_active_at,
            search_text_line: st.settings_search.shaped_line.clone(),
            search_text_origin_x: st.settings_search.text_origin_x.clone(),
            is_anonymous: self.is_anonymous,
            site_permissions: inputs.site_permissions,
            site_favicons: inputs.site_favicons,
            site_add_input: Self::build_site_add_input_view(st),
            added_empty_sites: ui.added_empty_sites.clone(),
            expanded_site_origins: ui.expanded_site_origins.clone(),
            expanded_default_groups: ui.expanded_default_groups.clone(),
            entering_site_origins: ui.entering_site_origins.clone(),
            closing_sites: ui.closing_sites.clone(),
            settled_closed_sites: ui.settled_closed_sites.clone(),
            entering_site_perms: ui.entering_site_perms.clone(),
            closing_site_perms: ui.closing_site_perms.clone(),
            settled_closed_site_perms: ui.settled_closed_site_perms.clone(),
            entering_site_zoom: ui.entering_site_zoom.clone(),
            closing_site_zoom: ui.closing_site_zoom.clone(),
            settled_closed_site_zoom: ui.settled_closed_site_zoom.clone(),
            select_state: self.select_state.clone(),
        }
    }

    fn handle_settings_select_section(
        &mut self,
        section: SettingsSection,
        disp: LinkClickDisposition,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match disp.resolve_link_click(&self.settings.link_clicks, None) {
            ResolvedLinkClick::Open(open_disp) => {
                self.open_url_from_link(
                    self.state.active_tab,
                    section.url(),
                    open_disp,
                    Some(window),
                    cx,
                );
            }
            ResolvedLinkClick::Default => {
                self.address.blur();
                self.blur_active_settings_inputs();
                self.focus_handle.focus(window, cx);
                let current_section = self
                    .state
                    .active_tab()
                    .and_then(vetra_core::Tab::internal_page)
                    .and_then(vetra_core::InternalPage::settings_section)
                    .unwrap_or_default();
                if current_section == section {
                    self.select_state.dismiss();
                    let had_search = if let Some(st) = self.active_settings_state_mut() {
                        if matches!(st.link_click_edit, LinkClickEditState::Selecting { .. }) {
                            st.link_click_edit = LinkClickEditState::Idle;
                        }
                        let had = !st.settings_search.input.is_empty();
                        if had {
                            st.settings_search.input.set_text("");
                        }
                        had
                    } else {
                        false
                    };
                    if had_search {
                        self.reset_settings_scroll();
                    }
                } else {
                    if let Some(active_id) = self.state.active_tab {
                        if self.has_unsaved_settings_changes(active_id) {
                            self.request_settings_before_unload(
                                active_id,
                                PendingSettingsLeaveAction::NavigateUrl {
                                    url: section.url().to_string(),
                                    clear_search: true,
                                },
                                cx,
                            );
                            cx.notify();
                            return;
                        }
                        if let Some(st) = self.internal_pages.settings_tabs.get_mut(&active_id)
                            && !st.settings_search.input.is_empty()
                        {
                            st.settings_search.input.set_text("");
                        }
                        self.navigate_tab_normalized(active_id, section.url(), Some(cx));
                    }
                    self.sync_active_settings_view(section);
                    self.sync_session_persistence(Instant::now(), false);
                }
                cx.notify();
            }
            ResolvedLinkClick::Ignored => {}
        }
    }

    fn handle_settings_search_mouse_down(
        &mut self,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.address.blur();
        self.select_state.dismiss();
        let (was_focused, now_focused) = if let Some(st) = self.active_settings_state_mut() {
            st.search_engine_editor.blur_all();
            st.sites_settings_ui.blur();
            st.cancel_shortcut_recording();
            if matches!(st.link_click_edit, LinkClickEditState::Selecting { .. }) {
                st.link_click_edit = LinkClickEditState::Idle;
            }
            let was = st.settings_search.focused;
            st.settings_search.handle_mouse_down(
                f32::from(event.position.x),
                event.click_count,
                event.modifiers.shift,
                Instant::now(),
            );
            (was, st.settings_search.focused)
        } else {
            (false, false)
        };
        self.focus_handle.focus(window, cx);
        let _ = self.engine.focus_host();
        debug!(
            was_focused,
            now_focused,
            window_focused = self.focus_handle.is_focused(window),
            click_count = event.click_count,
            "Settings search mouse down"
        );
        cx.stop_propagation();
        cx.notify();
    }

    fn handle_settings_clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.select_state.dismiss();
        if let Some(st) = self.active_settings_state_mut() {
            st.search_engine_editor.blur_all();
            st.settings_search.input.set_text("");
            st.settings_search.focused = true;
            st.settings_search.stop_dragging();
            st.settings_search.caret_active_at = Instant::now();
            st.cancel_shortcut_recording();
            if matches!(st.link_click_edit, LinkClickEditState::Selecting { .. }) {
                st.link_click_edit = LinkClickEditState::Idle;
            }
            st.reset_scroll();
        }
        self.focus_handle.focus(window, cx);
        let _ = self.engine.focus_host();
        debug!(
            window_focused = self.focus_handle.is_focused(window),
            "Settings search cleared and focused"
        );
        cx.notify();
    }

    fn toggle_settings_select(
        &mut self,
        select_id: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.address.blur();
        if let Some(st) = self.active_settings_state_mut() {
            st.clear_transient_interaction();
        }
        self.focus_handle.focus(window, cx);
        self.select_state.toggle(select_id);
        cx.notify();
    }

    fn clear_settings_transient_and_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.address.blur();
        if let Some(st) = self.active_settings_state_mut() {
            st.clear_transient_interaction();
        }
        self.select_state.dismiss();
        self.focus_handle.focus(window, cx);
    }

    fn handle_search_engine_field_mouse_down(
        &mut self,
        field: crate::pages::SearchEngineEditorField,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.address.blur();
        self.select_state.dismiss();
        if let Some(st) = self.active_settings_state_mut() {
            st.settings_search.blur();
            st.cancel_shortcut_recording();
            if matches!(st.link_click_edit, LinkClickEditState::Selecting { .. }) {
                st.link_click_edit = LinkClickEditState::Idle;
            }
            st.search_engine_editor.handle_field_mouse_down(
                field,
                f32::from(event.position.x),
                event.click_count,
                event.modifiers.shift,
                Instant::now(),
            );
        }
        self.focus_handle.focus(window, cx);
        let _ = self.engine.focus_host();
        cx.stop_propagation();
        cx.notify();
    }

    fn handle_clear_search_engine_field(
        &mut self,
        field: crate::pages::SearchEngineEditorField,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.address.blur();
        self.select_state.dismiss();
        if let Some(st) = self.active_settings_state_mut() {
            st.settings_search.blur();
            st.search_engine_editor.clear_field(field, Instant::now());
            st.search_engine_editor.submit_attempted = false;
        }
        self.focus_handle.focus(window, cx);
        let _ = self.engine.focus_host();
        cx.notify();
    }

    fn handle_toggle_link_click_picker(
        &mut self,
        action: vetra_core::LinkOpenAction,
        replace_index: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.address.blur();
        self.select_state.dismiss();
        if let Some(st) = self.active_settings_state_mut() {
            st.settings_search.blur();
            st.cancel_shortcut_recording();
            let next = LinkClickEditState::Selecting {
                action,
                replace_index,
            };
            st.link_click_edit = if st.link_click_edit == next {
                LinkClickEditState::Idle
            } else {
                next
            };
        }
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    fn handle_select_link_click_gesture(
        &mut self,
        action: vetra_core::LinkOpenAction,
        replace_index: Option<usize>,
        gesture: vetra_core::LinkClickGesture,
        cx: &mut Context<Self>,
    ) {
        let Some(tab_id) = self.active_settings_tab_id() else {
            return;
        };
        let Some(st) = self.internal_pages.settings_tabs.get_mut(&tab_id) else {
            return;
        };
        match select_link_click_gesture(
            &mut st.link_click_edit,
            &mut self.settings.link_clicks,
            action,
            replace_index,
            gesture,
        ) {
            LinkClickSelectOutcome::SavedAndChanged => {
                self.persist_and_sync_settings(cx);
                cx.notify();
            }
            LinkClickSelectOutcome::NoChange | LinkClickSelectOutcome::ConflictPending => {
                cx.notify();
            }
        }
    }

    fn handle_reset_link_click_action(
        &mut self,
        action: vetra_core::LinkOpenAction,
        cx: &mut Context<Self>,
    ) {
        let Some(tab_id) = self.active_settings_tab_id() else {
            return;
        };
        let Some(st) = self.internal_pages.settings_tabs.get_mut(&tab_id) else {
            return;
        };
        match reset_link_click_action(
            &mut st.link_click_edit,
            &mut self.settings.link_clicks,
            action,
        ) {
            LinkClickSelectOutcome::SavedAndChanged => {
                self.persist_and_sync_settings(cx);
                cx.notify();
            }
            LinkClickSelectOutcome::NoChange | LinkClickSelectOutcome::ConflictPending => {
                cx.notify();
            }
        }
    }

    fn handle_confirm_link_click_conflict(&mut self, cx: &mut Context<Self>) {
        let confirmed = self
            .active_settings_tab_id()
            .and_then(|tab_id| self.internal_pages.settings_tabs.get_mut(&tab_id))
            .is_some_and(|st| {
                confirm_pending_link_click_conflict(
                    &mut st.link_click_edit,
                    &mut self.settings.link_clicks,
                )
            });
        if confirmed {
            self.persist_and_sync_settings(cx);
        }
        cx.notify();
    }

    fn handle_start_record_shortcut(
        &mut self,
        action: ShortcutAction,
        replace_index: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.address.blur();
        self.select_state.dismiss();
        if let Some(st) = self.active_settings_state_mut() {
            st.settings_search.blur();
            if matches!(st.link_click_edit, LinkClickEditState::Selecting { .. }) {
                st.link_click_edit = LinkClickEditState::Idle;
            }
            st.shortcut_edit = ShortcutEditState::Recording {
                action,
                replace_index,
            };
        }
        self.focus_handle.focus(window, cx);
        let _ = self.engine.focus_host();
        cx.notify();
    }

    fn handle_reset_shortcut_action(&mut self, action: ShortcutAction, cx: &mut Context<Self>) {
        match self.settings.shortcuts.reset_action(action, false) {
            Ok(()) => {
                if let Some(st) = self.active_settings_state_mut() {
                    st.shortcut_edit = ShortcutEditState::Idle;
                }
                self.persist_and_sync_shortcuts(cx);
            }
            Err((conflicting_shortcut, conflicting_action)) => {
                if let Some(st) = self.active_settings_state_mut() {
                    st.shortcut_edit = ShortcutEditState::Conflict {
                        action,
                        conflicting_action,
                        pending: PendingShortcutOp::ResetAction {
                            conflicting_shortcut,
                        },
                    };
                }
                cx.notify();
            }
        }
    }

    fn handle_reset_all_shortcuts(&mut self, cx: &mut Context<Self>) {
        if let Some(st) = self.active_settings_state_mut() {
            st.shortcut_edit = ShortcutEditState::Idle;
            st.link_click_edit = LinkClickEditState::Idle;
        }
        if are_all_shortcuts_and_link_clicks_default(
            &self.settings.shortcuts,
            &self.settings.link_clicks,
        ) {
            cx.notify();
        } else {
            self.settings.shortcuts.reset_all();
            self.settings.link_clicks.reset_all();
            self.persist_and_sync_shortcuts(cx);
        }
    }

    fn handle_confirm_shortcut_conflict(&mut self, cx: &mut Context<Self>) {
        let confirmed = self
            .active_settings_tab_id()
            .and_then(|tab_id| self.internal_pages.settings_tabs.get_mut(&tab_id))
            .is_some_and(|st| {
                confirm_pending_shortcut_conflict(
                    &mut st.shortcut_edit,
                    &mut self.settings.shortcuts,
                )
            });
        if confirmed {
            self.persist_and_sync_shortcuts(cx);
        } else {
            cx.notify();
        }
    }

    fn handle_request_clear_all_site_permissions(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_state.dismiss();
        let strings = self.settings.language.strings();
        self.open_single_danger_confirm_dialog(
            "clear-site-permissions-confirm",
            strings.sites_permissions_clear_confirm_title,
            strings.sites_permissions_clear_confirm_message,
            "clear-site-permissions-cancel",
            "clear-site-permissions-ok",
            strings.sites_permissions_clear_all,
            |this, cx| {
                this.clear_all_site_permissions_from_settings(cx);
            },
            window,
            cx,
        );
    }

    fn handle_add_site_mouse_down(
        &mut self,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.address.blur();
        self.select_state.dismiss();
        if let Some(st) = self.active_settings_state_mut() {
            st.settings_search.blur();
            st.search_engine_editor.blur_all();
            st.sites_settings_ui.add_site_input.handle_mouse_down(
                f32::from(event.position.x),
                event.click_count,
                event.modifiers.shift,
                Instant::now(),
            );
        }
        self.focus_handle.focus(window, cx);
        let _ = self.engine.focus_host();
        cx.stop_propagation();
        cx.notify();
    }

    fn handle_remove_link_click_gesture(
        &mut self,
        action: vetra_core::LinkOpenAction,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(st) = self.active_settings_state_mut() {
            st.link_click_edit = LinkClickEditState::Idle;
        }
        if self.settings.link_clicks.remove_gesture_at(action, index) {
            self.persist_and_sync_settings(cx);
        }
        cx.notify();
    }

    fn handle_remove_shortcut(
        &mut self,
        action: ShortcutAction,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(st) = self.active_settings_state_mut() {
            st.shortcut_edit = ShortcutEditState::Idle;
        }
        if self.settings.shortcuts.remove_shortcut_at(action, index) {
            self.persist_and_sync_shortcuts(cx);
        } else {
            cx.notify();
        }
    }

    fn handle_clear_add_site(&mut self, cx: &mut Context<Self>) {
        if let Some(st) = self.active_settings_state_mut() {
            st.sites_settings_ui.add_site_input.input.set_text("");
            st.sites_settings_ui.add_site_input.stop_dragging();
            st.sites_settings_ui.add_site_invalid = false;
        }
        cx.notify();
    }

    fn handle_dismiss_select(&mut self, cx: &mut Context<Self>) {
        if self.select_state.dismiss() {
            cx.notify();
        }
    }

    fn handle_select_language(
        &mut self,
        lang: Language,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_state.dismiss();
        self.set_language(lang, window, cx);
        cx.notify();
    }

    fn handle_inspect_search_engine(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_settings_transient_and_focus(window, cx);
        self.inspect_search_engine(id, cx);
    }

    fn handle_set_default_search_engine(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_settings_transient_and_focus(window, cx);
        self.set_default_search_engine_by_id(id, cx);
    }

    fn handle_restore_default_search_engines(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_settings_transient_and_focus(window, cx);
        self.restore_default_search_engines(cx);
    }

    fn handle_delete_search_engine(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_settings_transient_and_focus(window, cx);
        self.request_delete_inspected_search_engine(window, cx);
    }

    fn handle_cancel_search_engine_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.focus(window, cx);
        self.cancel_search_engine_edit(cx);
    }

    fn handle_save_search_engine_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.focus(window, cx);
        let _ = self.save_search_engine_edit(cx);
    }

    fn handle_select_history_retention(
        &mut self,
        retention: HistoryRetention,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_state.dismiss();
        self.request_set_history_retention(retention, window, cx);
        cx.notify();
    }

    fn handle_select_idle_unload_timeout(
        &mut self,
        timeout: IdleUnloadTimeout,
        cx: &mut Context<Self>,
    ) {
        self.select_state.dismiss();
        self.set_idle_unload_timeout(timeout, cx);
    }

    fn handle_select_close_tab_activation(
        &mut self,
        mode: vetra_core::CloseTabActivation,
        cx: &mut Context<Self>,
    ) {
        self.select_state.dismiss();
        self.set_close_tab_activation(mode, cx);
    }

    fn handle_dismiss_link_click_picker(&mut self, cx: &mut Context<Self>) {
        if let Some(st) = self.active_settings_state_mut()
            && matches!(st.link_click_edit, LinkClickEditState::Selecting { .. })
        {
            st.link_click_edit = LinkClickEditState::Idle;
            cx.notify();
        }
    }

    fn handle_cancel_link_click_edit(&mut self, cx: &mut Context<Self>) {
        if let Some(st) = self.active_settings_state_mut()
            && st.link_click_edit != LinkClickEditState::Idle
        {
            st.link_click_edit = LinkClickEditState::Idle;
            cx.notify();
        }
    }

    fn handle_cancel_shortcut_edit(&mut self, cx: &mut Context<Self>) {
        if let Some(st) = self.active_settings_state_mut()
            && st.shortcut_edit != ShortcutEditState::Idle
        {
            st.shortcut_edit = ShortcutEditState::Idle;
            cx.notify();
        }
    }

    fn handle_toggle_numbered_shortcuts(&mut self, cx: &mut Context<Self>) {
        if let Some(st) = self.active_settings_state_mut() {
            st.numbered_shortcuts_expanded = !st.numbered_shortcuts_expanded;
        }
        cx.notify();
    }

    fn handle_toggle_site_select(
        &mut self,
        id: &SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.address.blur();
        self.blur_active_settings_inputs();
        self.focus_handle.focus(window, cx);
        self.select_state.toggle(id.clone());
        cx.notify();
    }

    fn handle_set_site_permission(
        &mut self,
        origin: &str,
        perm: vetra_core::SitePermission,
        decision: Option<vetra_core::PermissionDecision>,
        cx: &mut Context<Self>,
    ) {
        self.select_state.dismiss();
        self.set_site_permission_from_settings(origin, perm, decision, cx);
    }

    fn handle_set_site_zoom(&mut self, origin: &str, zoom: Option<u16>, cx: &mut Context<Self>) {
        self.select_state.dismiss();
        self.set_site_zoom_from_settings(origin, zoom, cx);
    }

    fn handle_remove_site_permissions(&mut self, origin: &str, cx: &mut Context<Self>) {
        self.select_state.dismiss();
        self.remove_site_permissions_from_settings(origin, cx);
    }

    fn handle_set_default_permission(
        &mut self,
        perm: vetra_core::SitePermission,
        policy: vetra_core::DefaultPermissionPolicy,
        cx: &mut Context<Self>,
    ) {
        self.select_state.dismiss();
        self.set_default_permission_policy_from_settings(perm, policy, cx);
    }

    fn handle_set_default_zoom(&mut self, percent: u16, cx: &mut Context<Self>) {
        self.select_state.dismiss();
        self.set_default_zoom_from_settings(percent, cx);
    }

    fn handle_reset_default_permissions(&mut self, cx: &mut Context<Self>) {
        self.select_state.dismiss();
        self.reset_default_permissions_from_settings(cx);
    }

    fn handle_select_find_bar_position(
        &mut self,
        position: vetra_core::FindBarPosition,
        cx: &mut Context<Self>,
    ) {
        self.select_state.dismiss();
        self.set_find_bar_position(position, cx);
    }

    fn toggle_find_pos_sel(
        &mut self,
        _: &gpui::ClickEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_active_shortcut_recording();
        self.select_state.toggle("setting-find-bar-position-select");
        cx.notify();
    }

    fn toggle_find_shortcut_close(
        &mut self,
        _: &gpui::ClickEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_find_in_page_toggle_on_shortcut(
            !self.settings.find_in_page_toggle_on_shortcut,
            cx,
        );
    }

    fn toggle_addr_hist_sugg(
        &mut self,
        _: &gpui::ClickEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_address_bar_history_suggestions(
            !self.settings.address_bar_history_suggestions,
            cx,
        );
    }

    fn toggle_addr_bookmark_sugg(
        &mut self,
        _: &gpui::ClickEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_address_bar_bookmark_suggestions(
            !self.settings.address_bar_bookmark_suggestions,
            cx,
        );
    }

    fn toggle_addr_inline(&mut self, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.set_address_bar_inline_autocomplete(
            !self.settings.address_bar_inline_autocomplete,
            cx,
        );
    }

    fn toggle_addr_search(&mut self, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.set_address_bar_search_suggestions(!self.settings.address_bar_search_suggestions, cx);
    }

    fn toggle_addr_anon(&mut self, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.set_address_bar_search_suggestions_in_anonymous(
            !self.settings.address_bar_search_suggestions_in_anonymous,
            cx,
        );
    }

    fn handle_toggle_url_part_select(
        &mut self,
        part: vetra_core::UrlPart,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_active_shortcut_recording();
        self.select_state
            .toggle(crate::pages::url_part_select_id(part));
        cx.notify();
    }

    fn handle_select_url_part_mode(
        &mut self,
        part: vetra_core::UrlPart,
        mode: vetra_core::UrlPartDisplayMode,
        cx: &mut Context<Self>,
    ) {
        self.select_state.dismiss();
        self.set_url_part_display_mode(part, mode, cx);
    }

    fn toggle_unload_bg(&mut self, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.set_unload_background_tabs_on_startup(
            !self.settings.unload_background_tabs_on_startup,
            cx,
        );
    }

    fn toggle_defer_media(&mut self, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.set_defer_background_tab_media(!self.settings.defer_background_tab_media, cx);
    }

    fn toggle_auto_load(&mut self, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.set_auto_load_unloaded_tabs(!self.settings.auto_load_unloaded_tabs, cx);
    }

    fn toggle_prefer_related(
        &mut self,
        _: &gpui::ClickEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_prefer_related_tab_on_close(!self.settings.prefer_related_tab_on_close, cx);
    }

    fn toggle_alt_click(&mut self, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.set_alt_click_toggle_tab_load(!self.settings.alt_click_toggle_tab_load, cx);
    }

    fn toggle_mid_close(&mut self, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.set_middle_click_close_tab(!self.settings.middle_click_close_tab, cx);
    }

    fn toggle_tab_drag(&mut self, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.set_tab_drag_reorder(!self.settings.tab_drag_reorder, cx);
    }

    fn toggle_tab_wheel(&mut self, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.set_tab_bar_wheel_scroll(!self.settings.tab_bar_wheel_scroll, cx);
    }

    fn toggle_lang_sel(&mut self, _: &gpui::ClickEvent, win: &mut Window, cx: &mut Context<Self>) {
        self.toggle_settings_select("setting-language-select", win, cx);
    }

    fn toggle_hist_sel(&mut self, _: &gpui::ClickEvent, win: &mut Window, cx: &mut Context<Self>) {
        self.toggle_settings_select("setting-history-retention-select", win, cx);
    }

    fn toggle_idle_sel(&mut self, _: &gpui::ClickEvent, win: &mut Window, cx: &mut Context<Self>) {
        self.toggle_settings_select("setting-idle-unload-select", win, cx);
    }

    fn toggle_close_act_sel(
        &mut self,
        _: &gpui::ClickEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_settings_select("setting-close-tab-activation-select", win, cx);
    }

    fn on_cfg_animations(&mut self, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.set_animations(!self.settings.animations, cx);
    }

    fn on_cfg_sys_frame(&mut self, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.set_system_window_frame(!self.settings.system_window_frame, cx);
    }

    fn on_cfg_restore(&mut self, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.set_restore_previous_tabs(!self.settings.restore_previous_tabs, cx);
    }

    fn on_cfg_ask_dl(&mut self, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_ask_where_to_save_downloads(cx);
    }

    fn on_cfg_restore_se(
        &mut self,
        _: &gpui::ClickEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.handle_restore_default_search_engines(win, cx);
    }

    fn on_cfg_se_field_down(
        &mut self,
        (field, event): &(crate::pages::SearchEngineEditorField, gpui::MouseDownEvent),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.handle_search_engine_field_mouse_down(*field, event, window, cx);
    }

    fn on_cfg_site_perm(
        &mut self,
        (origin, perm, decision): &(
            String,
            vetra_core::SitePermission,
            Option<vetra_core::PermissionDecision>,
        ),
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.handle_set_site_permission(origin, *perm, *decision, cx);
    }

    fn on_cfg_site_zoom(
        &mut self,
        (origin, zoom): &(String, Option<u16>),
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.handle_set_site_zoom(origin, *zoom, cx);
    }

    fn on_cfg_rm_site<S: AsRef<str>>(
        &mut self,
        origin: &S,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.handle_remove_site_permissions(origin.as_ref(), cx);
    }

    fn on_cfg_clear_sites(
        &mut self,
        _: &gpui::ClickEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.handle_request_clear_all_site_permissions(win, cx);
    }

    fn on_cfg_site_exp<S: AsRef<str>>(
        &mut self,
        origin: &S,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_site_expanded(origin.as_ref().to_string(), cx);
    }

    fn on_cfg_confirm_lc(&mut self, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.handle_confirm_link_click_conflict(cx);
    }

    fn on_cfg_confirm_sc(&mut self, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.handle_confirm_shortcut_conflict(cx);
    }

    fn on_cfg_num_sc(&mut self, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.handle_toggle_numbered_shortcuts(cx);
    }

    fn on_cfg_start_add_se(
        &mut self,
        _: &gpui::ClickEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.start_add_search_engine(win, cx);
    }

    fn on_cfg_del_se(&mut self, _: &gpui::ClickEvent, win: &mut Window, cx: &mut Context<Self>) {
        self.handle_delete_search_engine(win, cx);
    }

    fn on_cfg_cancel_se(&mut self, _: &gpui::ClickEvent, win: &mut Window, cx: &mut Context<Self>) {
        self.handle_cancel_search_engine_edit(win, cx);
    }

    fn on_cfg_save_se(&mut self, _: &gpui::ClickEvent, win: &mut Window, cx: &mut Context<Self>) {
        self.handle_save_search_engine_edit(win, cx);
    }

    fn on_cfg_dismiss_lc(
        &mut self,
        _: &gpui::MouseDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.handle_dismiss_link_click_picker(cx);
    }

    fn on_cfg_reset_def_perms(
        &mut self,
        _: &gpui::ClickEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.handle_reset_default_permissions(cx);
    }

    fn on_cfg_dismiss_sel<E: ?Sized>(&mut self, _: &E, _: &mut Window, cx: &mut Context<Self>) {
        self.handle_dismiss_select(cx);
    }

    fn on_cfg_clear_search(
        &mut self,
        _: &gpui::ClickEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.handle_settings_clear_search(win, cx);
    }

    fn build_tab_settings_callbacks(cx: &mut Context<Self>) -> TabSettingsCallbacks {
        TabSettingsCallbacks {
            toggle_auto_load_unloaded: box_cb(cx, Self::toggle_auto_load),
            toggle_idle_unload_select: box_cb(cx, Self::toggle_idle_sel),
            dismiss_idle_unload_select: box_cb(cx, Self::on_cfg_dismiss_sel),
            select_idle_unload_timeout: rc_cb(cx, |w, &t, _, cx| {
                w.handle_select_idle_unload_timeout(t, cx);
            }),
            toggle_prefer_related_tab_on_close: box_cb(cx, Self::toggle_prefer_related),
            toggle_close_tab_activation_select: box_cb(cx, Self::toggle_close_act_sel),
            dismiss_close_tab_activation_select: box_cb(cx, Self::on_cfg_dismiss_sel),
            select_close_tab_activation: rc_cb(cx, |w, &m, _, cx| {
                w.handle_select_close_tab_activation(m, cx);
            }),
            reset_tabs_startup: box_cb(cx, |w, _, _, cx| w.reset_tabs_startup_settings(cx)),
            reset_tabs_background: box_cb(cx, |w, _, _, cx| w.reset_tabs_background_settings(cx)),
            reset_tabs_closing: box_cb(cx, |w, _, _, cx| w.reset_tabs_closing_settings(cx)),
        }
    }

    fn build_address_bar_settings_callbacks(cx: &mut Context<Self>) -> AddressBarSettingsCallbacks {
        AddressBarSettingsCallbacks {
            history_suggestions: box_cb(cx, Self::toggle_addr_hist_sugg),
            bookmark_suggestions: box_cb(cx, Self::toggle_addr_bookmark_sugg),
            inline_autocomplete: box_cb(cx, Self::toggle_addr_inline),
            search_suggestions: box_cb(cx, Self::toggle_addr_search),
            search_suggestions_anonymous: box_cb(cx, Self::toggle_addr_anon),
            toggle_url_part_select: rc_cb(cx, |w, &part, win, cx| {
                w.handle_toggle_url_part_select(part, win, cx);
            }),
            dismiss_url_part_select: box_cb(cx, Self::on_cfg_dismiss_sel),
            select_url_part_mode: rc_cb(cx, |w, &(part, mode), _, cx| {
                w.handle_select_url_part_mode(part, mode, cx);
            }),
            reset_url_parts: box_cb(cx, |w, _, _, cx| w.reset_url_parts(cx)),
        }
    }

    fn build_search_engine_settings_callbacks(
        cx: &mut Context<Self>,
    ) -> SearchEngineSettingsCallbacks {
        SearchEngineSettingsCallbacks {
            inspect: rc_cb(cx, Self::handle_inspect_search_engine),
            set_default: rc_cb(cx, Self::handle_set_default_search_engine),
            start_add: box_cb(cx, Self::on_cfg_start_add_se),
            restore_defaults: box_cb(cx, Self::on_cfg_restore_se),
            field_mouse_down: rc_cb(cx, Self::on_cfg_se_field_down),
            clear_field: rc_cb(cx, |w, &f, win, cx| {
                w.handle_clear_search_engine_field(f, win, cx);
            }),
            delete: box_cb(cx, Self::on_cfg_del_se),
            cancel_edit: box_cb(cx, Self::on_cfg_cancel_se),
            save_edit: box_cb(cx, Self::on_cfg_save_se),
            toggle_find_bar_position_select: box_cb(cx, Self::toggle_find_pos_sel),
            dismiss_find_bar_position_select: box_cb(cx, Self::on_cfg_dismiss_sel),
            select_find_bar_position: rc_cb(cx, |w, &pos, _, cx| {
                w.handle_select_find_bar_position(pos, cx);
            }),
            toggle_find_in_page_toggle_on_shortcut: box_cb(cx, Self::toggle_find_shortcut_close),
            reset_find_in_page: box_cb(cx, |w, _, _, cx| w.reset_find_in_page_settings(cx)),
        }
    }

    fn build_link_click_settings_callbacks(cx: &mut Context<Self>) -> LinkClickSettingsCallbacks {
        LinkClickSettingsCallbacks {
            toggle_picker: rc_cb(cx, |w, &(a, i), win, cx| {
                w.handle_toggle_link_click_picker(a, i, win, cx);
            }),
            dismiss_picker: rc_cb(cx, Self::on_cfg_dismiss_lc),
            select_gesture: rc_cb(cx, |w, &(a, i, g), _, cx| {
                w.handle_select_link_click_gesture(a, i, g, cx);
            }),
            remove_gesture: rc_cb(cx, |w, &(a, i), _, cx| {
                w.handle_remove_link_click_gesture(a, i, cx);
            }),
            reset_action: rc_cb(cx, |w, &a, _, cx| {
                w.handle_reset_link_click_action(a, cx);
            }),
            confirm_conflict: box_cb(cx, Self::on_cfg_confirm_lc),
            cancel_edit: box_cb(cx, |w, _, _, cx| {
                w.handle_cancel_link_click_edit(cx);
            }),
        }
    }

    fn build_site_settings_callbacks(cx: &mut Context<Self>) -> SiteSettingsCallbacks {
        SiteSettingsCallbacks {
            toggle_site_select: rc_cb(cx, Self::handle_toggle_site_select),
            dismiss_site_select: rc_cb(cx, Self::on_cfg_dismiss_sel),
            set_site_permission: rc_cb(cx, Self::on_cfg_site_perm),
            set_site_zoom: rc_cb(cx, Self::on_cfg_site_zoom),
            remove_site_permissions: rc_cb(cx, Self::on_cfg_rm_site),
            request_clear_all_site_permissions: rc_cb(cx, Self::on_cfg_clear_sites),
            set_default_permission: rc_cb(cx, |w, &(p, pol), _, cx| {
                w.handle_set_default_permission(p, pol, cx);
            }),
            set_default_zoom: rc_cb(cx, |w, &pct, _, cx| w.handle_set_default_zoom(pct, cx)),
            reset_default_permissions: rc_cb(cx, Self::on_cfg_reset_def_perms),
            toggle_add_site_form: box_cb(cx, |w, _, win, cx| w.toggle_add_site_form(win, cx)),
            add_site_mouse_down: box_cb(cx, Self::handle_add_site_mouse_down),
            clear_add_site: box_cb(cx, |w, _, _, cx| w.handle_clear_add_site(cx)),
            submit_add_site: box_cb(cx, |w, _, _, cx| w.submit_add_site(cx)),
            toggle_site_expanded: rc_cb(cx, Self::on_cfg_site_exp),
            toggle_default_group_expanded: rc_cb(cx, |w, &g, _, cx| {
                w.toggle_default_group_expanded(g, cx);
            }),
        }
    }

    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "rc_cb expects a reference parameter"
    )]
    fn on_cfg_select_section(
        &mut self,
        &(s, d): &(SettingsSection, LinkClickDisposition),
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.handle_settings_select_section(s, d, win, cx);
    }

    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "rc_cb expects a reference parameter"
    )]
    fn on_cfg_select_history_retention(
        &mut self,
        &r: &vetra_core::HistoryRetention,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.handle_select_history_retention(r, win, cx);
    }

    fn on_cfg_start_record_shortcut(
        &mut self,
        &(a, i): &(ShortcutAction, Option<usize>),
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.handle_start_record_shortcut(a, i, win, cx);
    }

    fn build_settings_page_actions(cx: &mut Context<Self>) -> SettingsPageActions {
        let se = Self::build_search_engine_settings_callbacks(cx);
        let addr = Self::build_address_bar_settings_callbacks(cx);
        let tabs = Self::build_tab_settings_callbacks(cx);
        let lc = Self::build_link_click_settings_callbacks(cx);
        let sites = Self::build_site_settings_callbacks(cx);
        SettingsPageActions {
            select_section: rc_cb(cx, Self::on_cfg_select_section),
            search_mouse_down: box_cb(cx, Self::handle_settings_search_mouse_down),
            clear_search: box_cb(cx, Self::on_cfg_clear_search),
            toggle_language_select: box_cb(cx, Self::toggle_lang_sel),
            dismiss_language_select: box_cb(cx, Self::on_cfg_dismiss_sel),
            select_language: rc_cb(cx, |w, &l, win, cx| w.handle_select_language(l, win, cx)),
            inspect_search_engine: se.inspect,
            set_default_search_engine: se.set_default,
            start_add_search_engine: se.start_add,
            restore_default_search_engines: se.restore_defaults,
            search_engine_field_mouse_down: se.field_mouse_down,
            clear_search_engine_field: se.clear_field,
            delete_search_engine: se.delete,
            cancel_search_engine_edit: se.cancel_edit,
            save_search_engine_edit: se.save_edit,
            toggle_find_bar_position_select: se.toggle_find_bar_position_select,
            dismiss_find_bar_position_select: se.dismiss_find_bar_position_select,
            select_find_bar_position: se.select_find_bar_position,
            toggle_find_in_page_toggle_on_shortcut: se.toggle_find_in_page_toggle_on_shortcut,
            reset_find_in_page: se.reset_find_in_page,
            toggle_address_bar_history_suggestions: addr.history_suggestions,
            toggle_address_bar_bookmark_suggestions: addr.bookmark_suggestions,
            toggle_address_bar_inline_autocomplete: addr.inline_autocomplete,
            toggle_address_bar_search_suggestions: addr.search_suggestions,
            toggle_address_bar_search_suggestions_anonymous: addr.search_suggestions_anonymous,
            toggle_url_part_select: addr.toggle_url_part_select,
            dismiss_url_part_select: addr.dismiss_url_part_select,
            select_url_part_mode: addr.select_url_part_mode,
            reset_url_parts: addr.reset_url_parts,
            toggle_animations: box_cb(cx, Self::on_cfg_animations),
            toggle_system_window_frame: box_cb(cx, Self::on_cfg_sys_frame),
            toggle_restore_tabs: box_cb(cx, Self::on_cfg_restore),
            toggle_unload_bg_tabs_on_startup: box_cb(cx, Self::toggle_unload_bg),
            reset_tabs_startup: tabs.reset_tabs_startup,
            toggle_defer_bg_tab_media: box_cb(cx, Self::toggle_defer_media),
            reset_tabs_background: tabs.reset_tabs_background,
            toggle_history_retention_select: box_cb(cx, Self::toggle_hist_sel),
            dismiss_history_retention_select: box_cb(cx, Self::on_cfg_dismiss_sel),
            select_history_retention: rc_cb(cx, Self::on_cfg_select_history_retention),
            choose_downloads_dir: box_cb(cx, |w, _, win, cx| w.choose_downloads_dir(win, cx)),
            reset_downloads_dir: box_cb(cx, |w, _, _, cx| w.reset_downloads_dir(cx)),
            toggle_ask_where_to_save_downloads: box_cb(cx, Self::on_cfg_ask_dl),
            toggle_auto_load_unloaded: tabs.toggle_auto_load_unloaded,
            toggle_idle_unload_select: tabs.toggle_idle_unload_select,
            dismiss_idle_unload_select: tabs.dismiss_idle_unload_select,
            select_idle_unload_timeout: tabs.select_idle_unload_timeout,
            toggle_prefer_related_tab_on_close: tabs.toggle_prefer_related_tab_on_close,
            toggle_close_tab_activation_select: tabs.toggle_close_tab_activation_select,
            dismiss_close_tab_activation_select: tabs.dismiss_close_tab_activation_select,
            select_close_tab_activation: tabs.select_close_tab_activation,
            reset_tabs_closing: tabs.reset_tabs_closing,
            toggle_alt_click_toggle_tab_load: box_cb(cx, Self::toggle_alt_click),
            toggle_middle_click_close_tab: box_cb(cx, Self::toggle_mid_close),
            toggle_tab_drag_reorder: box_cb(cx, Self::toggle_tab_drag),
            toggle_tab_bar_wheel_scroll: box_cb(cx, Self::toggle_tab_wheel),
            toggle_link_click_picker: lc.toggle_picker,
            dismiss_link_click_picker: lc.dismiss_picker,
            select_link_click_gesture: lc.select_gesture,
            remove_link_click_gesture: lc.remove_gesture,
            reset_link_click_action: lc.reset_action,
            confirm_link_click_conflict: lc.confirm_conflict,
            cancel_link_click_edit: lc.cancel_edit,
            start_record_shortcut: rc_cb(cx, Self::on_cfg_start_record_shortcut),
            remove_shortcut: rc_cb(cx, |w, &(a, i), _, cx| w.handle_remove_shortcut(a, i, cx)),
            reset_shortcut_action: rc_cb(cx, |w, &a, _, cx| {
                w.handle_reset_shortcut_action(a, cx);
            }),
            reset_all_shortcuts: box_cb(cx, |w, _, _, cx| w.handle_reset_all_shortcuts(cx)),
            confirm_shortcut_conflict: box_cb(cx, Self::on_cfg_confirm_sc),
            cancel_shortcut_edit: box_cb(cx, |w, _, _, cx| w.handle_cancel_shortcut_edit(cx)),
            toggle_numbered_shortcuts: box_cb(cx, Self::on_cfg_num_sc),
            restart_app: box_cb(cx, |w, _, win, cx| w.restart_app(win, cx)),
            open_settings_file: box_cb(cx, |w, _, _, cx| w.reveal_settings_file(cx)),
            toggle_site_select: sites.toggle_site_select,
            dismiss_site_select: sites.dismiss_site_select,
            set_site_permission: sites.set_site_permission,
            set_site_zoom: sites.set_site_zoom,
            remove_site_permissions: sites.remove_site_permissions,
            request_clear_all_site_permissions: sites.request_clear_all_site_permissions,
            set_default_permission: sites.set_default_permission,
            set_default_zoom: sites.set_default_zoom,
            reset_default_permissions: sites.reset_default_permissions,
            toggle_add_site_form: sites.toggle_add_site_form,
            add_site_mouse_down: sites.add_site_mouse_down,
            clear_add_site: sites.clear_add_site,
            submit_add_site: sites.submit_add_site,
            toggle_site_expanded: sites.toggle_site_expanded,
            toggle_default_group_expanded: sites.toggle_default_group_expanded,
        }
    }

    pub(super) fn render_settings_internal_page(
        &mut self,
        active_section: SettingsSection,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.sync_active_settings_view(active_section);
        let settings_tab_id = self.state.active_tab?;
        let page_data = self.build_settings_page_data(settings_tab_id, active_section, cx);
        let page_actions = Self::build_settings_page_actions(cx);
        Some(render_settings_page(page_data, page_actions).into_any_element())
    }
}
