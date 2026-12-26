use super::*;
use crate::dialogs::{
    ADDRESS_SUGGESTIONS_GAP_BELOW_BAR_PX, ADDRESS_SUGGESTIONS_MIN_WIDTH_PX,
    ADDRESS_SUGGESTIONS_SLIDE_OFFSET_PX, AddressSuggestionRow, AddressSuggestionsPopupView,
    address_suggestions_popup_height,
};
use vetra_core::{
    DEFAULT_ADDRESS_BAR_SUGGESTION_LIMIT, HistorySuggestion, compute_inline_autocomplete,
};

#[derive(Default)]
pub(super) struct AddressSuggestionsState {
    pub(super) opening: bool,
    pub(super) window: Option<WindowHandle<AddressSuggestionsPopupView>>,
    pub(super) closing_window: Option<WindowHandle<AddressSuggestionsPopupView>>,
    pub(super) hwnd: usize,
    pub(super) items: Vec<HistorySuggestion>,
    pub(super) selected_index: Option<usize>,
    pub(super) user_typed: String,
    pub(super) inline_target_url: Option<String>,
    pub(super) open_gen: u64,
    pub(super) last_popup_width: Option<f32>,
}

impl VetraWindow {
    pub(super) fn is_address_suggestions_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(
            self.address_suggestions.opening,
            self.address_suggestions.window,
            cx,
        )
    }

    pub(super) fn sync_address_suggestions_palette(&self, palette: UiPalette, cx: &mut App) {
        if let Some(handle) = self.address_suggestions.window {
            let _ = handle.update(cx, |view, _, cx| {
                view.set_palette(palette, cx);
            });
        }
    }

    pub(super) fn sync_address_suggestions_shortcut_hint(&self, cx: &mut App) {
        if let Some(handle) = self.address_suggestions.window {
            let hint = self
                .settings
                .shortcuts
                .primary_display(ShortcutAction::DeleteAddressSuggestion)
                .map(SharedString::from);
            let _ = handle.update(cx, |view, _, cx| {
                view.set_delete_hint(hint, cx);
            });
        }
    }

    pub(super) fn is_screen_point_inside_address_bar(&self, screen_x: i32, screen_y: i32) -> bool {
        let Some(bounds) = self.address_bar_bounds_logical() else {
            return false;
        };
        let parent_hwnd = self.window_hwnd.load(Ordering::Relaxed);
        let scale = f32::from_bits(self.window_scale_bits.load(Ordering::Relaxed));
        if parent_hwnd == 0 || !scale.is_finite() || scale <= 0.01 {
            return false;
        }
        let Some((left_px, top_px)) = client_point_to_screen_px(
            parent_hwnd,
            f32::from(bounds.origin.x),
            f32::from(bounds.origin.y),
            scale,
        ) else {
            return false;
        };
        let width_px = (f32::from(bounds.size.width) * scale).round() as i32;
        let height_px = (f32::from(bounds.size.height) * scale).round() as i32;
        screen_x >= left_px
            && screen_x <= left_px + width_px
            && screen_y >= top_px
            && screen_y <= top_px + height_px
    }

    fn address_bar_bounds_logical(&self) -> Option<Bounds<Pixels>> {
        let key = ToolbarItemKey {
            item: ToolbarItem::AddressBar,
            occurrence: 0,
        };
        self.toolbar_item_bounds
            .get(&key)
            .and_then(|slot| *slot.borrow())
    }

    pub(super) fn close_address_suggestions(&mut self, immediate: bool, cx: &mut Context<Self>) {
        self.address_suggestions.open_gen = self.address_suggestions.open_gen.wrapping_add(1);
        self.address_suggestions.opening = false;
        self.address_suggestions.items.clear();
        self.address_suggestions.selected_index = None;
        self.address_suggestions.user_typed.clear();
        self.address_suggestions.inline_target_url = None;
        self.address_suggestions.last_popup_width = None;

        let old_hwnd = self.address_suggestions.hwnd;
        self.address_suggestions.hwnd = 0;
        if old_hwnd != 0 {
            self.active_popup_hwnds.retain(|&h| h != old_hwnd);
        }

        if let Some(prev_closing) = self.address_suggestions.closing_window.take() {
            let _ = prev_closing.update(cx, |_, win, _| {
                remove_gpui_window_cleanly(win);
            });
        }

        let Some(existing) = self.address_suggestions.window.take() else {
            return;
        };

        if immediate || !self.settings.animations {
            let _ = existing.update(cx, |_, win, _| {
                remove_gpui_window_cleanly(win);
            });
            return;
        }

        if old_hwnd != 0 {
            cx.foreground_executor()
                .spawn(async move {
                    make_popup_hwnd_clickthrough(old_hwnd);
                })
                .detach();
        }
        self.address_suggestions.closing_window = Some(existing);
        let _ = existing.update(cx, |view, _win, cx| {
            view.begin_close(cx);
        });
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(crate::motion::POPUP_EXIT_DURATION)
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.address_suggestions.closing_window == Some(existing) {
                    view.address_suggestions.closing_window = None;
                }
                let _ = existing.update(cx, |_, win, _| {
                    remove_gpui_window_cleanly(win);
                });
            });
        })
        .detach();
    }

    pub(super) fn refresh_address_suggestions(
        &mut self,
        suppress_inline: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.address.focused || !self.settings.address_bar_history_suggestions {
            self.close_address_suggestions(false, cx);
            return;
        }

        let typed = self.address.input.text().to_string();
        if typed.trim().is_empty() {
            self.close_address_suggestions(false, cx);
            return;
        }

        let suggestions = {
            let store = self
                .shared_history
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            store
                .history
                .suggest_for_address_bar(&typed, DEFAULT_ADDRESS_BAR_SUGGESTION_LIMIT)
        };

        if suggestions.is_empty() {
            self.close_address_suggestions(false, cx);
            return;
        }

        self.address_suggestions.user_typed = typed.clone();
        self.address_suggestions.selected_index = None;
        self.address_suggestions.inline_target_url = None;

        if self.settings.address_bar_inline_autocomplete
            && !suppress_inline
            && !self.address.input.has_selection()
            && self.address.input.cursor() == typed.len()
            && let Some(inline) = compute_inline_autocomplete(&typed, &suggestions)
        {
            let completed_len = inline.completed_text.len();
            self.address.input.set_text_with_selection(
                inline.completed_text,
                inline.suffix_start,
                completed_len,
            );
            self.address_suggestions.inline_target_url = Some(inline.target_url);
            self.address_suggestions.selected_index = Some(inline.suggestion_index);
        }

        self.address_suggestions.items = suggestions;
        self.open_or_update_address_suggestions_popup(window, cx);
    }

    pub(super) fn suppress_selected_address_suggestion(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.is_address_suggestions_open(cx) || self.address_suggestions.items.is_empty() {
            return false;
        }

        let target_url = if let Some(idx) = self.address_suggestions.selected_index {
            self.address_suggestions
                .items
                .get(idx)
                .map(|item| item.url.clone())
        } else {
            self.address_suggestions.inline_target_url.clone()
        };
        let Some(url) = target_url else {
            return false;
        };

        self.suppress_address_suggestion_by_url(&url, cx)
    }

    pub(super) fn suppress_address_suggestion_by_url(
        &mut self,
        url: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.is_address_suggestions_open(cx) || self.address_suggestions.items.is_empty() {
            return false;
        }

        let deleted_index = self
            .address_suggestions
            .items
            .iter()
            .position(|item| item.url == url);
        let was_inline_target = self.address_suggestions.inline_target_url.as_deref() == Some(url);
        let prev_selected = self.address_suggestions.selected_index;
        let user_typed = self.address_suggestions.user_typed.clone();

        let now_inst = Instant::now();
        let remaining = {
            let mut guard = self
                .shared_history
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if guard.history.suppress_autocomplete_url(url) {
                guard.mark_dirty(now_inst);
                if !self.is_anonymous {
                    guard.flush_if_due(&self.history_path, now_inst, true);
                }
                self.observed_history_revision = guard.revision;
            }
            guard
                .history
                .suggest_for_address_bar(&user_typed, DEFAULT_ADDRESS_BAR_SUGGESTION_LIMIT)
        };

        if remaining.is_empty() {
            self.close_address_suggestions(false, cx);
            self.address.input.set_text(user_typed);
            self.address.caret_active_at = Instant::now();
            cx.notify();
            return true;
        }

        self.address_suggestions.user_typed = user_typed.clone();

        if was_inline_target {
            self.address_suggestions.inline_target_url = None;
            self.address.input.set_text(user_typed.clone());
            if self.settings.address_bar_inline_autocomplete
                && let Some(inline) = compute_inline_autocomplete(&user_typed, &remaining)
            {
                let completed_len = inline.completed_text.len();
                self.address.input.set_text_with_selection(
                    inline.completed_text,
                    inline.suffix_start,
                    completed_len,
                );
                self.address_suggestions.inline_target_url = Some(inline.target_url);
                self.address_suggestions.selected_index = Some(inline.suggestion_index);
            } else {
                self.address_suggestions.selected_index = None;
            }
        } else if let Some(sel) = prev_selected {
            let next_sel = match deleted_index {
                Some(del) if del < sel => Some(sel - 1),
                Some(del) if del == sel => Some(sel.min(remaining.len() - 1)),
                _ => Some(sel.min(remaining.len() - 1)),
            };
            self.address_suggestions.selected_index = next_sel;
            if deleted_index == Some(sel) {
                self.address_suggestions.inline_target_url = None;
                if let Some(idx) = next_sel {
                    self.address.input.set_text(remaining[idx].url.clone());
                } else {
                    self.address.input.set_text(user_typed);
                }
            }
        }

        self.address.caret_active_at = Instant::now();
        self.address_suggestions.items = remaining;
        self.update_open_address_suggestions_popup_in_place(cx);
        cx.notify();
        true
    }

    fn update_open_address_suggestions_popup_in_place(&mut self, cx: &mut Context<Self>) {
        let Some(handle) = self.address_suggestions.window else {
            return;
        };
        let rows = self.build_address_suggestion_rows(cx);
        if rows.is_empty() {
            self.close_address_suggestions(false, cx);
            return;
        }
        let selected_index = self.address_suggestions.selected_index;
        let popup_w = self
            .address_bar_bounds_logical()
            .map(|b| f32::from(b.size.width).max(ADDRESS_SUGGESTIONS_MIN_WIDTH_PX))
            .or(self.address_suggestions.last_popup_width)
            .unwrap_or(ADDRESS_SUGGESTIONS_MIN_WIDTH_PX);
        self.address_suggestions.last_popup_width = Some(popup_w);

        let _ = handle.update(cx, |view, _, cx| {
            view.set_suggestions(rows, selected_index, popup_w, cx);
        });
    }

    pub(super) fn step_address_suggestion_selection(
        &mut self,
        delta: isize,
        cx: &mut Context<Self>,
    ) -> bool {
        let count = self.address_suggestions.items.len();
        if count == 0 || !self.is_address_suggestions_open(cx) {
            return false;
        }

        let next = match (self.address_suggestions.selected_index, delta > 0) {
            (None, true) => Some(0),
            (None, false) => Some(count - 1),
            (Some(idx), true) if idx + 1 < count => Some(idx + 1),
            (Some(_), true) => None,
            (Some(0), false) => None,
            (Some(idx), false) => Some(idx - 1),
        };

        self.address_suggestions.selected_index = next;
        self.address_suggestions.inline_target_url = None;
        match next {
            Some(idx) => {
                let url = self.address_suggestions.items[idx].url.clone();
                self.address.input.set_text(url);
            }
            None => {
                let original = self.address_suggestions.user_typed.clone();
                self.address.input.set_text(original);
            }
        }
        self.address.caret_active_at = Instant::now();

        if let Some(handle) = self.address_suggestions.window {
            let _ = handle.update(cx, |view, _, cx| {
                view.set_selected_index(next, cx);
            });
        }
        cx.notify();
        true
    }

    pub(super) fn escape_address_suggestions(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.is_address_suggestions_open(cx) {
            return false;
        }
        let should_restore = self.address_suggestions.selected_index.is_some()
            || self.address_suggestions.inline_target_url.is_some();
        let restore_text = self.address_suggestions.user_typed.clone();
        self.close_address_suggestions(false, cx);
        if should_restore {
            self.address.input.set_text(restore_text);
            self.address.caret_active_at = Instant::now();
        }
        cx.notify();
        true
    }

    pub(super) fn resolve_address_bar_submit_target(&self) -> String {
        if let Some(ref target) = self.address_suggestions.inline_target_url {
            return target.clone();
        }
        if let Some(idx) = self.address_suggestions.selected_index
            && let Some(item) = self.address_suggestions.items.get(idx)
        {
            return item.url.clone();
        }
        self.address.input.text().to_string()
    }

    fn build_address_suggestion_rows(&self, cx: &App) -> Vec<AddressSuggestionRow> {
        self.address_suggestions
            .items
            .iter()
            .map(|item| {
                let favicon = self
                    .favicon_cache
                    .get(&item.url)
                    .and_then(|bytes| decode_favicon_render_image(&bytes, cx));
                AddressSuggestionRow {
                    url: item.url.clone(),
                    title: item.title.clone(),
                    display_url: item.display_url.clone(),
                    favicon,
                }
            })
            .collect()
    }

    fn open_or_update_address_suggestions_popup(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rows = self.build_address_suggestion_rows(cx);
        if rows.is_empty() {
            self.close_address_suggestions(false, cx);
            return;
        }

        let selected_index = self.address_suggestions.selected_index;
        let parent_bounds = window.bounds();
        let area_bounds = window
            .display(cx)
            .map(|d| d.bounds())
            .unwrap_or(parent_bounds);
        let bar_bounds = self.address_bar_bounds_logical();

        let (anchor_x_logical, anchor_y_logical, popup_w) = if let Some(b) = bar_bounds {
            (
                f32::from(b.origin.x),
                f32::from(b.origin.y + b.size.height) + ADDRESS_SUGGESTIONS_GAP_BELOW_BAR_PX,
                f32::from(b.size.width).max(ADDRESS_SUGGESTIONS_MIN_WIDTH_PX),
            )
        } else {
            (
                12.0,
                DEFAULT_EXPANDED_CHROME_BOTTOM_Y,
                (f32::from(parent_bounds.size.width) - 24.0).max(ADDRESS_SUGGESTIONS_MIN_WIDTH_PX),
            )
        };
        let popup_h = address_suggestions_popup_height(rows.len());

        // If the popup is already open, let AddressSuggestionsPopupView smoothly animate
        // row transitions and popup height in place without snapping HWND bounds.
        if let Some(handle) = self.address_suggestions.window {
            self.address_suggestions.last_popup_width = Some(popup_w);
            let _ = handle.update(cx, |view, _, cx| {
                view.set_suggestions(rows, selected_index, popup_w, cx);
            });
            return;
        }

        if self.address_suggestions.opening {
            return;
        }

        let raw_x = f32::from(parent_bounds.origin.x) + anchor_x_logical;
        let raw_y = f32::from(parent_bounds.origin.y) + anchor_y_logical;
        let (clamped_x, clamped_y) = clamp_context_menu_origin(
            raw_x,
            raw_y,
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

        let weak_self = cx.entity().downgrade();
        let on_select = Rc::new(move |url: String, open_in_bg_tab: bool, app: &mut App| {
            let weak = weak_self.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.close_address_suggestions(true, cx);
                    if open_in_bg_tab {
                        this.open_child_tab_with_url(this.state.active_tab, url, false, cx);
                    } else {
                        this.navigate_active(&url, cx);
                    }
                });
            })
            .detach();
        });
        let weak_self_del = cx.entity().downgrade();
        let on_delete = Rc::new(move |url: String, app: &mut App| {
            let weak = weak_self_del.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.suppress_address_suggestion_by_url(&url, cx);
                });
            })
            .detach();
        });

        self.address_suggestions.open_gen = self.address_suggestions.open_gen.wrapping_add(1);
        let open_gen = self.address_suggestions.open_gen;
        self.address_suggestions.opening = true;
        self.address_suggestions.last_popup_width = Some(popup_w);

        let palette = self.ui_palette();
        let animations_enabled = self.settings.animations;
        let delete_hint = self
            .settings
            .shortcuts
            .primary_display(ShortcutAction::DeleteAddressSuggestion)
            .map(SharedString::from);
        let bg_test = is_background_test_mode();
        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-address-suggestions", false, None),
            move |_win, cx| {
                cx.new(|_cx| {
                    AddressSuggestionsPopupView::new(
                        palette,
                        rows,
                        selected_index,
                        popup_w,
                        delete_hint,
                        animations_enabled,
                        on_select,
                        on_delete,
                    )
                })
            },
        );

        let parent_hwnd_raw = raw_window_hwnd_usize(window);
        let parent_scale = window.scale_factor();
        let anchor_screen_px = client_point_to_screen_px(
            parent_hwnd_raw,
            anchor_x_logical,
            anchor_y_logical,
            parent_scale,
        );
        let area_left_px = (f32::from(area_bounds.origin.x) * parent_scale).round() as i32;
        let area_top_px = (f32::from(area_bounds.origin.y) * parent_scale).round() as i32;
        let area_right_px = (f32::from(area_bounds.origin.x + area_bounds.size.width)
            * parent_scale)
            .round() as i32;
        let area_bottom_px = (f32::from(area_bounds.origin.y + area_bounds.size.height)
            * parent_scale)
            .round() as i32;

        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, parent_scale));
                let mut should_close = false;
                let mut synced_rows: Option<(Vec<AddressSuggestionRow>, Option<usize>, f32)> = None;
                let _ = this.update(cx, |view, cx| {
                    if view.address_suggestions.open_gen != open_gen
                        || !view.address.focused
                        || view.address_suggestions.items.is_empty()
                    {
                        view.address_suggestions.opening = false;
                        should_close = true;
                        return;
                    }
                    view.address_suggestions.opening = false;
                    view.address_suggestions.window = Some(handle);
                    view.address_suggestions.hwnd = popup_hwnd;
                    let latest_rows = view.build_address_suggestion_rows(cx);
                    let latest_h = address_suggestions_popup_height(latest_rows.len());
                    view.address_suggestions.last_popup_width = Some(popup_w);
                    synced_rows = Some((
                        latest_rows,
                        view.address_suggestions.selected_index,
                        latest_h,
                    ));
                    view.spawn_popup_dismiss_watcher(popup_hwnd, cx);
                });
                if should_close {
                    let _ = handle.update(cx, |_, win, _| {
                        remove_gpui_window_cleanly(win);
                    });
                    return;
                }
                let final_h = if let Some((latest_rows, latest_sel, h)) = synced_rows {
                    let _ = handle.update(cx, |view, _, cx| {
                        view.set_suggestions(latest_rows, latest_sel, popup_w, cx);
                    });
                    h
                } else {
                    popup_h
                };
                let mut final_tx = (clamped_x * sf).round() as i32;
                let mut final_ty = (clamped_y * sf).round() as i32;
                if popup_hwnd != 0 {
                    let win_w_px = (popup_w * sf).round().max(1.0) as i32;
                    let win_h_px = (final_h * sf).round().max(1.0) as i32;
                    let (ax, ay) = anchor_screen_px.unwrap_or((final_tx, final_ty));
                    let (tx, ty) = align_popup_hwnd_origin_for_anchor(
                        ax,
                        ay,
                        win_w_px,
                        win_h_px,
                        area_left_px,
                        area_top_px,
                        area_right_px,
                        area_bottom_px,
                    );
                    final_tx = tx;
                    final_ty = ty;
                    let initial_ty = if animations_enabled {
                        ty - (ADDRESS_SUGGESTIONS_SLIDE_OFFSET_PX * sf).round() as i32
                    } else {
                        ty
                    };
                    configure_owned_floating_panel_hwnd(
                        popup_hwnd,
                        parent_hwnd_raw,
                        tx,
                        initial_ty,
                        popup_w,
                        final_h,
                        sf,
                        bg_test,
                    );
                }
                let _ = handle.update(cx, |view, _, cx| {
                    view.begin_enter(popup_hwnd, final_tx, final_ty, popup_w, sf, cx);
                });
            }
            Err(_) => {
                let _ = this.update(cx, |view, _| {
                    if view.address_suggestions.open_gen == open_gen {
                        view.address_suggestions.opening = false;
                    }
                });
            }
        })
        .detach();
    }
}
