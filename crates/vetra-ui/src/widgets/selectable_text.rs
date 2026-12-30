use gpui::{
    App, AvailableSpace, Bounds, DefiniteLength, Element, ElementId, GlobalElementId, Hsla,
    InspectorElementId, LayoutId, Length, Pixels, Point, SharedString, Size, Style, TextAlign,
    TextRun, Window, WrappedLine, point, px, rgba, size,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use vetra_core::TextInputState;

use crate::text_input::TextSelectionDrag;

const SELECTION_BG_RGBA: u32 = 0x3b_82_f6_66;

struct SelectableTextLayout {
    bounds: Bounds<Pixels>,
    line_height: Pixels,
    wrapped: WrappedLine,
}

impl SelectableTextLayout {
    fn hit_test(&self, window_pos: Point<Pixels>, closest: bool) -> usize {
        let rel_x = window_pos.x - self.bounds.origin.x;
        let rel_y = window_pos.y - self.bounds.origin.y;
        if rel_y < px(0.0) {
            return 0;
        }
        let total_h = self.wrapped.size(self.line_height).height;
        if rel_y >= total_h {
            return self.wrapped.len();
        }
        let rel_pos = point(rel_x, rel_y);
        let res = if closest {
            self.wrapped
                .closest_index_for_position(rel_pos, self.line_height)
        } else {
            self.wrapped.index_for_position(rel_pos, self.line_height)
        };
        match res {
            Ok(idx) | Err(idx) => idx.min(self.wrapped.len()),
        }
    }
}

/// Shared selection controller for a group of read-only selectable text fields
/// (for example, the fields inside a modal dialog). Only one field holds an
/// active selection at a time.
#[derive(Default)]
pub struct SelectableTextGroup {
    active_field: Option<usize>,
    input: TextInputState,
    drag: TextSelectionDrag,
    layouts: Rc<RefCell<HashMap<usize, SelectableTextLayout>>>,
}

impl SelectableTextGroup {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn is_dragging(&self) -> bool {
        self.drag.is_active()
    }

    pub fn stop_dragging(&mut self) {
        self.drag = TextSelectionDrag::None;
    }

    pub fn clear(&mut self) -> bool {
        let had = self.active_field.is_some() || self.drag.is_active();
        self.active_field = None;
        self.drag = TextSelectionDrag::None;
        had
    }

    #[must_use]
    pub fn selected_range_for(&self, field_id: usize) -> Range<usize> {
        if self.active_field == Some(field_id) {
            self.input.selected_range()
        } else {
            0..0
        }
    }

    #[must_use]
    pub fn selected_text(&self) -> Option<&str> {
        if self.active_field.is_some() && self.input.has_selection() {
            Some(self.input.selected_text())
        } else {
            None
        }
    }

    pub fn select_all_active(&mut self) -> bool {
        if self.active_field.is_some() {
            self.input.select_all();
            self.drag = TextSelectionDrag::None;
            true
        } else {
            false
        }
    }

    fn hit_test_field(&self, field_id: usize, window_pos: Point<Pixels>, closest: bool) -> usize {
        if let Some(layout) = self.layouts.borrow().get(&field_id) {
            layout.hit_test(window_pos, closest)
        } else {
            self.input.text().len()
        }
    }

    pub fn handle_mouse_down(
        &mut self,
        field_id: usize,
        text: &str,
        window_pos: Point<Pixels>,
        click_count: usize,
        shift: bool,
    ) {
        if self.active_field != Some(field_id) || self.input.text() != text {
            self.active_field = Some(field_id);
            self.input = TextInputState::new(text);
        }
        if click_count >= 3 {
            self.input.select_all();
            self.drag = TextSelectionDrag::None;
        } else if click_count == 2 {
            let idx = self.hit_test_field(field_id, window_pos, false);
            let word = self.input.select_word_at(idx);
            self.drag = TextSelectionDrag::Word {
                anchor_start: word.start,
                anchor_end: word.end,
            };
        } else {
            let idx = self.hit_test_field(field_id, window_pos, true);
            self.input.set_cursor(idx, shift);
            self.drag = TextSelectionDrag::Character;
        }
    }

    pub fn handle_drag_move(&mut self, window_pos: Point<Pixels>) -> bool {
        let Some(field_id) = self.active_field else {
            self.drag = TextSelectionDrag::None;
            return false;
        };
        match self.drag {
            TextSelectionDrag::None
            | TextSelectionDrag::PendingUnfocused { .. }
            | TextSelectionDrag::UnfocusedCharacter => false,
            TextSelectionDrag::Character => {
                let idx = self.hit_test_field(field_id, window_pos, true);
                self.input.set_cursor(idx, true);
                true
            }
            TextSelectionDrag::Word {
                anchor_start,
                anchor_end,
            } => {
                let idx = self.hit_test_field(field_id, window_pos, false);
                self.input
                    .extend_word_selection(anchor_start..anchor_end, idx);
                true
            }
        }
    }

    #[must_use]
    pub fn element(
        &self,
        field_id: usize,
        text: impl Into<SharedString>,
        font_size_px: f32,
        line_height_px: f32,
        color: Hsla,
    ) -> SelectableText {
        SelectableText {
            field_id,
            text: text.into(),
            font_size: px(font_size_px),
            line_height: px(line_height_px),
            color,
            selection: self.selected_range_for(field_id),
            layouts: self.layouts.clone(),
            measured: Rc::new(RefCell::new(None)),
        }
    }
}

/// Read-only single- or multi-line wrapped text element with native selection
/// highlight painting and pixel-accurate hit-testing.
pub struct SelectableText {
    field_id: usize,
    text: SharedString,
    font_size: Pixels,
    line_height: Pixels,
    color: Hsla,
    selection: Range<usize>,
    layouts: Rc<RefCell<HashMap<usize, SelectableTextLayout>>>,
    measured: Rc<RefCell<Option<WrappedLine>>>,
}

fn build_selection_runs(
    len: usize,
    font: &gpui::Font,
    color: Hsla,
    selection: &Range<usize>,
) -> Vec<TextRun> {
    let start = selection.start.min(len);
    let end = selection.end.min(len).max(start);
    let mut runs = Vec::with_capacity(3);
    if start > 0 {
        runs.push(TextRun {
            len: start,
            font: font.clone(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        });
    }
    if end > start {
        runs.push(TextRun {
            len: end - start,
            font: font.clone(),
            color,
            background_color: Some(rgba(SELECTION_BG_RGBA).into()),
            underline: None,
            strikethrough: None,
        });
    }
    if end < len {
        runs.push(TextRun {
            len: len - end,
            font: font.clone(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        });
    }
    if runs.is_empty() {
        runs.push(TextRun {
            len: 0,
            font: font.clone(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        });
    }
    runs
}

impl Element for SelectableText {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        _cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let style = Style {
            size: Size {
                width: Length::Definite(DefiniteLength::Fraction(1.0)),
                height: Length::Auto,
            },
            ..Style::default()
        };
        let text = self.text.clone();
        let font_size = self.font_size;
        let line_height = self.line_height;
        let color = self.color;
        let selection = self.selection.clone();
        let measured = self.measured.clone();
        let font = window.text_style().font();

        let layout_id = window.request_measured_layout(
            style,
            move |known_dimensions, available_space, window, _cx| {
                let wrap_width = known_dimensions.width.or(match available_space.width {
                    AvailableSpace::Definite(w) => Some(w),
                    _ => None,
                });
                let runs = build_selection_runs(text.len(), &font, color, &selection);
                let shaped = window
                    .text_system()
                    .shape_text(text.clone(), font_size, &runs, wrap_width, None)
                    .ok()
                    .and_then(|mut lines| lines.drain(..).next());
                let measured_size = if let Some(ref line) = shaped {
                    let s = line.size(line_height);
                    size(wrap_width.unwrap_or(s.width), s.height.max(line_height))
                } else {
                    size(wrap_width.unwrap_or(px(0.0)), line_height)
                };
                *measured.borrow_mut() = shaped;
                measured_size
            },
        );
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(wrapped) = self.measured.borrow_mut().take() else {
            return;
        };
        let _ = wrapped.paint_background(
            bounds.origin,
            self.line_height,
            TextAlign::Left,
            Some(bounds),
            window,
            cx,
        );
        let _ = wrapped.paint(
            bounds.origin,
            self.line_height,
            TextAlign::Left,
            Some(bounds),
            window,
            cx,
        );
        self.layouts.borrow_mut().insert(
            self.field_id,
            SelectableTextLayout {
                bounds,
                line_height: self.line_height,
                wrapped,
            },
        );
    }
}
