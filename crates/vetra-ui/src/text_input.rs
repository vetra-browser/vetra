use gpui::{
    App, Canvas, ClipboardItem, DispatchPhase, KeyDownEvent, LineLayout, MouseButton,
    MouseMoveEvent, MouseUpEvent, ShapedLine, Window, canvas, px,
};
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::time::Instant;
use vetra_core::TextInputState;

const UNFOCUSED_DRAG_THRESHOLD_PX: f32 = 3.0;

/// Shaped shortened URL layout paired with the full-text byte ranges of each visible span,
/// used to hit-test press-and-drag gestures on an unfocused address bar before reveal.
pub(crate) struct UnfocusedUrlHitMap {
    pub(crate) line: ShapedLine,
    pub(crate) visible_ranges: Vec<Range<usize>>,
}

/// Maps a byte offset inside the concatenated visible spans back to its byte offset in the full URL.
pub(crate) fn shown_byte_to_full_byte(
    visible_ranges: &[Range<usize>],
    shown_idx: usize,
    full_len: usize,
) -> usize {
    let mut shown_cursor = 0usize;
    for range in visible_ranges {
        let seg_len = range.len();
        if shown_idx <= shown_cursor + seg_len {
            return range.start + (shown_idx - shown_cursor);
        }
        shown_cursor += seg_len;
    }
    visible_ranges.last().map_or(full_len, |r| r.end)
}

/// Maps a byte offset in the full URL to its corresponding byte offset in the concatenated visible spans.
pub(crate) fn full_byte_to_shown_byte(visible_ranges: &[Range<usize>], full_idx: usize) -> usize {
    let mut shown_cursor = 0usize;
    for range in visible_ranges {
        if full_idx <= range.start {
            return shown_cursor;
        }
        if full_idx <= range.end {
            return shown_cursor + (full_idx - range.start);
        }
        shown_cursor += range.len();
    }
    shown_cursor
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum TextSelectionDrag {
    #[default]
    None,
    /// First mouse-down on an unfocused address bar: holds the shortened URL unrevealed
    /// until either the pointer drags past the threshold (entering `UnfocusedCharacter`)
    /// or releases (revealing the full URL and selecting all).
    PendingUnfocused { down_x_bits: u32 },
    /// Active character-granularity drag started on an unfocused address bar before reveal.
    UnfocusedCharacter,
    /// Character-granularity selection drag started by a single click.
    Character,
    /// Word-granularity selection drag started by a double-click, anchored to the initial token.
    Word {
        anchor_start: usize,
        anchor_end: usize,
    },
}

impl TextSelectionDrag {
    pub(crate) fn is_active(self) -> bool {
        !matches!(self, Self::None)
    }
}

/// Zero-size paint-phase listener that keeps active text-selection drags updating
/// and terminating cleanly even when a captured mouse pointer moves or releases
/// outside the window's root hitbox.
pub(crate) fn text_drag_capture_canvas(
    mut on_move: impl FnMut(&MouseMoveEvent, &mut Window, &mut App) + 'static,
    mut on_up: impl FnMut(&MouseUpEvent, &mut Window, &mut App) + 'static,
) -> Canvas<()> {
    canvas(
        |_, _, _| {},
        move |_, (), window, _cx| {
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    on_move(event, window, cx);
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                    on_up(event, window, cx);
                }
            });
        },
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TextInputKeyOutcome {
    /// Key was not consumed by text editing (caller may dispatch shortcuts).
    Ignored,
    /// Selection, caret, or clipboard changed without mutating the text buffer.
    Handled,
    /// Text buffer content changed (cut, paste, backspace, delete, or character insert).
    TextChanged,
    /// Plain `Enter` pressed (no Ctrl/Cmd/Alt).
    Submitted,
    /// Plain `Escape` pressed (no Ctrl/Cmd/Alt).
    Escaped,
}

/// Shared state and single-line keyboard/hit-test controller for GPUI text inputs
/// (address bar, Settings search, History search).
pub(crate) struct TextInputController {
    pub(crate) input: TextInputState,
    pub(crate) focused: bool,
    pub(crate) drag: TextSelectionDrag,
    pub(crate) caret_active_at: Instant,
    pub(crate) shaped_line: Rc<RefCell<Option<ShapedLine>>>,
    pub(crate) unfocused_hit_map: Rc<RefCell<Option<UnfocusedUrlHitMap>>>,
    pub(crate) text_origin_x: Rc<RefCell<f32>>,
    paste_sanitizer: Option<fn(&str) -> String>,
    #[cfg(test)]
    test_layout: Option<LineLayout>,
}

impl TextInputController {
    pub(crate) fn new(initial_text: impl Into<String>, now: Instant) -> Self {
        Self {
            input: TextInputState::new(initial_text),
            focused: false,
            drag: TextSelectionDrag::None,
            caret_active_at: now,
            shaped_line: Rc::new(RefCell::new(None)),
            unfocused_hit_map: Rc::new(RefCell::new(None)),
            text_origin_x: Rc::new(RefCell::new(0.0)),
            paste_sanitizer: None,
            #[cfg(test)]
            test_layout: None,
        }
    }

    pub(crate) fn with_paste_sanitizer(mut self, sanitizer: fn(&str) -> String) -> Self {
        self.paste_sanitizer = Some(sanitizer);
        self
    }

    pub(crate) fn is_dragging(&self) -> bool {
        self.drag.is_active()
    }

    pub(crate) fn holds_url_reveal(&self) -> bool {
        matches!(
            self.drag,
            TextSelectionDrag::PendingUnfocused { .. } | TextSelectionDrag::UnfocusedCharacter
        )
    }

    pub(crate) fn is_pending_unfocused(&self) -> bool {
        matches!(self.drag, TextSelectionDrag::PendingUnfocused { .. })
    }

    /// Stops any active drag. Returns `true` when finishing an unfocused address-bar
    /// press/drag changed selection or released a held URL reveal (caller should notify UI).
    pub(crate) fn stop_dragging(&mut self) -> bool {
        match std::mem::replace(&mut self.drag, TextSelectionDrag::None) {
            TextSelectionDrag::PendingUnfocused { .. } => {
                self.input.select_all();
                true
            }
            TextSelectionDrag::UnfocusedCharacter => true,
            TextSelectionDrag::None
            | TextSelectionDrag::Character
            | TextSelectionDrag::Word { .. } => false,
        }
    }

    fn caret_index_in_layout(layout: &LineLayout, rel_x: f32) -> usize {
        layout.closest_index_for_x(px(rel_x.max(0.0)))
    }

    fn word_index_in_layout(layout: &LineLayout, rel_x: f32, text_len: usize) -> usize {
        layout.index_for_x(px(rel_x.max(0.0))).unwrap_or(text_len)
    }

    pub(crate) fn index_for_x(&self, window_x: f32) -> usize {
        let origin_x = *self.text_origin_x.borrow();
        let rel_x = window_x - origin_x;
        if let Some(ref line) = *self.shaped_line.borrow() {
            Self::caret_index_in_layout(line, rel_x)
        } else {
            #[cfg(test)]
            if let Some(ref layout) = self.test_layout {
                return Self::caret_index_in_layout(layout, rel_x);
            }
            self.input.text().len()
        }
    }

    pub(crate) fn unfocused_index_for_x(&self, window_x: f32) -> usize {
        let origin_x = *self.text_origin_x.borrow();
        let rel_x = window_x - origin_x;
        if let Some(ref map) = *self.unfocused_hit_map.borrow() {
            let shown_idx = Self::caret_index_in_layout(&map.line, rel_x);
            return shown_byte_to_full_byte(
                &map.visible_ranges,
                shown_idx,
                self.input.text().len(),
            );
        }
        self.index_for_x(window_x)
    }

    pub(crate) fn word_index_for_x(&self, window_x: f32) -> usize {
        let origin_x = *self.text_origin_x.borrow();
        let rel_x = window_x - origin_x;
        let text_len = self.input.text().len();
        if let Some(ref line) = *self.shaped_line.borrow() {
            Self::word_index_in_layout(line, rel_x, text_len)
        } else {
            #[cfg(test)]
            if let Some(ref layout) = self.test_layout {
                return Self::word_index_in_layout(layout, rel_x, text_len);
            }
            text_len
        }
    }

    pub(crate) fn blur(&mut self) {
        self.focused = false;
        self.drag = TextSelectionDrag::None;
    }

    pub(crate) fn focus_select_all(&mut self, now: Instant) {
        self.focused = true;
        self.drag = TextSelectionDrag::None;
        self.caret_active_at = now;
        self.input.select_all();
    }

    pub(crate) fn handle_drag_move(&mut self, window_x: f32, now: Instant) -> bool {
        if !self.focused {
            self.drag = TextSelectionDrag::None;
            return false;
        }
        match self.drag {
            TextSelectionDrag::None => false,
            TextSelectionDrag::PendingUnfocused { down_x_bits } => {
                let down_x = f32::from_bits(down_x_bits);
                if (window_x - down_x).abs() < UNFOCUSED_DRAG_THRESHOLD_PX {
                    return false;
                }
                self.drag = TextSelectionDrag::UnfocusedCharacter;
                let idx = self.unfocused_index_for_x(window_x);
                self.input.set_cursor(idx, true);
                self.caret_active_at = now;
                true
            }
            TextSelectionDrag::UnfocusedCharacter => {
                let idx = self.unfocused_index_for_x(window_x);
                self.input.set_cursor(idx, true);
                self.caret_active_at = now;
                true
            }
            TextSelectionDrag::Character => {
                let idx = self.index_for_x(window_x);
                self.input.set_cursor(idx, true);
                self.caret_active_at = now;
                true
            }
            TextSelectionDrag::Word {
                anchor_start,
                anchor_end,
            } => {
                let idx = self.word_index_for_x(window_x);
                self.input
                    .extend_word_selection(anchor_start..anchor_end, idx);
                self.caret_active_at = now;
                true
            }
        }
    }

    /// Address-bar mouse-down: when unfocused on a non-empty URL, holds the shortened
    /// display unrevealed until mouse-up (select-all + reveal) or a drag past the
    /// threshold (selecting a visible slice without jumping).
    pub(crate) fn handle_address_mouse_down(
        &mut self,
        window_x: f32,
        click_count: usize,
        shift: bool,
        now: Instant,
    ) {
        if !self.focused && !self.input.text().is_empty() {
            self.caret_active_at = now;
            self.focused = true;
            let idx = self.unfocused_index_for_x(window_x);
            self.input.set_cursor(idx, false);
            self.drag = TextSelectionDrag::PendingUnfocused {
                down_x_bits: window_x.to_bits(),
            };
        } else {
            self.handle_mouse_down(window_x, click_count, shift, now);
        }
    }

    pub(crate) fn handle_mouse_down(
        &mut self,
        window_x: f32,
        click_count: usize,
        shift: bool,
        now: Instant,
    ) {
        self.caret_active_at = now;
        if !self.focused {
            self.focused = true;
            self.drag = TextSelectionDrag::None;
            self.input.select_all();
        } else if click_count >= 3 {
            self.input.select_all();
            self.drag = TextSelectionDrag::None;
        } else if click_count == 2 {
            let idx = self.word_index_for_x(window_x);
            let word = self.input.select_word_at(idx);
            self.drag = TextSelectionDrag::Word {
                anchor_start: word.start,
                anchor_end: word.end,
            };
        } else {
            let idx = self.index_for_x(window_x);
            self.input.set_cursor(idx, shift);
            self.drag = TextSelectionDrag::Character;
        }
    }

    pub(crate) fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        key_canonical: &str,
        cx: &mut App,
    ) -> TextInputKeyOutcome {
        if matches!(self.drag, TextSelectionDrag::PendingUnfocused { .. }) {
            self.input.select_all();
            self.drag = TextSelectionDrag::None;
        } else if matches!(self.drag, TextSelectionDrag::UnfocusedCharacter) {
            self.drag = TextSelectionDrag::None;
        }
        let ks = &event.keystroke;
        let ctrl = ks.modifiers.control || ks.modifiers.platform;
        let shift = ks.modifiers.shift;
        let alt = ks.modifiers.alt;

        self.caret_active_at = Instant::now();
        let outcome = if ctrl && !alt {
            self.handle_ctrl_key_down(key_canonical, shift, cx)
        } else if !ctrl && !alt {
            self.handle_plain_key_down(key_canonical, shift, ks.key_char.as_deref())
        } else {
            TextInputKeyOutcome::Ignored
        };
        if outcome != TextInputKeyOutcome::Ignored {
            self.stop_dragging();
        }
        outcome
    }

    fn handle_ctrl_key_down(
        &mut self,
        key_canonical: &str,
        shift: bool,
        cx: &mut App,
    ) -> TextInputKeyOutcome {
        match key_canonical {
            "a" if !shift => {
                self.input.select_all();
                TextInputKeyOutcome::Handled
            }
            "c" if !shift => {
                if self.input.has_selection() {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        self.input.selected_text().to_string(),
                    ));
                }
                TextInputKeyOutcome::Handled
            }
            "x" if !shift => {
                if let Some(cut) = self.input.cut_selected() {
                    cx.write_to_clipboard(ClipboardItem::new_string(cut));
                    TextInputKeyOutcome::TextChanged
                } else {
                    TextInputKeyOutcome::Handled
                }
            }
            "v" if !shift => {
                if let Some(item) = cx.read_from_clipboard()
                    && let Some(text) = item.text()
                {
                    let sanitized = match self.paste_sanitizer {
                        Some(f) => f(&text),
                        None => text,
                    };
                    self.input.insert_str(&sanitized);
                    TextInputKeyOutcome::TextChanged
                } else {
                    TextInputKeyOutcome::Handled
                }
            }
            "left" => {
                self.input.move_left(shift, true);
                TextInputKeyOutcome::Handled
            }
            "right" => {
                self.input.move_right(shift, true);
                TextInputKeyOutcome::Handled
            }
            "backspace" => {
                self.input.backspace(true);
                TextInputKeyOutcome::TextChanged
            }
            "delete" => {
                self.input.delete(true);
                TextInputKeyOutcome::TextChanged
            }
            _ => TextInputKeyOutcome::Ignored,
        }
    }

    fn handle_plain_key_down(
        &mut self,
        key_canonical: &str,
        shift: bool,
        key_char: Option<&str>,
    ) -> TextInputKeyOutcome {
        match key_canonical {
            "enter" => TextInputKeyOutcome::Submitted,
            "escape" => TextInputKeyOutcome::Escaped,
            "left" => {
                self.input.move_left(shift, false);
                TextInputKeyOutcome::Handled
            }
            "right" => {
                self.input.move_right(shift, false);
                TextInputKeyOutcome::Handled
            }
            "home" => {
                self.input.move_home(shift);
                TextInputKeyOutcome::Handled
            }
            "end" => {
                self.input.move_end(shift);
                TextInputKeyOutcome::Handled
            }
            "backspace" => {
                self.input.backspace(false);
                TextInputKeyOutcome::TextChanged
            }
            "delete" => {
                self.input.delete(false);
                TextInputKeyOutcome::TextChanged
            }
            _ => {
                if let Some(ch) = key_char
                    && !ch.chars().any(char::is_control)
                {
                    self.input.insert_str(ch);
                    TextInputKeyOutcome::TextChanged
                } else {
                    TextInputKeyOutcome::Ignored
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{FontId, GlyphId, LineLayout, ShapedGlyph, ShapedGlyphs, ShapedRun, point};

    fn make_monospace_controller(text: &str, origin_x: f32, char_w: f32) -> TextInputController {
        let now = Instant::now();
        let mut ctrl = TextInputController::new(text, now);
        *ctrl.text_origin_x.borrow_mut() = origin_x;
        ctrl.test_layout = Some(make_monospace_layout(text, char_w));
        ctrl
    }

    fn x_at_char(origin_x: f32, char_w: f32, char_idx: usize, frac_within_char: f32) -> f32 {
        origin_x + (vetra_core::num::usize_to_f32(char_idx) + frac_within_char) * char_w
    }

    #[test]
    fn double_click_hold_and_drag_extends_selection_by_whole_words_both_ways() {
        // Char positions (each 10px wide, origin_x = 100):
        // 0..5:   "https"
        // 5..8:   "://"
        // 8..15:  "example"
        // 15..16: "."
        // 16..19: "com"
        // 19..20: "/"
        // 20..24: "docs"
        // 24..25: "/"
        // 25..30: "guide"
        let url = "https://example.com/docs/guide";
        let origin = 100.0;
        let cw = 10.0;
        let mut ctrl = make_monospace_controller(url, origin, cw);
        let now = Instant::now();

        // 1st click on unfocused address bar focuses and selects all.
        ctrl.handle_mouse_down(x_at_char(origin, cw, 10, 0.4), 1, false, now);
        assert!(ctrl.focused);
        assert_eq!(ctrl.input.selected_text(), url);

        // 2nd click of double-click on "example" (char 10 = 'a') selects "example" and starts word drag.
        ctrl.handle_mouse_down(x_at_char(origin, cw, 10, 0.4), 2, false, now);
        assert_eq!(ctrl.input.selected_text(), "example");

        // Dragging within "example" keeps "example" selected.
        assert!(ctrl.handle_drag_move(x_at_char(origin, cw, 14, 0.8), now));
        assert_eq!(ctrl.input.selected_text(), "example");

        // Dragging onto "." includes "."
        assert!(ctrl.handle_drag_move(x_at_char(origin, cw, 15, 0.3), now));
        assert_eq!(ctrl.input.selected_text(), "example.");

        // Dragging onto the very start of 'c' in "com" snaps immediately to the end of "com".
        assert!(ctrl.handle_drag_move(x_at_char(origin, cw, 16, 0.1), now));
        assert_eq!(ctrl.input.selected_text(), "example.com");
        assert_eq!(ctrl.input.anchor(), 8);
        assert_eq!(ctrl.input.cursor(), 19);

        // Dragging further right onto 'd' in "docs" selects "example.com/docs".
        assert!(ctrl.handle_drag_move(x_at_char(origin, cw, 20, 0.2), now));
        assert_eq!(ctrl.input.selected_text(), "example.com/docs");

        // Dragging past the right end of the text selects through "guide".
        assert!(ctrl.handle_drag_move(origin + 500.0, now));
        assert_eq!(ctrl.input.selected_text(), "example.com/docs/guide");

        // Reversing back onto "example" without releasing restores just "example".
        assert!(ctrl.handle_drag_move(x_at_char(origin, cw, 9, 0.5), now));
        assert_eq!(ctrl.input.selected_text(), "example");

        // Continuing left onto "://" keeps the entire anchor word "example" selected!
        assert!(ctrl.handle_drag_move(x_at_char(origin, cw, 6, 0.5), now));
        assert_eq!(ctrl.input.selected_text(), "://example");
        assert_eq!(ctrl.input.anchor(), 15);
        assert_eq!(ctrl.input.cursor(), 5);

        // Continuing left onto 't' of "https" (and past origin_x) selects "https://example".
        assert!(ctrl.handle_drag_move(x_at_char(origin, cw, 4, 0.8), now));
        assert_eq!(ctrl.input.selected_text(), "https://example");
        assert!(ctrl.handle_drag_move(-25.0, now));
        assert_eq!(ctrl.input.selected_text(), "https://example");
        assert_eq!(ctrl.input.anchor(), 15);
        assert_eq!(ctrl.input.cursor(), 0);

        // Releasing the mouse button stops word dragging so subsequent pointer moves leave selection intact.
        ctrl.stop_dragging();
        assert!(!ctrl.is_dragging());
        assert!(!ctrl.handle_drag_move(x_at_char(origin, cw, 22, 0.5), now));
        assert_eq!(ctrl.input.selected_text(), "https://example");
    }

    #[test]
    fn double_click_on_right_half_of_last_letter_before_dot_selects_word_not_dot() {
        let url = "https://example.com";
        let origin = 50.0;
        let cw = 10.0;
        let mut ctrl = make_monospace_controller(url, origin, cw);
        ctrl.focused = true;
        let now = Instant::now();

        // Char 14 is the trailing 'e' of "example", right before '.' at char 15.
        // Clicking at 85% across 'e' is visually inside 'e', even though closest_index_for_x
        // would snap the caret boundary to index 15 ('.').
        ctrl.handle_mouse_down(x_at_char(origin, cw, 14, 0.85), 2, false, now);
        assert_eq!(ctrl.input.selected_text(), "example");
    }

    #[test]
    fn double_click_drag_handles_cyrillic_utf8_words_and_triple_click_stays_all() {
        // Char indices:
        // 0..8:   "https://"
        // 8..14:  "пример"
        // 14..15: "."
        // 15..17: "рф"
        // 17..18: "/"
        // 18..22: "путь"
        let url = "https://пример.рф/путь";
        let origin = 20.0;
        let cw = 10.0;
        let mut ctrl = make_monospace_controller(url, origin, cw);
        ctrl.focused = true;
        let now = Instant::now();

        // Double-click "рф" (char 15) and drag left to "пример" (char 13, right half of 'р'), then right to "путь" (char 18).
        ctrl.handle_mouse_down(x_at_char(origin, cw, 15, 0.7), 2, false, now);
        assert_eq!(ctrl.input.selected_text(), "рф");

        assert!(ctrl.handle_drag_move(x_at_char(origin, cw, 13, 0.8), now));
        assert_eq!(ctrl.input.selected_text(), "пример.рф");

        assert!(ctrl.handle_drag_move(x_at_char(origin, cw, 18, 0.1), now));
        assert_eq!(ctrl.input.selected_text(), "рф/путь");

        // Triple-click selects all and moving mouse while held keeps the whole line selected.
        ctrl.handle_mouse_down(x_at_char(origin, cw, 10, 0.3), 3, false, now);
        assert_eq!(ctrl.input.selected_text(), url);
        assert!(!ctrl.handle_drag_move(x_at_char(origin, cw, 2, 0.5), now));
        assert_eq!(ctrl.input.selected_text(), url);
    }

    #[test]
    fn visible_span_byte_mapping_round_trips_with_hidden_prefix_and_middle() {
        // "https://www.example.com:8080/docs/page"
        // Hidden: "https://www." (0..12), ":8080" (23..28)
        // Visible: "example.com" (12..23), "/docs/page" (28..38)
        let full = "https://www.example.com:8080/docs/page";
        let ranges = vec![12..23, 28..38];

        assert_eq!(shown_byte_to_full_byte(&ranges, 0, full.len()), 12);
        assert_eq!(shown_byte_to_full_byte(&ranges, 11, full.len()), 23);
        assert_eq!(shown_byte_to_full_byte(&ranges, 12, full.len()), 29);
        assert_eq!(shown_byte_to_full_byte(&ranges, 21, full.len()), 38);

        assert_eq!(full_byte_to_shown_byte(&ranges, 0), 0);
        assert_eq!(full_byte_to_shown_byte(&ranges, 12), 0);
        assert_eq!(full_byte_to_shown_byte(&ranges, 23), 11);
        assert_eq!(full_byte_to_shown_byte(&ranges, 25), 11);
        assert_eq!(full_byte_to_shown_byte(&ranges, 29), 12);
        assert_eq!(full_byte_to_shown_byte(&ranges, 38), 21);
    }

    #[test]
    fn address_mouse_down_holds_reveal_until_mouse_up_or_drag_threshold() {
        let url = "https://www.example.com/docs";
        let origin = 10.0;
        let cw = 10.0;
        let mut ctrl = make_monospace_controller(url, origin, cw);
        let now = Instant::now();

        // Click without dragging beyond 3px -> holds reveal on down, selects all on up.
        ctrl.handle_address_mouse_down(x_at_char(origin, cw, 5, 0.2), 1, false, now);
        assert!(ctrl.focused);
        assert!(ctrl.holds_url_reveal());
        assert!(ctrl.is_pending_unfocused());
        assert_eq!(ctrl.input.selected_text(), "");
        assert!(!ctrl.handle_drag_move(x_at_char(origin, cw, 5, 0.3), now));
        assert!(ctrl.stop_dragging());
        assert!(!ctrl.holds_url_reveal());
        assert_eq!(ctrl.input.selected_text(), url);

        // Blur and press-and-drag beyond threshold -> keeps partial selection on up.
        ctrl.blur();
        ctrl.handle_address_mouse_down(x_at_char(origin, cw, 12, 0.1), 1, false, now);
        assert!(ctrl.holds_url_reveal());
        assert!(ctrl.handle_drag_move(x_at_char(origin, cw, 19, 0.1), now));
        assert!(ctrl.holds_url_reveal());
        assert!(!ctrl.is_pending_unfocused());
        assert_eq!(ctrl.input.selected_text(), "example");
        assert!(ctrl.stop_dragging());
        assert!(!ctrl.holds_url_reveal());
        assert_eq!(ctrl.input.selected_text(), "example");
    }

    fn make_monospace_layout(text: &str, char_w: f32) -> LineLayout {
        let mut glyphs = Vec::new();
        let mut x = 0.0_f32;
        for (byte_idx, _) in text.char_indices() {
            glyphs.push(ShapedGlyph {
                id: GlyphId(0),
                position: point(px(x), px(0.0)),
                index: byte_idx,
                is_emoji: false,
            });
            x += char_w;
        }
        LineLayout {
            font_size: px(16.0),
            width: px(x),
            ascent: px(12.0),
            descent: px(4.0),
            runs: vec![ShapedRun {
                font_id: FontId(0),
                glyphs: ShapedGlyphs::from_vec(glyphs),
            }],
            len: text.len(),
        }
    }
}
