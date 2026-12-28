use std::ops::Range;

/// Single-line UTF-8 text input state with caret, selection anchor, word navigation,
/// and clipboard-friendly editing operations.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextInputState {
    text: String,
    /// Caret byte offset (always on a valid UTF-8 char boundary).
    cursor: usize,
    /// Selection anchor byte offset (equals `cursor` when there is no selection).
    anchor: usize,
}

impl TextInputState {
    pub fn new(initial: impl Into<String>) -> Self {
        let text = sanitize_single_line(&initial.into());
        let len = text.len();
        Self {
            text,
            cursor: len,
            anchor: len,
        }
    }

    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    #[must_use]
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    #[must_use]
    pub fn anchor(&self) -> usize {
        self.anchor
    }

    #[must_use]
    pub fn selected_range(&self) -> Range<usize> {
        if self.anchor <= self.cursor {
            self.anchor..self.cursor
        } else {
            self.cursor..self.anchor
        }
    }

    #[must_use]
    pub fn has_selection(&self) -> bool {
        self.anchor != self.cursor
    }

    #[must_use]
    pub fn selected_text(&self) -> &str {
        let range = self.selected_range();
        &self.text[range]
    }

    pub fn set_text(&mut self, text: impl Into<String>) {
        self.text = sanitize_single_line(&text.into());
        let len = self.text.len();
        self.cursor = len;
        self.anchor = len;
    }

    pub fn set_text_with_selection(
        &mut self,
        text: impl Into<String>,
        anchor: usize,
        cursor: usize,
    ) {
        self.text = sanitize_single_line(&text.into());
        self.anchor = self.clamp_to_char_boundary(anchor);
        self.cursor = self.clamp_to_char_boundary(cursor);
    }

    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.cursor = self.text.len();
    }

    pub fn clear_selection(&mut self) {
        self.anchor = self.cursor;
    }

    pub fn set_cursor(&mut self, byte_index: usize, keep_anchor: bool) {
        let clamped = self.clamp_to_char_boundary(byte_index);
        self.cursor = clamped;
        if !keep_anchor {
            self.anchor = clamped;
        }
    }

    pub fn word_range_at(&self, byte_index: usize) -> Range<usize> {
        let idx = self.clamp_to_char_boundary(byte_index);
        if self.text.is_empty() {
            return 0..0;
        }
        let probe = if idx == self.text.len() {
            self.prev_char_boundary(idx)
        } else {
            idx
        };
        let target_is_word = self.text[probe..].chars().next().is_some_and(is_word_char);

        let mut start = probe;
        while start > 0 {
            let prev = self.prev_char_boundary(start);
            let Some(ch) = self.text[prev..start].chars().next() else {
                break;
            };
            if is_word_char(ch) != target_is_word {
                break;
            }
            start = prev;
        }

        let mut end = probe;
        while let Some(ch) = self.text[end..].chars().next() {
            if is_word_char(ch) != target_is_word {
                break;
            }
            end += ch.len_utf8();
        }

        start..end
    }

    pub fn select_word_at(&mut self, byte_index: usize) -> Range<usize> {
        let range = self.word_range_at(byte_index);
        self.anchor = range.start;
        self.cursor = range.end;
        range
    }

    pub fn extend_word_selection(&mut self, anchor_word: Range<usize>, byte_index: usize) {
        let anchor_start = self.clamp_to_char_boundary(anchor_word.start);
        let anchor_end = self
            .clamp_to_char_boundary(anchor_word.end)
            .max(anchor_start);
        let target = self.word_range_at(byte_index);
        if target.start < anchor_start {
            self.anchor = anchor_end;
            self.cursor = target.start;
        } else if target.end > anchor_end {
            self.anchor = anchor_start;
            self.cursor = target.end;
        } else {
            self.anchor = anchor_start;
            self.cursor = anchor_end;
        }
    }

    pub fn insert_str(&mut self, input: &str) {
        let clean = sanitize_single_line(input);
        let range = self.selected_range();
        self.text.replace_range(range.clone(), &clean);
        let new_pos = range.start + clean.len();
        self.cursor = new_pos;
        self.anchor = new_pos;
    }

    pub fn cut_selected(&mut self) -> Option<String> {
        if !self.has_selection() {
            return None;
        }
        let range = self.selected_range();
        let cut = self.text[range.clone()].to_string();
        self.text.replace_range(range.clone(), "");
        self.cursor = range.start;
        self.anchor = range.start;
        Some(cut)
    }

    pub fn backspace(&mut self, by_word: bool) {
        if self.has_selection() {
            let range = self.selected_range();
            self.text.replace_range(range.clone(), "");
            self.cursor = range.start;
            self.anchor = range.start;
            return;
        }
        if self.cursor == 0 {
            return;
        }
        let target = if by_word {
            self.prev_word_boundary(self.cursor)
        } else {
            self.prev_char_boundary(self.cursor)
        };
        self.text.replace_range(target..self.cursor, "");
        self.cursor = target;
        self.anchor = target;
    }

    pub fn delete(&mut self, by_word: bool) {
        if self.has_selection() {
            let range = self.selected_range();
            self.text.replace_range(range.clone(), "");
            self.cursor = range.start;
            self.anchor = range.start;
            return;
        }
        if self.cursor >= self.text.len() {
            return;
        }
        let target = if by_word {
            self.next_word_boundary(self.cursor)
        } else {
            self.next_char_boundary(self.cursor)
        };
        self.text.replace_range(self.cursor..target, "");
        self.anchor = self.cursor;
    }

    pub fn move_left(&mut self, select: bool, by_word: bool) {
        if !select && !by_word && self.has_selection() {
            let start = self.selected_range().start;
            self.cursor = start;
            self.anchor = start;
            return;
        }
        let target = if by_word {
            self.prev_word_boundary(self.cursor)
        } else {
            self.prev_char_boundary(self.cursor)
        };
        self.cursor = target;
        if !select {
            self.anchor = target;
        }
    }

    pub fn move_right(&mut self, select: bool, by_word: bool) {
        if !select && !by_word && self.has_selection() {
            let end = self.selected_range().end;
            self.cursor = end;
            self.anchor = end;
            return;
        }
        let target = if by_word {
            self.next_word_boundary(self.cursor)
        } else {
            self.next_char_boundary(self.cursor)
        };
        self.cursor = target;
        if !select {
            self.anchor = target;
        }
    }

    pub fn move_home(&mut self, select: bool) {
        self.cursor = 0;
        if !select {
            self.anchor = 0;
        }
    }

    pub fn move_end(&mut self, select: bool) {
        self.cursor = self.text.len();
        if !select {
            self.anchor = self.cursor;
        }
    }

    fn clamp_to_char_boundary(&self, index: usize) -> usize {
        let mut idx = index.min(self.text.len());
        while idx > 0 && !self.text.is_char_boundary(idx) {
            idx -= 1;
        }
        idx
    }

    fn prev_char_boundary(&self, index: usize) -> usize {
        if index == 0 {
            return 0;
        }
        let mut idx = index.min(self.text.len()) - 1;
        while idx > 0 && !self.text.is_char_boundary(idx) {
            idx -= 1;
        }
        idx
    }

    fn next_char_boundary(&self, index: usize) -> usize {
        if index >= self.text.len() {
            return self.text.len();
        }
        let ch = self.text[index..].chars().next().unwrap();
        index + ch.len_utf8()
    }

    fn prev_word_boundary(&self, index: usize) -> usize {
        let mut idx = self.clamp_to_char_boundary(index);
        while idx > 0 {
            let prev = self.prev_char_boundary(idx);
            let ch = self.text[prev..idx].chars().next().unwrap();
            if is_word_char(ch) {
                break;
            }
            idx = prev;
        }
        while idx > 0 {
            let prev = self.prev_char_boundary(idx);
            let ch = self.text[prev..idx].chars().next().unwrap();
            if !is_word_char(ch) {
                break;
            }
            idx = prev;
        }
        idx
    }

    fn next_word_boundary(&self, index: usize) -> usize {
        let mut idx = self.clamp_to_char_boundary(index);
        while idx < self.text.len() {
            let ch = self.text[idx..].chars().next().unwrap();
            if !is_word_char(ch) {
                break;
            }
            idx += ch.len_utf8();
        }
        while idx < self.text.len() {
            let ch = self.text[idx..].chars().next().unwrap();
            if is_word_char(ch) {
                break;
            }
            idx += ch.len_utf8();
        }
        idx
    }
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn sanitize_single_line(s: &str) -> String {
    s.chars().filter(|&c| c != '\r' && c != '\n').collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_all_and_replace_works() {
        let mut input = TextInputState::new("https://example.com");
        input.select_all();
        assert_eq!(input.selected_text(), "https://example.com");
        input.insert_str("https://rust-lang.org");
        assert_eq!(input.text(), "https://rust-lang.org");
        assert!(!input.has_selection());
        assert_eq!(input.cursor(), input.text().len());
    }

    #[test]
    fn utf8_cyrillic_cursor_selection_and_deletion() {
        let mut input = TextInputState::new("привет мир");
        input.move_left(true, false);
        input.move_left(true, false);
        input.move_left(true, false);
        assert_eq!(input.selected_text(), "мир");
        input.insert_str("Vetra");
        assert_eq!(input.text(), "привет Vetra");

        input.move_home(false);
        input.move_right(true, true);
        assert_eq!(input.selected_text(), "привет ");
        let cut = input.cut_selected();
        assert_eq!(cut.as_deref(), Some("привет "));
        assert_eq!(input.text(), "Vetra");
    }

    #[test]
    fn arrows_word_jump_backspace_and_delete() {
        let mut input = TextInputState::new("https://example.com/docs");
        input.move_left(false, true);
        assert_eq!(&input.text()[input.cursor()..], "docs");
        input.backspace(false);
        assert_eq!(input.text(), "https://example.comdocs");
        input.delete(true);
        assert_eq!(input.text(), "https://example.com");
    }

    #[test]
    fn double_click_selects_word_segment() {
        let mut input = TextInputState::new("https://example.com/path");
        let idx = input.text().find("amp").unwrap();
        let word = input.select_word_at(idx);
        assert_eq!(input.selected_text(), "example");
        assert_eq!(word, 8..15);
    }

    #[test]
    fn extend_word_selection_keeps_anchor_word_when_dragging_right_and_left() {
        let mut input = TextInputState::new("https://example.com/docs/guide");
        let idx = input.text().find("amp").unwrap();
        let anchor_word = input.select_word_at(idx);
        assert_eq!(input.selected_text(), "example");

        let com_idx = input.text().find("com").unwrap();
        input.extend_word_selection(anchor_word.clone(), com_idx);
        assert_eq!(input.selected_text(), "example.com");
        assert_eq!(input.anchor(), anchor_word.start);
        assert_eq!(input.cursor(), com_idx + 3);

        let scheme_idx = input.text().find("tps").unwrap();
        input.extend_word_selection(anchor_word.clone(), scheme_idx);
        assert_eq!(input.selected_text(), "https://example");
        assert_eq!(input.anchor(), anchor_word.end);
        assert_eq!(input.cursor(), 0);

        // Subsequent Shift+Right shrinks from the active left edge while keeping anchor_word.end.
        input.move_right(true, false);
        assert_eq!(input.selected_text(), "ttps://example");

        // Returning onto the original anchor word restores exact initial word selection.
        input.extend_word_selection(anchor_word, idx);
        assert_eq!(input.selected_text(), "example");
    }
}
