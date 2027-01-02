use super::*;
use crate::dialogs::{
    EXTENSION_ACTION_POPUP_GAP_BELOW_BAR_PX, EXTENSION_ACTION_POPUP_HEIGHT_PX,
    EXTENSION_ACTION_POPUP_SLIDE_OFFSET_PX, EXTENSION_ACTION_POPUP_WIDTH_PX,
    EXTENSIONS_POPUP_GAP_BELOW_BAR_PX, EXTENSIONS_POPUP_SLIDE_OFFSET_PX, EXTENSIONS_POPUP_WIDTH_PX,
    ExtensionActionPopupView, ExtensionsPopupCallbacks, ExtensionsPopupView,
    extensions_popup_height,
};
use crate::pages::{ExtensionsPageActions, ExtensionsPageData, render_extensions_page};
use crate::platform::{
    OpenFileDialogStrings, show_open_files_dialog_blocking, show_pick_folder_dialog_blocking,
};
use vetra_core::{ExtensionActionState, ExtensionInfo};

const CHROME_WEB_STORE_URL: &str = "https://chromewebstore.google.com/";

pub(super) struct ExtensionPopupSlot<V: 'static> {
    pub(super) window: Option<WindowHandle<V>>,
    pub(super) hwnd: usize,
    pub(super) closing_window: Option<WindowHandle<V>>,
    pub(super) closing_hwnd: usize,
    pub(super) opening: bool,
    pub(super) open_gen: u64,
    pub(super) closed_at: Option<Instant>,
}

impl<V: 'static> Default for ExtensionPopupSlot<V> {
    fn default() -> Self {
        Self {
            window: None,
            hwnd: 0,
            closing_window: None,
            closing_hwnd: 0,
            opening: false,
            open_gen: 0,
            closed_at: None,
        }
    }
}

pub(super) struct ExtensionsUiState {
    pub(super) bridge_available: bool,
    pub(super) extensions: Vec<ExtensionInfo>,
    pub(super) actions_by_tab: HashMap<Option<TabId>, Vec<ExtensionActionState>>,
    pub(super) icons: HashMap<String, Arc<RenderImage>>,
    pub(super) requested_icons: HashSet<String>,
    pub(super) last_error: Option<String>,
    pub(super) popup: ExtensionPopupSlot<ExtensionsPopupView>,
    pub(super) action_popup: ExtensionPopupSlot<ExtensionActionPopupView>,
}

impl ExtensionsUiState {
    pub(super) fn new(bridge_available: bool) -> Self {
        Self {
            bridge_available,
            extensions: Vec::new(),
            actions_by_tab: HashMap::new(),
            icons: HashMap::new(),
            requested_icons: HashSet::new(),
            last_error: None,
            popup: ExtensionPopupSlot::default(),
            action_popup: ExtensionPopupSlot::default(),
        }
    }
}

impl VetraWindow {
    pub(super) fn refresh_extensions_state(&self) {
        let _ = self.engine.refresh_extensions();
        let _ = self.engine.refresh_extension_actions(self.state.active_tab);
    }

    pub(super) fn refresh_extension_actions_for_active_tab(&self) {
        let _ = self.engine.refresh_extension_actions(self.state.active_tab);
    }

    pub(super) fn handle_extensions_list_updated(
        &mut self,
        extensions: Vec<ExtensionInfo>,
        bridge_available: bool,
        cx: &mut Context<Self>,
    ) {
        self.extensions.bridge_available = bridge_available;
        let active_tab = self.state.active_tab;
        for ext in &extensions {
            if self.extensions.requested_icons.insert(ext.id.clone()) {
                let _ = self.engine.request_extension_icon(&ext.id, active_tab);
            }
        }
        let valid_ids: HashSet<&str> = extensions.iter().map(|e| e.id.as_str()).collect();
        self.extensions
            .icons
            .retain(|id, _| valid_ids.contains(id.as_str()));
        self.extensions
            .requested_icons
            .retain(|id| valid_ids.contains(id.as_str()));
        self.extensions.extensions = extensions;
        self.sync_extensions_popup_contents(cx);
        cx.notify();
    }

    pub(super) fn handle_extension_actions_updated(
        &mut self,
        tab_id: Option<TabId>,
        actions: Vec<ExtensionActionState>,
        cx: &mut Context<Self>,
    ) {
        self.extensions.actions_by_tab.insert(tab_id, actions);
        self.sync_extensions_popup_contents(cx);
        cx.notify();
    }

    pub(super) fn handle_extension_icon_updated(
        &mut self,
        extension_id: &str,
        png_bytes: &[u8],
        cx: &mut Context<Self>,
    ) {
        if let Some(decoded) = decode_favicon_render_image(png_bytes, cx) {
            self.extensions
                .icons
                .insert(extension_id.to_string(), decoded);
            self.sync_extensions_popup_contents(cx);
            cx.notify();
        }
    }

    pub(super) fn handle_extension_install_completed(
        &mut self,
        ok: bool,
        error: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if ok {
            self.extensions.last_error = None;
            self.refresh_extensions_state();
        } else {
            self.extensions.last_error = error.or_else(|| Some("Extension install failed".into()));
        }
        cx.notify();
    }

    pub(super) fn handle_extension_action_popup_requested(
        &mut self,
        popup_url: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_extension_action_popup(popup_url, window, cx);
    }

    pub(super) fn actions_map_for_active_tab(&self) -> HashMap<String, ExtensionActionState> {
        let list = self
            .extensions
            .actions_by_tab
            .get(&self.state.active_tab)
            .or_else(|| self.extensions.actions_by_tab.get(&None));
        let mut map = HashMap::new();
        if let Some(items) = list {
            for item in items {
                map.insert(item.extension_id.clone(), item.clone());
            }
        }
        map
    }

    pub(super) fn pinned_toolbar_extensions(&self) -> Vec<ExtensionInfo> {
        let mut out = Vec::new();
        for pinned_id in &self.settings.pinned_extensions {
            if let Some(ext) = self
                .extensions
                .extensions
                .iter()
                .find(|e| e.id == *pinned_id && e.enabled && e.has_action)
            {
                out.push(ext.clone());
            }
        }
        out
    }

    pub(super) fn toggle_extension_pinned(&mut self, extension_id: &str, cx: &mut Context<Self>) {
        if let Some(pos) = self
            .settings
            .pinned_extensions
            .iter()
            .position(|id| id == extension_id)
        {
            self.settings.pinned_extensions.remove(pos);
        } else {
            self.settings
                .pinned_extensions
                .push(extension_id.to_string());
        }
        self.persist_and_sync_settings(cx);
        self.sync_extensions_popup_contents(cx);
        cx.notify();
    }

    pub(super) fn click_extension_action_ui(&mut self, extension_id: &str, cx: &mut Context<Self>) {
        let _ = self
            .engine
            .click_extension_action(self.state.active_tab, extension_id);
        cx.notify();
    }

    pub(super) fn is_extensions_popup_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(
            self.extensions.popup.opening,
            self.extensions.popup.window,
            cx,
        )
    }

    pub(super) fn is_extension_action_popup_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(
            self.extensions.action_popup.opening,
            self.extensions.action_popup.window,
            cx,
        )
    }

    pub(super) fn sync_extensions_popup_contents(&mut self, cx: &mut Context<Self>) {
        let Some(handle) = self.extensions.popup.window else {
            return;
        };
        let extensions = self.extensions.extensions.clone();
        let actions = self.actions_map_for_active_tab();
        let pinned_ids = self.settings.pinned_extensions.clone();
        let icons = self.extensions.icons.clone();
        let _ = handle.update(cx, |view, win, cx| {
            view.update_state(extensions, actions, pinned_ids, icons, cx);
            win.refresh();
        });
    }

    pub(super) fn close_extensions_popup(&mut self, immediate: bool, cx: &mut Context<Self>) {
        self.extensions.popup.open_gen = self.extensions.popup.open_gen.wrapping_add(1);
        self.extensions.popup.opening = false;
        let disposition = advance_popup_close_slots(
            &mut self.extensions.popup.window,
            &mut self.extensions.popup.hwnd,
            &mut self.extensions.popup.closing_window,
            &mut self.extensions.popup.closing_hwnd,
            &mut self.close_confirm.active_popup_hwnds,
            immediate,
            self.settings.animations,
        );
        let closing_hwnd = self.extensions.popup.closing_hwnd;
        self.finish_popup_close_disposition(
            disposition,
            Some(closing_hwnd),
            true,
            |this, closing| {
                if this.extensions.popup.closing_window == Some(closing) {
                    this.extensions.popup.closing_window = None;
                    let h = this.extensions.popup.closing_hwnd;
                    this.extensions.popup.closing_hwnd = 0;
                    if h != 0 {
                        this.close_confirm.active_popup_hwnds.retain(|&x| x != h);
                    }
                }
            },
            |view, _win, on_done, cx| view.begin_exit(on_done, cx),
            cx,
        );
        cx.notify();
    }

    pub(super) fn close_extension_action_popup(&mut self, immediate: bool, cx: &mut Context<Self>) {
        self.extensions.action_popup.open_gen =
            self.extensions.action_popup.open_gen.wrapping_add(1);
        self.extensions.action_popup.opening = false;
        let _ = self.engine.close_extension_popup();
        let disposition = advance_popup_close_slots(
            &mut self.extensions.action_popup.window,
            &mut self.extensions.action_popup.hwnd,
            &mut self.extensions.action_popup.closing_window,
            &mut self.extensions.action_popup.closing_hwnd,
            &mut self.close_confirm.active_popup_hwnds,
            immediate,
            self.settings.animations,
        );
        let closing_hwnd = self.extensions.action_popup.closing_hwnd;
        self.finish_popup_close_disposition(
            disposition,
            Some(closing_hwnd),
            true,
            |this, closing| {
                if this.extensions.action_popup.closing_window == Some(closing) {
                    this.extensions.action_popup.closing_window = None;
                    let h = this.extensions.action_popup.closing_hwnd;
                    this.extensions.action_popup.closing_hwnd = 0;
                    if h != 0 {
                        this.close_confirm.active_popup_hwnds.retain(|&x| x != h);
                    }
                }
            },
            |view, _win, on_done, cx| view.begin_exit(on_done, cx),
            cx,
        );
        cx.notify();
    }

    pub(super) fn toggle_extensions_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_extensions_popup_open(cx) {
            self.close_extensions_popup(false, cx);
            return;
        }
        if was_menu_recently_closed(self.extensions.popup.closed_at, Instant::now()) {
            return;
        }
        self.open_extensions_popup(window, cx);
    }

    fn compute_extensions_popup_anchor(
        &self,
        window: &Window,
        parent_scale: f32,
        popup_w: f32,
        gap_below: f32,
    ) -> (f32, f32) {
        let ext_bounds = self
            .toolbar
            .item_bounds
            .get(&ToolbarItemKey {
                item: ToolbarItem::Extensions,
                occurrence: 0,
            })
            .and_then(|slot| *slot.borrow());
        let menu_bounds = self
            .toolbar
            .item_bounds
            .get(&ToolbarItemKey {
                item: ToolbarItem::Menu,
                occurrence: 0,
            })
            .and_then(|slot| *slot.borrow());
        if let Some(b) = ext_bounds.or(menu_bounds) {
            (
                (f32::from(b.right()) - popup_w).max(8.0),
                f32::from(b.bottom()) + gap_below,
            )
        } else {
            let win_size = window.viewport_size();
            let fallback_y =
                vetra_core::num::i32_to_f32(self.last_viewport.borrow().y) / parent_scale.max(0.01);
            (
                (f32::from(win_size.width) - popup_w - 8.0).max(8.0),
                fallback_y.max(76.0) + gap_below,
            )
        }
    }

    fn build_extensions_popup_callbacks(cx: &Context<Self>) -> ExtensionsPopupCallbacks {
        let parent_entity = cx.entity().downgrade();
        let make_id_cb = |f: fn(&mut VetraWindow, String, &mut Context<VetraWindow>)| {
            let parent = parent_entity.clone();
            Rc::new(move |id: String, app: &mut App| {
                let parent = parent.clone();
                app.spawn(async move |cx| {
                    let _ = parent.update(cx, |this, cx| f(this, id, cx));
                })
                .detach();
            })
        };
        let make_unit_cb = |f: fn(&mut VetraWindow, &mut Context<VetraWindow>)| {
            let parent = parent_entity.clone();
            Rc::new(move |app: &mut App| {
                let parent = parent.clone();
                app.spawn(async move |cx| {
                    let _ = parent.update(cx, f);
                })
                .detach();
            })
        };
        ExtensionsPopupCallbacks {
            click_extension: make_id_cb(|this, id, cx| {
                this.close_extensions_popup(false, cx);
                this.click_extension_action_ui(&id, cx);
            }),
            toggle_pin: make_id_cb(|this, id, cx| {
                this.toggle_extension_pinned(&id, cx);
            }),
            open_manage: make_unit_cb(|this, cx| {
                this.close_extensions_popup(false, cx);
                this.open_internal_tab(InternalPage::Extensions, cx);
            }),
            dismiss: make_unit_cb(|this, cx| {
                this.close_extensions_popup(false, cx);
            }),
        }
    }

    pub(super) fn open_extensions_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_all_popup_menus(cx);
        self.refresh_extensions_state();
        let parent_hwnd = raw_window_hwnd_usize(window);
        let parent_scale = window.scale_factor();
        let extensions = self.extensions.extensions.clone();
        let enabled_count = extensions.iter().filter(|e| e.enabled).count();
        let actions = self.actions_map_for_active_tab();
        let pinned_ids = self.settings.pinned_extensions.clone();
        let icons = self.extensions.icons.clone();
        let popup_w = EXTENSIONS_POPUP_WIDTH_PX;
        let popup_h = extensions_popup_height(enabled_count);

        let parent_bounds = window.bounds();
        let area_bounds = window.display(cx).map_or(parent_bounds, |d| d.bounds());
        let area_px = PopupAreaPx::from_logical_bounds(area_bounds, parent_scale);
        let (local_x, local_y) = self.compute_extensions_popup_anchor(
            window,
            parent_scale,
            popup_w,
            EXTENSIONS_POPUP_GAP_BELOW_BAR_PX,
        );
        let anchor_screen_px =
            client_point_to_screen_px(parent_hwnd, local_x, local_y, parent_scale);

        let popup_x = (f32::from(parent_bounds.origin.x) + local_x).max(0.0);
        let popup_y = f32::from(parent_bounds.origin.y) + local_y;
        let popup_bounds = gpui::Bounds {
            origin: gpui::point(px(popup_x), px(popup_y)),
            size: gpui::size(px(popup_w), px(popup_h)),
        };

        let callbacks = Self::build_extensions_popup_callbacks(cx);
        let palette = self.ui_palette();
        let language = self.settings.language;
        let animations_enabled = self.settings.animations;
        self.extensions.popup.open_gen = self.extensions.popup.open_gen.wrapping_add(1);
        let open_gen = self.extensions.popup.open_gen;
        self.extensions.popup.opening = true;
        self.bump_animation_pacing();
        cx.notify();

        let bg_test = is_background_test_mode();
        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-extensions-popup", false, None),
            move |_win, cx| {
                cx.new(|cx| {
                    ExtensionsPopupView::new(
                        &palette,
                        language,
                        extensions,
                        actions,
                        pinned_ids,
                        icons,
                        animations_enabled,
                        callbacks,
                        cx,
                    )
                })
            },
        );

        Self::spawn_extensions_popup_present(
            open_task,
            open_gen,
            parent_scale,
            anchor_screen_px,
            (popup_x, popup_y),
            (popup_w, popup_h),
            area_px,
            animations_enabled,
            bg_test,
            cx,
        );
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "forwards precomputed popup geometry, anchor, and open task to async presenter"
    )]
    fn spawn_extensions_popup_present(
        open_task: gpui::Task<gpui::Result<WindowHandle<ExtensionsPopupView>>>,
        open_gen: u64,
        parent_scale: f32,
        anchor_screen_px: Option<(i32, i32)>,
        fallback_logical_origin: (f32, f32),
        popup_size: (f32, f32),
        area_px: PopupAreaPx,
        animations_enabled: bool,
        bg_test: bool,
        cx: &mut Context<Self>,
    ) {
        let (popup_w, popup_h) = popup_size;
        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, parent_scale));
                let mut should_close = false;
                let _ = this.update(cx, |view, cx| {
                    if view.extensions.popup.open_gen != open_gen {
                        view.extensions.popup.opening = false;
                        should_close = true;
                        return;
                    }
                    view.extensions.popup.opening = false;
                    view.extensions.popup.window = Some(handle);
                    view.extensions.popup.hwnd = popup_hwnd;
                    view.spawn_popup_dismiss_watcher(popup_hwnd, cx);
                });
                if should_close {
                    let _ = handle.update(cx, |_, win, _| {
                        remove_gpui_window_cleanly(win);
                    });
                    return;
                }
                let spec = PopupPresentSpec {
                    popup_hwnd,
                    style: PopupHwndStyle::FramelessMenu { topmost: true },
                    anchor_screen_px,
                    fallback_logical_origin,
                    width_logical: popup_w,
                    height_logical: popup_h,
                    area_px,
                    scale_factor: sf,
                    slide_offset_px: EXTENSIONS_POPUP_SLIDE_OFFSET_PX,
                    animations_enabled,
                    background_test: bg_test,
                };
                let (target_left_px, target_top_px) = prepare_popup_hwnd_for_enter(&spec);
                let _ = handle.update(cx, |view, win, cx| {
                    view.begin_enter(popup_hwnd, target_left_px, target_top_px, sf, cx);
                    win.refresh();
                });
                present_prepared_popup_hwnd(&spec);
            }
            Err(err) => {
                warn!(%err, "Failed to open extensions popup window");
                let _ = this.update(cx, |view, cx| {
                    if view.extensions.popup.open_gen == open_gen {
                        view.extensions.popup.opening = false;
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn open_extension_action_popup(
        &mut self,
        popup_url: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_all_popup_menus(cx);
        let parent_hwnd = raw_window_hwnd_usize(window);
        let parent_scale = window.scale_factor();
        let popup_w = EXTENSION_ACTION_POPUP_WIDTH_PX;
        let popup_h = EXTENSION_ACTION_POPUP_HEIGHT_PX;

        let parent_bounds = window.bounds();
        let area_bounds = window.display(cx).map_or(parent_bounds, |d| d.bounds());
        let area_px = PopupAreaPx::from_logical_bounds(area_bounds, parent_scale);
        let (local_x, local_y) = self.compute_extensions_popup_anchor(
            window,
            parent_scale,
            popup_w,
            EXTENSION_ACTION_POPUP_GAP_BELOW_BAR_PX,
        );
        let anchor_screen_px =
            client_point_to_screen_px(parent_hwnd, local_x, local_y, parent_scale);

        let popup_x = (f32::from(parent_bounds.origin.x) + local_x).max(0.0);
        let popup_y = f32::from(parent_bounds.origin.y) + local_y;
        let popup_bounds = gpui::Bounds {
            origin: gpui::point(px(popup_x), px(popup_y)),
            size: gpui::size(px(popup_w), px(popup_h)),
        };

        let palette = self.ui_palette();
        let animations_enabled = self.settings.animations;
        let engine = self.engine.clone();
        let parent_entity = cx.entity().downgrade();
        let on_dismiss: Rc<dyn Fn(&mut App)> = Rc::new(move |app: &mut App| {
            let parent = parent_entity.clone();
            app.spawn(async move |cx| {
                let _ = parent.update(cx, |this, cx| {
                    this.close_extension_action_popup(false, cx);
                });
            })
            .detach();
        });

        self.extensions.action_popup.open_gen =
            self.extensions.action_popup.open_gen.wrapping_add(1);
        let open_gen = self.extensions.action_popup.open_gen;
        self.extensions.action_popup.opening = true;
        self.bump_animation_pacing();
        cx.notify();

        let bg_test = is_background_test_mode();
        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-extension-action-popup", true, None),
            move |_win, cx| {
                cx.new(|cx| {
                    ExtensionActionPopupView::new(
                        &palette,
                        popup_url,
                        engine,
                        animations_enabled,
                        on_dismiss,
                        cx,
                    )
                })
            },
        );

        Self::spawn_extension_action_popup_present(
            open_task,
            open_gen,
            parent_scale,
            anchor_screen_px,
            (popup_x, popup_y),
            (popup_w, popup_h),
            area_px,
            animations_enabled,
            bg_test,
            cx,
        );
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "forwards precomputed popup geometry, anchor, and open task to async presenter"
    )]
    fn spawn_extension_action_popup_present(
        open_task: gpui::Task<gpui::Result<WindowHandle<ExtensionActionPopupView>>>,
        open_gen: u64,
        parent_scale: f32,
        anchor_screen_px: Option<(i32, i32)>,
        fallback_logical_origin: (f32, f32),
        popup_size: (f32, f32),
        area_px: PopupAreaPx,
        animations_enabled: bool,
        bg_test: bool,
        cx: &mut Context<Self>,
    ) {
        let (popup_w, popup_h) = popup_size;
        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, parent_scale));
                let mut should_close = false;
                let _ = this.update(cx, |view, cx| {
                    if view.extensions.action_popup.open_gen != open_gen {
                        view.extensions.action_popup.opening = false;
                        should_close = true;
                        return;
                    }
                    view.extensions.action_popup.opening = false;
                    view.extensions.action_popup.window = Some(handle);
                    view.extensions.action_popup.hwnd = popup_hwnd;
                    view.spawn_popup_dismiss_watcher(popup_hwnd, cx);
                });
                if should_close {
                    let _ = handle.update(cx, |_, win, _| {
                        remove_gpui_window_cleanly(win);
                    });
                    return;
                }
                let spec = PopupPresentSpec {
                    popup_hwnd,
                    style: PopupHwndStyle::FramelessMenu { topmost: true },
                    anchor_screen_px,
                    fallback_logical_origin,
                    width_logical: popup_w,
                    height_logical: popup_h,
                    area_px,
                    scale_factor: sf,
                    slide_offset_px: EXTENSION_ACTION_POPUP_SLIDE_OFFSET_PX,
                    animations_enabled,
                    background_test: bg_test,
                };
                let (target_left_px, target_top_px) = prepare_popup_hwnd_for_enter(&spec);
                let _ = handle.update(cx, |view, win, cx| {
                    view.begin_enter(popup_hwnd, target_left_px, target_top_px, sf, cx);
                    win.refresh();
                });
                present_prepared_popup_hwnd(&spec);
            }
            Err(err) => {
                warn!(%err, "Failed to open extension action popup window");
                let _ = this.update(cx, |view, cx| {
                    if view.extensions.action_popup.open_gen == open_gen {
                        view.extensions.action_popup.opening = false;
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn pick_and_load_unpacked_extension(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let owner_hwnd = raw_window_hwnd_usize(window);
        let title = self
            .settings
            .language
            .strings()
            .extensions_load_unpacked
            .to_string();
        let engine = self.engine.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let picked = show_pick_folder_dialog_blocking(owner_hwnd, &title);
            let _ = tx.send(picked);
        });
        cx.spawn(async move |this, cx| {
            let picked = loop {
                match rx.try_recv() {
                    Ok(val) => break val,
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        cx.background_executor()
                            .timer(Duration::from_millis(25))
                            .await;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => break None,
                }
            };
            if let Some(dir) = picked {
                let _ = engine.load_unpacked_extension(&dir);
                let _ = this.update(cx, |_view, cx| cx.notify());
            }
        })
        .detach();
    }

    pub(super) fn pick_and_install_crx_extension(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let owner_hwnd = raw_window_hwnd_usize(window);
        let strings = OpenFileDialogStrings {
            title: self
                .settings
                .language
                .strings()
                .extensions_install_crx
                .to_string(),
            filter_all: "Chrome Extensions (*.crx)".to_string(),
        };
        let engine = self.engine.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let picked = show_open_files_dialog_blocking(owner_hwnd, strings);
            let _ = tx.send(picked);
        });
        cx.spawn(async move |this, cx| {
            let picked = loop {
                match rx.try_recv() {
                    Ok(val) => break val,
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        cx.background_executor()
                            .timer(Duration::from_millis(25))
                            .await;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => break Vec::new(),
                }
            };
            if let Some(path) = picked.into_iter().next() {
                let _ = engine.install_crx_extension(&path);
                let _ = this.update(cx, |_view, cx| cx.notify());
            }
        })
        .detach();
    }

    pub(super) fn render_extensions_internal_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.ui_palette();
        let search = &self.internal_pages.extensions_search;
        let data = ExtensionsPageData {
            palette,
            language: self.settings.language,
            scroll_handle: self.internal_pages.extensions_scroll.clone(),
            smooth_scroll: self.internal_pages.extensions_smooth_scroll.clone(),
            overlay_scrollbars: self.prefers_overlay_scrollbars,
            bridge_available: self.extensions.bridge_available,
            extensions: self.extensions.extensions.clone(),
            pinned_ids: self.settings.pinned_extensions.clone(),
            icons: self.extensions.icons.clone(),
            last_error: self.extensions.last_error.clone(),
            search_query: search.input.text().to_string(),
            search_focused: search.focused,
            search_cursor: search.input.cursor(),
            search_selection: search.input.selected_range(),
            search_caret_active_at: search.caret_active_at,
            search_text_line: search.shaped_line.clone(),
            search_text_origin_x: search.text_origin_x.clone(),
        };
        let actions = ExtensionsPageActions {
            search_mouse_down: Box::new(cx.listener(
                |this, event: &gpui::MouseDownEvent, win, cx| {
                    this.focus_extensions_search(event, win, cx);
                },
            )),
            clear_search: Box::new(cx.listener(|this, _, _, cx| {
                this.internal_pages.extensions_search.input.set_text("");
                this.internal_pages.extensions_search.caret_active_at = Instant::now();
                cx.notify();
            })),
            load_unpacked: Box::new(cx.listener(|this, _, win, cx| {
                this.pick_and_load_unpacked_extension(win, cx);
            })),
            install_crx: Box::new(cx.listener(|this, _, win, cx| {
                this.pick_and_install_crx_extension(win, cx);
            })),
            open_web_store: Box::new(cx.listener(|this, _, win, cx| {
                this.open_url_from_link(
                    this.state.active_tab,
                    CHROME_WEB_STORE_URL,
                    OpenTabDisposition::ForegroundTab,
                    Some(win),
                    cx,
                );
            })),
            dismiss_error: Box::new(cx.listener(|this, _, _, cx| {
                this.extensions.last_error = None;
                cx.notify();
            })),
            set_enabled: Rc::new(cx.listener(|this, (id, enabled): &(String, bool), _, cx| {
                let _ = this.engine.set_extension_enabled(id, *enabled);
                cx.notify();
            })),
            set_incognito: Rc::new(cx.listener(|this, (id, enabled): &(String, bool), _, cx| {
                let _ = this.engine.set_extension_incognito_enabled(id, *enabled);
                cx.notify();
            })),
            toggle_pinned: Rc::new(cx.listener(|this, id: &str, _, cx| {
                this.toggle_extension_pinned(id, cx);
            })),
            reload: Rc::new(cx.listener(|this, id: &str, _, cx| {
                let _ = this.engine.reload_extension(id);
                cx.notify();
            })),
            open_options: Rc::new(cx.listener(|this, id: &str, win, cx| {
                if let Some(url) = this
                    .extensions
                    .extensions
                    .iter()
                    .find(|e| e.id == id && !e.options_url.is_empty())
                    .map(|e| e.options_url.clone())
                {
                    this.open_url_from_link(
                        this.state.active_tab,
                        &url,
                        OpenTabDisposition::ForegroundTab,
                        Some(win),
                        cx,
                    );
                }
            })),
            uninstall: Rc::new(cx.listener(|this, id: &str, _, cx| {
                let _ = this.engine.uninstall_extension(id);
                cx.notify();
            })),
        };
        render_extensions_page(data, actions).into_any_element()
    }

    fn focus_extensions_search(
        &mut self,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.address.blur();
        self.internal_pages.history_search.blur();
        self.internal_pages.downloads_search.blur();
        self.internal_pages.bookmarks.blur_inputs();
        self.blur_active_settings_inputs();
        self.focus_handle.focus(window, cx);
        let _ = self.engine.focus_host();
        self.internal_pages.extensions_search.handle_mouse_down(
            f32::from(event.position.x),
            event.click_count,
            event.modifiers.shift,
            Instant::now(),
        );
        cx.notify();
    }
}
