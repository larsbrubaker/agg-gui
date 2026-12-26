//! The caret and selection API agg-sharp's `InternalTextEditWidget` exposes,
//! on [`TextArea`]: line spacing as a multiple of the em (C#'s
//! `TypeFacePrinter.LineSpacing`), the caret's offset from the start of the
//! text (`InsertBarPosition`), the caret and selection-start character indices
//! with C#'s out-of-range-tolerant setters (`CharIndexToInsertBefore`,
//! `SelectionIndexToStartBefore`) and `CopySelection`; the byte selection,
//! its text and the caret-to-start/end helpers; and the raw byte
//! selection the on-screen keyboard's caret gestures read and put back
//! ([`Widget::text_selection`](crate::widget::Widget::text_selection)). The laid-out content
//! height (C#'s auto-sized `Height`) is `content_height` in `scroll.rs`.
//!
//! Split out of `text_area.rs` (the widget) next to `geometry.rs` (the
//! byte-offset ↔ widget-local mapping these build on).

use super::*;
use crate::widgets::text_field_core::floor_char_boundary;

/// The `(anchor, caret)` of `st` as places in its text. The buffer is shared
/// and its owner may put them anywhere, inside a character or past the end;
/// either then counts as the place before. Whoever cuts the text at them takes
/// them from here, and an edit writes them back first
/// ([`TextArea::settle_caret`]).
pub(super) fn settled_ends(st: &TextEditState) -> (usize, usize) {
    let floor = |at| floor_char_boundary(&st.text, at);
    (floor(st.anchor), floor(st.cursor))
}

/// The selection of `st` in order, by its [`settled_ends`].
pub(super) fn settled_range(st: &TextEditState) -> (usize, usize) {
    let (anchor, caret) = settled_ends(st);
    (anchor.min(caret), anchor.max(caret))
}

/// Byte offset of character `char_index` in `text`, clamped to its end.
pub(super) fn byte_of_char(text: &str, char_index: usize) -> usize {
    text.char_indices()
        .nth(char_index)
        .map_or(text.len(), |(byte, _)| byte)
}

/// Character index of byte offset `byte` in `text`.
fn char_of_byte(text: &str, byte: usize) -> usize {
    text[..floor_char_boundary(text, byte)].chars().count()
}

/// C#'s index setters take any `int`: below zero is the start, past the end
/// is the end.
fn clamp_char_index(text: &str, index: i32) -> usize {
    let len = text.chars().count();
    usize::try_from(index).map_or(0, |i| i.min(len))
}

impl TextArea {
    /// Line advance as a multiple of the font size (C#'s
    /// `TypeFacePrinter.LineSpacing`). agg-gui's default is 1.35; C#'s
    /// `TextEditWidget` advances one em per line (1.0). With a line spacing
    /// set, the widget's minimum height is one line box (C#'s auto-sized edit
    /// widget) rather than the default's roomier 1.6 em.
    pub fn with_line_spacing(mut self, spacing: f64) -> Self {
        self.line_spacing = Some(spacing);
        self.mark_dirty();
        self
    }

    /// Distance from one line's top to the next's, in pixels.
    pub(super) fn line_advance(&self) -> f64 {
        self.font_size * self.line_spacing.unwrap_or(DEFAULT_LINE_SPACING)
    }

    /// The smallest text height `layout` gives the widget: room for one line.
    pub(super) fn min_text_height(&self) -> f64 {
        match self.line_spacing {
            Some(_) => self.line_advance(),
            None => self.font_size * 1.6,
        }
    }

    /// C# `InsertBarPosition`: the caret's offset from the start of the text
    /// at the last layout, Y-up — `x` is the advance from its line's start,
    /// `y` is `0` on the first line and minus one line advance per line
    /// below it. Independent of padding, alignment and scrolling.
    pub fn insert_bar_position(&self) -> Point {
        let cursor = self.edit.borrow().cursor;
        let rows = self.rows();
        let line_idx = rows.row_for_byte(cursor);
        let Some(line) = rows.get(line_idx) else {
            return Point::ORIGIN;
        };
        let seg_end = cursor.clamp(line.start, line.end);
        let x = rows
            .text()
            .get(line.start..seg_end)
            .map_or(0.0, |seg| self.row_caret_x(&line, seg));
        Point::new(x, -(line_idx as f64) * self.cached_line_h)
    }

    /// C# `CharIndexToInsertBefore`: the caret as a character index.
    pub fn char_index_to_insert_before(&self) -> usize {
        let st = self.edit.borrow();
        char_of_byte(&st.text, st.cursor)
    }

    /// C# `SelectionIndexToStartBefore`: the selection's fixed end (the
    /// anchor) as a character index; equal to the caret when nothing is
    /// selected.
    pub fn selection_index_to_start_before(&self) -> usize {
        let st = self.edit.borrow();
        char_of_byte(&st.text, st.anchor)
    }

    /// C# `CharIndexToInsertBefore = index`: move the caret, keeping the
    /// selection's anchor. Out-of-range indices clamp to the text, as C#'s
    /// `Selection` and `CopySelection` read them.
    pub fn set_char_index_to_insert_before(&mut self, index: i32) {
        let mut st = self.edit.borrow_mut();
        let byte = byte_of_char(&st.text, clamp_char_index(&st.text, index));
        st.cursor = byte;
        drop(st);
        crate::animation::request_draw();
    }

    /// C# `SelectionIndexToStartBefore = index`: move the selection's anchor,
    /// clamped like [`set_char_index_to_insert_before`](Self::set_char_index_to_insert_before).
    /// A `TextArea` is selecting whenever anchor and caret differ, so C#'s
    /// `Selecting = true` has no separate switch.
    pub fn set_selection_index_to_start_before(&mut self, index: i32) {
        let mut st = self.edit.borrow_mut();
        let byte = byte_of_char(&st.text, clamp_char_index(&st.text, index));
        st.anchor = byte;
        drop(st);
        crate::animation::request_draw();
    }

    /// C# `CopySelection`: put the selected text on the clipboard. When
    /// nothing is selected it copies the caret's line if the area was built
    /// [`with_line_clipboard_when_empty`](Self::with_line_clipboard_when_empty), and
    /// nothing otherwise (C#'s behaviour, the default).
    pub fn copy_selection(&mut self) {
        self.clipboard_copy();
    }

    /// The selection as `(anchor, caret)` byte offsets ([`settled_ends`]).
    pub(super) fn anchor_and_caret(&self) -> (usize, usize) {
        settled_ends(&self.edit.borrow())
    }

    /// Put the anchor and caret where they count ([`settled_ends`]), before an
    /// edit there.
    pub(super) fn settle_caret(&self) {
        let mut st = self.edit.borrow_mut();
        (st.anchor, st.cursor) = settled_ends(&st);
    }

    /// Put the selection at `(anchor, caret)` byte offsets (clamped to the
    /// text and its character boundaries) and keep the caret in view. The
    /// selection it already has changes nothing.
    pub(super) fn set_anchor_and_caret(&mut self, anchor: usize, caret: usize) {
        let target = {
            let st = self.edit.borrow();
            let floor = |at| floor_char_boundary(&st.text, at);
            (floor(anchor), floor(caret))
        };
        if target == self.anchor_and_caret() {
            return;
        }
        {
            let mut st = self.edit.borrow_mut();
            (st.anchor, st.cursor) = target;
        }
        self.ensure_cursor_visible();
        crate::animation::request_draw();
    }
}

impl TextArea {
    /// Current selection as a sorted `[start, end)` byte range, or `None` when
    /// nothing is selected.
    pub fn selection(&self) -> Option<(usize, usize)> {
        let (lo, hi) = settled_range(&self.edit.borrow());
        (lo < hi).then_some((lo, hi))
    }

    /// The currently-selected substring (empty when there is no selection).
    pub fn selected_text(&self) -> String {
        let st = self.edit.borrow();
        let (lo, hi) = settled_range(&st);
        st.text[lo..hi].to_string()
    }

    /// Collapse the selection and place the cursor at the very start.
    pub fn set_cursor_to_start(&mut self) {
        let mut st = self.edit.borrow_mut();
        st.cursor = 0;
        st.anchor = 0;
    }

    /// Collapse the selection and place the cursor at the very end.
    pub fn set_cursor_to_end(&mut self) {
        let mut st = self.edit.borrow_mut();
        let end = st.text.len();
        st.cursor = end;
        st.anchor = end;
    }
}
