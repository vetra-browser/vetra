use gpui::{App, ClipboardItem, KeyDownEvent, ShapedLine, px};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;
use vetra_core::TextInputState;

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
    pub(crate) dragging: bool,
    pub(crate) caret_active_at: Instant,
    pub(crate) shaped_line: Rc<RefCell<Option<ShapedLine>>>,
    pub(crate) text_origin_x: Rc<RefCell<f32>>,
    paste_sanitizer: Option<fn(&str) -> String>,
}

impl TextInputController {
    pub(crate) fn new(initial_text: impl Into<String>, now: Instant) -> Self {
        Self {
            input: TextInputState::new(initial_text),
            focused: false,
            dragging: false,
            caret_active_at: now,
            shaped_line: Rc::new(RefCell::new(None)),
            text_origin_x: Rc::new(RefCell::new(0.0)),
            paste_sanitizer: None,
        }
    }

    pub(crate) fn with_paste_sanitizer(mut self, sanitizer: fn(&str) -> String) -> Self {
        self.paste_sanitizer = Some(sanitizer);
        self
    }

    pub(crate) fn index_for_x(&self, window_x: f32) -> usize {
        let origin_x = *self.text_origin_x.borrow();
        let rel_x = (window_x - origin_x).max(0.0);
        if let Some(ref line) = *self.shaped_line.borrow() {
            line.closest_index_for_x(px(rel_x))
        } else {
            self.input.text().len()
        }
    }

    pub(crate) fn blur(&mut self) {
        self.focused = false;
        self.dragging = false;
    }

    pub(crate) fn focus_select_all(&mut self, now: Instant) {
        self.focused = true;
        self.dragging = false;
        self.caret_active_at = now;
        self.input.select_all();
    }

    pub(crate) fn handle_drag_move(&mut self, window_x: f32, now: Instant) -> bool {
        if self.dragging && self.focused {
            let idx = self.index_for_x(window_x);
            self.input.set_cursor(idx, true);
            self.caret_active_at = now;
            true
        } else {
            false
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
            self.dragging = false;
            self.input.select_all();
        } else {
            let idx = self.index_for_x(window_x);
            if click_count >= 3 {
                self.input.select_all();
                self.dragging = false;
            } else if click_count == 2 {
                self.input.select_word_at(idx);
                self.dragging = false;
            } else {
                self.input.set_cursor(idx, shift);
                self.dragging = true;
            }
        }
    }

    pub(crate) fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        key_canonical: &str,
        cx: &mut App,
    ) -> TextInputKeyOutcome {
        let ks = &event.keystroke;
        let ctrl = ks.modifiers.control || ks.modifiers.platform;
        let shift = ks.modifiers.shift;
        let alt = ks.modifiers.alt;

        self.caret_active_at = Instant::now();
        if ctrl && !alt {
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
        } else if !ctrl && !alt {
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
                    if let Some(ref ch) = ks.key_char
                        && !ch.chars().any(char::is_control)
                    {
                        self.input.insert_str(ch);
                        TextInputKeyOutcome::TextChanged
                    } else {
                        TextInputKeyOutcome::Ignored
                    }
                }
            }
        } else {
            TextInputKeyOutcome::Ignored
        }
    }
}
