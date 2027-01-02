use super::*;
use crate::dialogs::{
    ADDRESS_SUGGESTIONS_GAP_BELOW_BAR_PX, ADDRESS_SUGGESTIONS_MIN_WIDTH_PX,
    ADDRESS_SUGGESTIONS_SLIDE_OFFSET_PX, AddressSuggestionKind, AddressSuggestionRow,
    AddressSuggestionsPopupView, address_suggestions_popup_height,
};
use std::collections::{HashMap, VecDeque};
use std::time::Duration;
use vetra_core::{
    AddressBarSuggestion, BookmarkSuggestion, DEFAULT_ADDRESS_BAR_SUGGESTION_LIMIT,
    HistorySuggestion, SearchSuggestionItem, SearchSuggestionRequest,
    build_search_suggestion_items, compute_inline_autocomplete_for_suggestions,
    merge_address_bar_suggestions, parse_search_suggestions_response,
    resolve_search_suggestion_request,
};

const SEARCH_SUGGESTIONS_DEBOUNCE: Duration = Duration::from_millis(110);
const MAX_SEARCH_SUGGESTIONS_CACHE_ENTRIES: usize = 64;

#[derive(Default)]
pub(super) struct AddressSuggestionsState {
    pub(super) opening: bool,
    pub(super) window: Option<WindowHandle<AddressSuggestionsPopupView>>,
    pub(super) closing_window: Option<WindowHandle<AddressSuggestionsPopupView>>,
    pub(super) hwnd: usize,
    pub(super) items: Vec<AddressBarSuggestion>,
    pub(super) bookmark_items: Vec<BookmarkSuggestion>,
    pub(super) history_items: Vec<HistorySuggestion>,
    pub(super) search_items: Vec<SearchSuggestionItem>,
    pub(super) active_search_request: Option<SearchSuggestionRequest>,
    pub(super) search_request_gen: u64,
    pub(super) in_flight_request_id: Option<u64>,
    pub(super) search_cache: HashMap<(String, String), Vec<String>>,
    pub(super) search_cache_order: VecDeque<(String, String)>,
    pub(super) selected_index: Option<usize>,
    pub(super) user_typed: String,
    pub(super) inline_target_url: Option<String>,
    pub(super) open_gen: u64,
    pub(super) last_popup_width: Option<f32>,
}

impl VetraWindow {
    pub(super) fn search_suggestions_enabled_for_window(&self) -> bool {
        self.settings.address_bar_search_suggestions
            && (!self.is_anonymous || self.settings.address_bar_search_suggestions_in_anonymous)
    }

    pub(super) fn cancel_pending_search_suggestions(&mut self) {
        self.address_suggestions.search_request_gen =
            self.address_suggestions.search_request_gen.wrapping_add(1);
        self.address_suggestions.in_flight_request_id = None;
        self.address_suggestions.active_search_request = None;
        self.address_suggestions.search_items.clear();
        self.engine.cancel_search_suggestions();
    }
    pub(super) fn is_address_suggestions_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(
            self.address_suggestions.opening,
            self.address_suggestions.window,
            cx,
        )
    }

    pub(super) fn sync_address_suggestions_palette(&self, palette: &UiPalette, cx: &mut App) {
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
        let width_px = vetra_core::num::f32_to_i32((f32::from(bounds.size.width) * scale).round());
        let height_px =
            vetra_core::num::f32_to_i32((f32::from(bounds.size.height) * scale).round());
        screen_x >= left_px
            && screen_x <= left_px + width_px
            && screen_y >= top_px
            && screen_y <= top_px + height_px
    }

    pub(super) fn address_bar_bounds_logical(&self) -> Option<Bounds<Pixels>> {
        let key = ToolbarItemKey {
            item: ToolbarItem::AddressBar,
            occurrence: 0,
        };
        self.toolbar
            .item_bounds
            .get(&key)
            .and_then(|slot| *slot.borrow())
    }

    pub(super) fn close_address_suggestions(&mut self, immediate: bool, cx: &mut Context<Self>) {
        self.cancel_pending_search_suggestions();
        self.address_suggestions.bookmark_items.clear();
        self.address_suggestions.history_items.clear();
        self.address_suggestions.user_typed.clear();
        self.close_address_suggestions_popup_only(immediate, cx);
    }

    fn close_address_suggestions_popup_only(&mut self, immediate: bool, cx: &mut Context<Self>) {
        self.address_suggestions.open_gen = self.address_suggestions.open_gen.wrapping_add(1);
        self.address_suggestions.opening = false;
        self.address_suggestions.items.clear();
        self.address_suggestions.selected_index = None;
        self.address_suggestions.inline_target_url = None;
        self.address_suggestions.last_popup_width = None;

        let old_hwnd = self.address_suggestions.hwnd;
        let mut dummy_closing_hwnd = 0;
        match advance_popup_close_slots(
            &mut self.address_suggestions.window,
            &mut self.address_suggestions.hwnd,
            &mut self.address_suggestions.closing_window,
            &mut dummy_closing_hwnd,
            &mut self.close_confirm.active_popup_hwnds,
            immediate,
            self.settings.animations,
        ) {
            PopupCloseDisposition::NothingToAnimate { flushed_closing } => {
                if let Some(prev) = flushed_closing {
                    let _ = prev.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                }
            }
            PopupCloseDisposition::CloseImmediate {
                active,
                flushed_closing,
            } => {
                if let Some(prev) = flushed_closing {
                    let _ = prev.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                }
                let _ = active.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
            }
            PopupCloseDisposition::AnimateExit {
                closing,
                replaced_closing,
            } => {
                if let Some(prev) = replaced_closing {
                    let _ = prev.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                }
                if old_hwnd != 0 {
                    make_popup_hwnd_clickthrough(old_hwnd);
                }
                self.bump_animation_pacing();
                let _ = closing.update(cx, |view, win, cx| {
                    view.begin_close(cx);
                    win.refresh();
                });
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(crate::motion::POPUP_EXIT_DURATION)
                        .await;
                    let _ = this.update(cx, |view, cx| {
                        if view.address_suggestions.closing_window == Some(closing) {
                            view.address_suggestions.closing_window = None;
                        }
                        let _ = closing.update(cx, |_, win, _| {
                            remove_gpui_window_cleanly(win);
                        });
                    });
                })
                .detach();
            }
        }
    }

    pub(super) fn refresh_address_suggestions(
        &mut self,
        suppress_inline: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let history_enabled = self.settings.address_bar_history_suggestions;
        let bookmarks_enabled = self.settings.address_bar_bookmark_suggestions;
        let search_enabled = self.search_suggestions_enabled_for_window();
        if !self.address.focused || (!history_enabled && !bookmarks_enabled && !search_enabled) {
            self.close_address_suggestions(false, cx);
            return;
        }

        let typed = self.address.input.text().to_string();
        if typed.trim().is_empty() {
            self.close_address_suggestions(false, cx);
            return;
        }

        let bookmark_suggestions = if bookmarks_enabled {
            let store = self
                .shared_bookmarks
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            store
                .store
                .suggest_for_address_bar(&typed, DEFAULT_ADDRESS_BAR_SUGGESTION_LIMIT)
        } else {
            Vec::new()
        };

        let history_suggestions = if history_enabled {
            let store = self
                .shared_history
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            store
                .history
                .suggest_for_address_bar(&typed, DEFAULT_ADDRESS_BAR_SUGGESTION_LIMIT)
        } else {
            Vec::new()
        };

        if search_enabled {
            self.update_search_suggestions_for_query(&typed, cx);
        } else {
            self.cancel_pending_search_suggestions();
        }

        self.address_suggestions.user_typed.clone_from(&typed);
        self.address_suggestions.bookmark_items = bookmark_suggestions;
        self.address_suggestions.history_items = history_suggestions;
        self.address_suggestions.selected_index = None;
        self.address_suggestions.inline_target_url = None;

        let merged = merge_address_bar_suggestions(
            &typed,
            &self.address_suggestions.bookmark_items,
            &self.address_suggestions.history_items,
            &self.address_suggestions.search_items,
            DEFAULT_ADDRESS_BAR_SUGGESTION_LIMIT,
        );

        if merged.is_empty() {
            self.close_address_suggestions_popup_only(false, cx);
            return;
        }

        if (history_enabled || bookmarks_enabled)
            && self.settings.address_bar_inline_autocomplete
            && !suppress_inline
        {
            self.try_apply_inline_autocomplete(&typed, &merged);
        }

        self.address_suggestions.items = merged;
        if let Some(handle) = self.address_suggestions.window {
            let _ = handle.update(cx, |view, _, cx| {
                view.suppress_hover_until_pointer_move(cx);
            });
        }
        self.open_or_update_address_suggestions_popup(window, cx);
    }

    pub(super) fn handle_search_suggestions_fetched(
        &mut self,
        request_id: u64,
        body: Option<&[u8]>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.address_suggestions.in_flight_request_id != Some(request_id) {
            return;
        }
        self.address_suggestions.in_flight_request_id = None;
        if !self.address.focused
            || !self.search_suggestions_enabled_for_window()
            || self.address_suggestions.search_request_gen != request_id
        {
            return;
        }
        let Some(req) = self.address_suggestions.active_search_request.clone() else {
            return;
        };

        let parsed = body.map_or_default(|bytes| {
            parse_search_suggestions_response(bytes, DEFAULT_ADDRESS_BAR_SUGGESTION_LIMIT)
        });

        if !self.is_anonymous && !parsed.is_empty() {
            let cache_key = (req.engine_id.clone(), req.query.to_lowercase());
            if !self
                .address_suggestions
                .search_cache
                .contains_key(&cache_key)
            {
                while self.address_suggestions.search_cache.len()
                    >= MAX_SEARCH_SUGGESTIONS_CACHE_ENTRIES
                {
                    if let Some(evicted) = self.address_suggestions.search_cache_order.pop_front() {
                        self.address_suggestions.search_cache.remove(&evicted);
                    } else {
                        break;
                    }
                }
                self.address_suggestions
                    .search_cache_order
                    .push_back(cache_key.clone());
            }
            self.address_suggestions
                .search_cache
                .insert(cache_key, parsed.clone());
        }

        let selected_target = self
            .address_suggestions
            .selected_index
            .and_then(|idx| self.address_suggestions.items.get(idx))
            .map(|item| item.target_url().to_string());

        self.address_suggestions.search_items =
            build_search_suggestion_items(&req, &parsed, &self.settings.search_engines);

        let merged = merge_address_bar_suggestions(
            &self.address_suggestions.user_typed,
            &self.address_suggestions.bookmark_items,
            &self.address_suggestions.history_items,
            &self.address_suggestions.search_items,
            DEFAULT_ADDRESS_BAR_SUGGESTION_LIMIT,
        );

        if merged.is_empty() {
            self.close_address_suggestions_popup_only(false, cx);
            return;
        }

        self.address_suggestions.selected_index = selected_target
            .as_deref()
            .and_then(|target| merged.iter().position(|item| item.target_url() == target));
        self.address_suggestions.items = merged;
        self.open_or_update_address_suggestions_popup(window, cx);
    }

    pub(super) fn suppress_selected_address_suggestion(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.is_address_suggestions_open(cx) || self.address_suggestions.items.is_empty() {
            return false;
        }

        let target_url = if let Some(idx) = self.address_suggestions.selected_index {
            match self.address_suggestions.items.get(idx) {
                Some(AddressBarSuggestion::History(item)) => Some(item.url.clone()),
                _ => None,
            }
        } else {
            self.address_suggestions
                .inline_target_url
                .as_ref()
                .filter(|url| {
                    self.address_suggestions
                        .items
                        .iter()
                        .any(|item| item.is_history() && item.target_url() == url.as_str())
                })
                .cloned()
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
            .position(|item| item.is_history() && item.target_url() == url);
        let was_inline_target = self.address_suggestions.inline_target_url.as_deref() == Some(url);
        let prev_selected = self.address_suggestions.selected_index;
        let user_typed = self.address_suggestions.user_typed.clone();

        let now_inst = Instant::now();
        let remaining_history = {
            let mut guard = self
                .shared_history
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if guard.history.suppress_autocomplete_url(url) {
                guard.mark_dirty(now_inst);
                if !self.is_anonymous {
                    guard.flush_if_due(&self.history_path, now_inst, true);
                }
                self.observed_history_revision = guard.revision;
            }
            if self.settings.address_bar_history_suggestions {
                guard
                    .history
                    .suggest_for_address_bar(&user_typed, DEFAULT_ADDRESS_BAR_SUGGESTION_LIMIT)
            } else {
                Vec::new()
            }
        };

        self.address_suggestions.history_items = remaining_history;
        let remaining = merge_address_bar_suggestions(
            &user_typed,
            &self.address_suggestions.bookmark_items,
            &self.address_suggestions.history_items,
            &self.address_suggestions.search_items,
            DEFAULT_ADDRESS_BAR_SUGGESTION_LIMIT,
        );

        if remaining.is_empty() {
            self.close_address_suggestions(false, cx);
            self.address.input.set_text(user_typed);
            self.address.caret_active_at = Instant::now();
            cx.notify();
            return true;
        }

        self.address_suggestions.user_typed.clone_from(&user_typed);

        if was_inline_target {
            self.address_suggestions.inline_target_url = None;
            self.address.input.set_text(user_typed.clone());
            if self.settings.address_bar_inline_autocomplete
                && let Some(inline) =
                    compute_inline_autocomplete_for_suggestions(&user_typed, &remaining)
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
                    self.address
                        .input
                        .set_text(remaining[idx].address_bar_text().to_string());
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

    pub(super) fn update_open_address_suggestions_popup_in_place(
        &mut self,
        cx: &mut Context<Self>,
    ) {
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
            (Some(_), true) | (Some(0), false) => None,
            (Some(idx), false) => Some(idx - 1),
        };

        self.address_suggestions.selected_index = next;
        self.address_suggestions.inline_target_url = None;
        if let Some(idx) = next {
            let text = self.address_suggestions.items[idx]
                .address_bar_text()
                .to_string();
            self.address.input.set_text(text);
        } else {
            let original = self.address_suggestions.user_typed.clone();
            self.address.input.set_text(original);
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
            return item.target_url().to_string();
        }
        self.address.input.text().to_string()
    }

    fn build_address_suggestion_rows(&mut self, cx: &App) -> Vec<AddressSuggestionRow> {
        let search_favicon = self
            .address_suggestions
            .active_search_request
            .as_ref()
            .and_then(|req| self.settings.search_engines.get(&req.engine_id).cloned())
            .and_then(|entry| {
                self.resolve_favicon_for_entry(&entry, !self.is_anonymous, true, Instant::now(), cx)
                    .0
            });

        self.address_suggestions
            .items
            .iter()
            .map(|item| match item {
                AddressBarSuggestion::Bookmark(b) => {
                    let favicon = self.resolve_cached_favicon_image(&b.url, cx);
                    AddressSuggestionRow {
                        url: b.url.clone(),
                        title: b.title.clone(),
                        display_url: b.display_url.clone(),
                        favicon,
                        kind: AddressSuggestionKind::Bookmark,
                    }
                }
                AddressBarSuggestion::History(h) => {
                    let favicon = self.resolve_cached_favicon_image(&h.url, cx);
                    AddressSuggestionRow {
                        url: h.url.clone(),
                        title: h.title.clone(),
                        display_url: h.display_url.clone(),
                        favicon,
                        kind: AddressSuggestionKind::History,
                    }
                }
                AddressBarSuggestion::Search(s) => AddressSuggestionRow {
                    url: s.target_url.clone(),
                    title: s.query.clone(),
                    display_url: String::new(),
                    favicon: search_favicon.clone(),
                    kind: AddressSuggestionKind::Search,
                },
            })
            .collect()
    }

    fn update_search_suggestions_for_query(&mut self, typed: &str, cx: &mut Context<Self>) {
        let Some(req) = resolve_search_suggestion_request(
            typed,
            &self.settings.search_engines,
            self.settings.language,
        ) else {
            self.cancel_pending_search_suggestions();
            return;
        };

        let cache_key = (req.engine_id.clone(), req.query.to_lowercase());
        let cached = (!self.is_anonymous)
            .then(|| {
                self.address_suggestions
                    .search_cache
                    .get(&cache_key)
                    .cloned()
            })
            .flatten();
        if let Some(cached_queries) = cached {
            self.address_suggestions.search_request_gen =
                self.address_suggestions.search_request_gen.wrapping_add(1);
            self.address_suggestions.in_flight_request_id = None;
            self.engine.cancel_search_suggestions();
            self.address_suggestions.search_items =
                build_search_suggestion_items(&req, &cached_queries, &self.settings.search_engines);
            self.address_suggestions.active_search_request = Some(req);
            return;
        }

        let same_request = self
            .address_suggestions
            .active_search_request
            .as_ref()
            .is_some_and(|prev| prev.suggest_url == req.suggest_url);
        if same_request {
            return;
        }
        let same_engine = self
            .address_suggestions
            .active_search_request
            .as_ref()
            .is_some_and(|prev| prev.engine_id == req.engine_id);
        self.engine.cancel_search_suggestions();
        self.address_suggestions.search_request_gen =
            self.address_suggestions.search_request_gen.wrapping_add(1);
        let req_gen = self.address_suggestions.search_request_gen;
        self.address_suggestions.in_flight_request_id = None;
        if !same_engine {
            self.address_suggestions.search_items.clear();
        }
        let suggest_url = req.suggest_url.clone();
        self.address_suggestions.active_search_request = Some(req);
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(SEARCH_SUGGESTIONS_DEBOUNCE)
                .await;
            let _ = this.update(cx, |view, _| {
                if view.address.focused
                    && view.address_suggestions.search_request_gen == req_gen
                    && view.search_suggestions_enabled_for_window()
                {
                    view.address_suggestions.in_flight_request_id = Some(req_gen);
                    let _ = view.engine.fetch_search_suggestions(req_gen, &suggest_url);
                }
            });
        })
        .detach();
    }

    fn try_apply_inline_autocomplete(&mut self, typed: &str, merged: &[AddressBarSuggestion]) {
        if self.address.input.has_selection() || self.address.input.cursor() != typed.len() {
            return;
        }
        if let Some(inline) = compute_inline_autocomplete_for_suggestions(typed, merged) {
            let completed_len = inline.completed_text.len();
            self.address.input.set_text_with_selection(
                inline.completed_text,
                inline.suffix_start,
                completed_len,
            );
            self.address_suggestions.inline_target_url = Some(inline.target_url);
            self.address_suggestions.selected_index = Some(inline.suggestion_index);
        }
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
        let area_bounds = window.display(cx).map_or(parent_bounds, |d| d.bounds());
        let (anchor_left_logical, anchor_top_logical, popup_w) =
            self.compute_address_suggestions_anchor(parent_bounds);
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

        let callbacks = Self::build_address_suggestions_callbacks(cx);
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
        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-address-suggestions", false, None),
            move |_win, cx| {
                cx.new(|_cx| {
                    AddressSuggestionsPopupView::new(
                        &palette,
                        rows,
                        selected_index,
                        popup_w,
                        delete_hint,
                        animations_enabled,
                        callbacks.on_select,
                        callbacks.on_delete,
                    )
                })
            },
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
        Self::spawn_address_suggestions_popup_present(
            open_task,
            open_gen,
            parent_hwnd_raw,
            parent_scale,
            anchor_screen_px,
            (clamped_x, clamped_y),
            (popup_w, popup_h),
            area_px,
            animations_enabled,
            cx,
        );
    }

    fn compute_address_suggestions_anchor(&self, parent_bounds: Bounds<Pixels>) -> (f32, f32, f32) {
        if let Some(b) = self.address_bar_bounds_logical() {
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
        }
    }

    fn build_address_suggestions_callbacks(cx: &Context<Self>) -> AddressSuggestionsCallbacks {
        let weak_self = cx.entity().downgrade();
        let on_select = Rc::new(move |url: String, open_in_bg_tab: bool, app: &mut App| {
            let weak = weak_self.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.close_address_suggestions(true, cx);
                    if open_in_bg_tab {
                        this.open_child_tab_with_url(this.state.active_tab, &url, false, cx);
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
        AddressSuggestionsCallbacks {
            on_select,
            on_delete,
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "popup presentation forwards geometry, anchor, and open task to async spawner"
    )]
    fn spawn_address_suggestions_popup_present(
        open_task: gpui::Task<gpui::Result<WindowHandle<AddressSuggestionsPopupView>>>,
        open_gen: u64,
        parent_hwnd_raw: usize,
        parent_scale: f32,
        anchor_screen_px: Option<(i32, i32)>,
        fallback_origin: (f32, f32),
        popup_size: (f32, f32),
        area_px: PopupAreaPx,
        animations_enabled: bool,
        cx: &mut Context<Self>,
    ) {
        let (clamped_x, clamped_y) = fallback_origin;
        let (popup_w, popup_h) = popup_size;
        let bg_test = is_background_test_mode();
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
                let spec = PopupPresentSpec {
                    popup_hwnd,
                    style: PopupHwndStyle::OwnedFloatingPanel { parent_hwnd_raw },
                    anchor_screen_px,
                    fallback_logical_origin: (clamped_x, clamped_y),
                    width_logical: popup_w,
                    height_logical: final_h,
                    area_px,
                    scale_factor: sf,
                    slide_offset_px: ADDRESS_SUGGESTIONS_SLIDE_OFFSET_PX,
                    animations_enabled,
                    background_test: bg_test,
                };
                let (target_left_px, target_top_px) = prepare_popup_hwnd_for_enter(&spec);
                let _ = handle.update(cx, |view, win, cx| {
                    view.begin_enter(popup_hwnd, target_left_px, target_top_px, popup_w, sf, cx);
                    win.refresh();
                });
                present_prepared_popup_hwnd(&spec);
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

type SuggestionSelectCallback = Rc<dyn Fn(String, bool, &mut App)>;
type SuggestionDeleteCallback = Rc<dyn Fn(String, &mut App)>;

struct AddressSuggestionsCallbacks {
    on_select: SuggestionSelectCallback,
    on_delete: SuggestionDeleteCallback,
}

#[cfg(test)]
mod tests {
    use super::*;
    use vetra_core::{BookmarkId, BookmarkStore, InternalPage};

    #[gpui::test]
    fn address_bar_autocompletes_from_bookmarks_respects_toggle_and_blocks_bookmark_delete(
        cx: &mut gpui::TestAppContext,
    ) {
        static DIR_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let mut store = BookmarkStore::new();
        store
            .add_bookmark(BookmarkId::ROOT, "GitHub", "https://github.com/", 100)
            .unwrap();
        store
            .add_bookmark(
                BookmarkId::ROOT,
                "Rust Docs",
                "https://docs.rs/gpui/latest/gpui/",
                200,
            )
            .unwrap();

        let dir = std::env::temp_dir().join(format!(
            "vetra-addr-sugg-bm-test-{}-{}",
            std::process::id(),
            DIR_COUNTER.fetch_add(1, Ordering::Relaxed)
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
        vcx.simulate_resize(size(px(1000.0), px(640.0)));
        vcx.run_until_parked();

        // 1. With history suggestions off and search suggestions off, bookmarks alone still
        //    populate suggestions and apply inline URL autocomplete.
        view.update_in(vcx, |w, window, cx| {
            w.settings.address_bar_history_suggestions = false;
            w.settings.address_bar_search_suggestions = false;
            w.settings.address_bar_bookmark_suggestions = true;
            w.settings.address_bar_inline_autocomplete = true;
            w.address.focused = true;
            w.address.input.set_text("git".to_string());
            w.refresh_address_suggestions(false, window, cx);
        });
        vcx.run_until_parked();

        view.read_with(vcx, |w, _| {
            assert_eq!(w.address_suggestions.items.len(), 1);
            assert!(w.address_suggestions.items[0].is_bookmark());
            assert_eq!(
                w.address_suggestions.items[0].target_url(),
                "https://github.com/"
            );
            assert_eq!(w.address.input.text(), "github.com");
            assert_eq!(
                w.address_suggestions.inline_target_url.as_deref(),
                Some("https://github.com/")
            );
            assert_eq!(w.resolve_address_bar_submit_target(), "https://github.com/");
        });

        // 2. Shift+Delete on a bookmark suggestion must NOT delete or suppress the bookmark.
        let suppressed = view.update(vcx, VetraWindow::suppress_selected_address_suggestion);
        assert!(!suppressed);
        view.read_with(vcx, |w, _| {
            assert_eq!(w.address_suggestions.items.len(), 1);
            let guard = w.shared_bookmarks.lock().unwrap();
            assert!(guard.store.is_url_bookmarked("https://github.com/"));
        });

        // 3. Disabling bookmark suggestions closes/clears bookmark suggestions.
        view.update_in(vcx, |w, window, cx| {
            w.set_address_bar_bookmark_suggestions(false, cx);
            w.address.input.set_text("git".to_string());
            w.refresh_address_suggestions(false, window, cx);
        });
        vcx.run_until_parked();

        view.read_with(vcx, |w, _| {
            assert_eq!(w.address_suggestions.items, []);
        });

        let _ = std::fs::remove_dir_all(dir);
    }
}
