//! Cursor movement and text-mutation primitives for [`TextArea`], split out of
//! `text_area.rs` to keep that file under the project's 800-line cap.
//!
//! These are the low-level funnels the widget's key/mouse handlers call:
//! `insert_str`/`delete` mutate the buffer (`replace_before_caret_now`, the
//! on-screen keyboard's word replacement, through `insert_str`) (and fire `on_change` — see
//! `callbacks.rs` — and record an undo step each, handing the history the
//! edits they made — see `undo.rs` and `text_edit.rs`; typed
//! characters and single Backspaces / Deletes extend the step of their run,
//! see `undo_group.rs`), while `move_cursor_to`/`move_char`/`move_line` reposition
//! the caret without touching the text, ending any such run. They are `pub(super)` so the sibling
//! `widget_impl` and `scroll` modules can drive them. Every text-changing
//! funnel returns without a change while the area is read-only
//! (`read_only.rs`), whatever path reached it.

use super::caret_api::{settled_ends, settled_range};
use super::text_edit::{replace_recorded, Edit};
use super::undo_group::EditKind;
use super::*;

impl TextArea {
    /// Insert a string at the cursor, replacing any active selection.
    /// Line ends are normalised to `'\n'` (C#'s paste and typed `'\r'`), and
    /// the edit is one undo step (`undo.rs`). The text filter judges it first
    /// and may refuse it or cut it short (`text_filter.rs`).
    pub(super) fn insert_str(&mut self, s: &str) {
        self.insert_str_as(s, EditKind::Other, None);
    }

    /// [`insert_str`](Self::insert_str), leaving the caret `caret` bytes
    /// into the inserted text (after line-ending normalisation; moved back
    /// to a character boundary and kept inside it) rather than after it. The
    /// undo step's caret is that one too, so redo puts it back there. An
    /// accepted suggestion with a caret offset inserts through here
    /// (`suggestions.rs`).
    pub(super) fn insert_str_with_caret(&mut self, s: &str, caret: usize) {
        self.insert_str_as(s, EditKind::Other, Some(caret));
    }

    /// Insert one typed character at the cursor as [`insert_str`](Self::insert_str)
    /// does, recorded so that a run of typing shares one undo step
    /// (`undo_group.rs`).
    pub(super) fn insert_typed_char(&mut self, c: char) {
        let mut buf = [0u8; 4];
        self.insert_str_as(c.encode_utf8(&mut buf), EditKind::Typed(c), None);
    }

    /// [`insert_str`](Self::insert_str), recording the edit as `kind`, the
    /// caret `caret` bytes into the insert (`None`: after it).
    fn insert_str_as(&mut self, s: &str, kind: EditKind, caret: Option<usize>) {
        if self.read_only {
            return;
        }
        let (normalized, _) = normalize_line_endings(s, 0);
        let Some(s) = self.text_filter_cut(normalized.as_str()) else {
            return;
        };
        self.begin_undoable_edit();
        let mut st = self.edit.borrow_mut();
        let (lo, hi) = (st.cursor.min(st.anchor), st.cursor.max(st.anchor));
        // Make sure we slice at grapheme boundaries.
        let lo = lo.min(st.text.len());
        let hi = hi.min(st.text.len());
        let edit = replace_recorded(&mut st.text, lo..hi, s);
        let in_insert = caret.map_or(s.len(), |c| {
            crate::widgets::text_field_core::floor_char_boundary(s, c)
        });
        st.cursor = lo + in_insert;
        st.anchor = st.cursor;
        st.note_text_change();
        drop(st);
        self.record_edits_as(kind, vec![edit]);
        self.mark_dirty();
        self.notify_change();
    }

    /// Delete the current selection, or (if empty) `dir` chars toward
    /// the supplied side.  `-1` = backspace, `+1` = delete, `0` = just
    /// collapse the selection (cut path).
    pub(super) fn delete(&mut self, dir: i32) {
        if self.read_only {
            return;
        }
        self.begin_undoable_edit();
        let mut st = self.edit.borrow_mut();
        let (lo, hi) = (st.cursor.min(st.anchor), st.cursor.max(st.anchor));
        // A run of single-character deletes at a collapsed caret shares a
        // step (`undo_group.rs`); a selection delete is a step of its own.
        let kind = match (lo != hi, dir.signum()) {
            (false, -1) => EditKind::DeleteBackward,
            (false, 1) => EditKind::DeleteForward,
            _ => EditKind::Other,
        };
        let mut edits = Vec::new();
        if lo != hi {
            edits.push(replace_recorded(&mut st.text, lo..hi, ""));
            st.cursor = lo;
            st.anchor = lo;
        } else if dir < 0 && st.cursor > 0 {
            let cur = st.cursor;
            let prev = prev_char_boundary(&st.text, cur);
            edits.push(replace_recorded(&mut st.text, prev..cur, ""));
            st.cursor = prev;
            st.anchor = prev;
        } else if dir > 0 && st.cursor < st.text.len() {
            let cur = st.cursor;
            let next = next_char_boundary(&st.text, cur);
            edits.push(replace_recorded(&mut st.text, cur..next, ""));
        }
        st.note_text_change();
        drop(st);
        self.record_edits_as(kind, edits);
        self.mark_dirty();
        self.notify_change();
    }

    /// Move the caret one word toward `dir` (`-1` = previous word / Ctrl+Left,
    /// `+1` = next word / Ctrl+Right). `extend_selection` leaves the anchor put
    /// so the selection grows (Shift held); otherwise the selection collapses.
    /// Word boundaries come from the shared [`text_field_core`] helpers, so
    /// TextArea and TextField agree on what "a word" is.
    pub(super) fn move_word(&mut self, dir: i32, extend_selection: bool) {
        let st = self.edit.borrow();
        let p = if dir < 0 {
            prev_word_boundary(&st.text, settled_ends(&st).1)
        } else {
            next_word_boundary(&st.text, settled_ends(&st).1)
        };
        drop(st);
        self.move_cursor_to(p, extend_selection);
    }

    /// Delete a whole word toward `dir` (`-1` = Ctrl+Backspace, `+1` =
    /// Ctrl+Delete). An active selection takes precedence and is deleted whole,
    /// matching every mainstream editor; only when the selection is empty does
    /// the word-boundary deletion kick in.
    pub(super) fn delete_word(&mut self, dir: i32) {
        if self.read_only {
            return;
        }
        self.begin_undoable_edit();
        let mut st = self.edit.borrow_mut();
        let (lo, hi) = (st.cursor.min(st.anchor), st.cursor.max(st.anchor));
        let mut edits = Vec::new();
        if lo != hi {
            edits.push(replace_recorded(&mut st.text, lo..hi, ""));
            st.cursor = lo;
            st.anchor = lo;
        } else if dir < 0 && st.cursor > 0 {
            let cur = st.cursor;
            let prev = prev_word_boundary(&st.text, cur);
            edits.push(replace_recorded(&mut st.text, prev..cur, ""));
            st.cursor = prev;
            st.anchor = prev;
        } else if dir > 0 && st.cursor < st.text.len() {
            let cur = st.cursor;
            let next = next_word_boundary(&st.text, cur);
            edits.push(replace_recorded(&mut st.text, cur..next, ""));
        }
        st.note_text_change();
        drop(st);
        self.record_edits_as(EditKind::Other, edits);
        self.mark_dirty();
        self.notify_change();
    }

    /// The start of the visual (wrapped) line holding the caret: where Home
    /// and the Mac Command+Left go. The caret's line is wrapped for real
    /// first (`lazy_wrap.rs`).
    pub(super) fn visual_line_start_at_cursor(&mut self) -> usize {
        self.resolve_for_caret();
        let cur = self.edit.borrow().cursor;
        let rows = self.rows();
        rows.get(rows.row_for_byte(cur)).map_or(0, |row| row.start)
    }

    /// The end of the visual (wrapped) line holding the caret: where End and
    /// the Mac Command+Right go. The caret's line is wrapped for real first
    /// (`lazy_wrap.rs`).
    pub(super) fn visual_line_end_at_cursor(&mut self) -> usize {
        self.resolve_for_caret();
        let cursor = self.edit.borrow().cursor;
        let rows = self.rows();
        rows.get(rows.row_for_byte(cursor))
            .map_or(rows.text().len(), |row| row.end)
    }

    /// Mac Command+Backspace: delete from the start of the caret's visual
    /// line to the caret. As in C#, deleting is "select back to there, then
    /// delete the selection", so an active selection is deleted instead.
    pub(super) fn delete_to_line_start(&mut self) {
        if self.read_only {
            return;
        }
        self.settle_caret();
        let start = self.visual_line_start_at_cursor();
        {
            let mut st = self.edit.borrow_mut();
            if st.cursor == st.anchor {
                if start >= st.cursor {
                    // already at the line start: nothing lies before it
                    return;
                }
                st.anchor = start;
            }
        }
        self.delete(-1);
    }

    /// Insert one indent (`TAB_WIDTH` spaces) at the start of every logical
    /// line the current selection touches. Selection endpoints ride along so
    /// the same characters stay selected — an endpoint sitting exactly at a
    /// line start does not move, so the fresh indent falls *inside* the
    /// selection (matching common code editors). Drives the multi-line Tab.
    pub(super) fn indent_selection(&mut self) {
        if self.read_only {
            return;
        }
        if self.text_filter.is_some() {
            let st = self.edit.borrow();
            let (lo, hi) = settled_range(&st);
            let starts = touched_line_starts(&st.text, lo, hi);
            let mut result = st.text.clone();
            for &s in starts.iter().rev() {
                result.insert_str(s, INDENT);
            }
            let inserted = INDENT.repeat(starts.len());
            drop(st);
            if !self.text_filter_accepts(&inserted, &result) {
                return;
            }
        }
        self.begin_undoable_edit();
        let mut st = self.edit.borrow_mut();
        let (lo, hi) = (st.cursor.min(st.anchor), st.cursor.max(st.anchor));
        let starts = touched_line_starts(&st.text, lo, hi);
        // Insert descending so earlier line-start offsets stay valid.
        let edits: Vec<Edit> = starts
            .iter()
            .rev()
            .map(|&s| replace_recorded(&mut st.text, s..s, INDENT))
            .collect();
        // Shift an endpoint right by one indent for every inserted line start
        // strictly before it.
        let shift =
            |p: usize| -> usize { p + INDENT.len() * starts.iter().filter(|&&s| s < p).count() };
        st.cursor = shift(st.cursor);
        st.anchor = shift(st.anchor);
        st.note_text_change();
        drop(st);
        self.record_edits_as(EditKind::Other, edits);
        self.mark_dirty();
        self.notify_change();
    }

    /// Remove one indent from the start of every logical line the selection
    /// touches (or just the caret's line when there is no multi-line
    /// selection). Each line loses one leading tab or up to `TAB_WIDTH` leading
    /// spaces — whatever it actually has, so a shallowly-indented line is not
    /// over-trimmed. Endpoints/caret shift left to preserve the selected text;
    /// a position inside a removed run clamps to its line start. Drives
    /// Shift+Tab.
    pub(super) fn outdent_selection(&mut self) {
        if self.read_only {
            return;
        }
        self.begin_undoable_edit();
        let mut st = self.edit.borrow_mut();
        let (lo, hi) = (st.cursor.min(st.anchor), st.cursor.max(st.anchor));
        let starts = touched_line_starts(&st.text, lo, hi);
        // How many bytes to strip from each touched line, measured on the
        // original text.
        let removals: Vec<(usize, usize)> = starts
            .iter()
            .map(|&s| {
                let line_end = st.text[s..]
                    .find('\n')
                    .map(|i| s + i)
                    .unwrap_or(st.text.len());
                (s, leading_outdent_len(&st.text[s..line_end]))
            })
            .collect();
        // Remove descending so earlier offsets stay valid.
        let mut edits = Vec::new();
        for &(s, r) in removals.iter().rev() {
            if r > 0 {
                edits.push(replace_recorded(&mut st.text, s..s + r, ""));
            }
        }
        // Map an original offset to its post-removal position.
        let adjust = |p: usize| -> usize {
            let mut removed_before = 0usize;
            for &(s, r) in &removals {
                if r == 0 {
                    continue;
                }
                if p >= s + r {
                    removed_before += r;
                } else if p > s {
                    // Inside the removed run — clamp to the line start.
                    removed_before += p - s;
                }
            }
            p - removed_before
        };
        st.cursor = adjust(st.cursor);
        st.anchor = adjust(st.anchor);
        st.note_text_change();
        drop(st);
        self.record_edits_as(EditKind::Other, edits);
        self.mark_dirty();
        self.notify_change();
    }

    /// Handle the caret/selection change for a fresh pointer press. `clicks` is
    /// the multi-click count (1 = single, 2 = double, 3 = triple). A double
    /// selects the word under `off`, a triple the logical line (paragraph);
    /// `shift` extends the existing selection to `off`.
    pub(super) fn begin_pointer_selection(&mut self, off: usize, clicks: u32, shift: bool) {
        if shift {
            self.select_granularity = SelectGranularity::Char;
            self.select_pivot = (off, off);
            self.move_cursor_to(off, /*with_selection=*/ true);
            return;
        }
        let text = self.edit.borrow().text.clone();
        match clicks {
            n if n >= 3 => {
                self.select_granularity = SelectGranularity::Line;
                let (start, end) = paragraph_range_at(&text, off);
                self.select_pivot = (start, end);
                self.set_selection(start, end);
            }
            2 => {
                self.select_granularity = SelectGranularity::Word;
                let (start, end) = word_range_at(&text, off);
                self.select_pivot = (start, end);
                self.set_selection(start, end);
            }
            _ => {
                self.select_granularity = SelectGranularity::Char;
                self.select_pivot = (off, off);
                self.move_cursor_to(off, /*with_selection=*/ false);
            }
        }
    }

    /// Extend the selection during a drag, honouring the granularity the
    /// initiating click established. `off` is the caret byte offset under the
    /// pointer.
    pub(super) fn extend_selection_drag(&mut self, off: usize) {
        match self.select_granularity {
            SelectGranularity::Char => self.move_cursor_to(off, /*with_selection=*/ true),
            SelectGranularity::Word => {
                let text = self.edit.borrow().text.clone();
                let (pivot_start, pivot_end) = self.select_pivot;
                let (cs, ce) = word_range_at(&text, off);
                if off >= pivot_end {
                    self.set_caret_anchor(ce, pivot_start);
                } else {
                    self.set_caret_anchor(cs, pivot_end);
                }
            }
            SelectGranularity::Line => {
                let text = self.edit.borrow().text.clone();
                let (pivot_start, pivot_end) = self.select_pivot;
                let (cs, ce) = paragraph_range_at(&text, off);
                if off >= pivot_end {
                    self.set_caret_anchor(ce, pivot_start);
                } else {
                    self.set_caret_anchor(cs, pivot_end);
                }
            }
        }
    }

    /// Set anchor and cursor to a sorted `[start, end)` selection, caret at the
    /// end.
    pub(super) fn set_selection(&mut self, start: usize, end: usize) {
        self.break_undo_group();
        let mut st = self.edit.borrow_mut();
        let len = st.text.len();
        st.anchor = start.min(len);
        st.cursor = end.min(len);
    }

    /// Place the caret at `cursor` with the selection anchored at `anchor`
    /// (both clamped to the text length).
    pub(super) fn set_caret_anchor(&mut self, cursor: usize, anchor: usize) {
        self.break_undo_group();
        let mut st = self.edit.borrow_mut();
        let len = st.text.len();
        st.cursor = cursor.min(len);
        st.anchor = anchor.min(len);
    }

    /// Move cursor to an absolute byte offset.  `with_selection=false`
    /// collapses anchor with cursor; `true` leaves the anchor alone
    /// so a selection is extended.
    pub(super) fn move_cursor_to(&mut self, pos: usize, with_selection: bool) {
        self.break_undo_group();
        let mut st = self.edit.borrow_mut();
        let p = pos.min(st.text.len());
        st.cursor = p;
        if !with_selection {
            st.anchor = p;
        }
    }

    /// Cursor one char left / right.
    pub(super) fn move_char(&mut self, dir: i32, with_selection: bool) {
        let st = self.edit.borrow();
        let p = if dir < 0 {
            prev_char_boundary(&st.text, settled_ends(&st).1)
        } else {
            next_char_boundary(&st.text, settled_ends(&st).1)
        };
        drop(st);
        self.move_cursor_to(p, with_selection);
    }

    /// Cursor one visual line up / down.  `dir` = −1 for up, +1 for down.
    pub(super) fn move_line(&mut self, dir: i32, with_selection: bool) {
        self.move_lines(dir as isize, with_selection);
    }

    /// Cursor `delta` visual lines up (negative) or down (positive), preserving
    /// the pixel column. Clamps to the first/last visual line. Shared by arrow
    /// navigation ([`move_line`](Self::move_line)) and PageUp/PageDown. The
    /// caret's line and the lines the move reaches are wrapped for real
    /// before their rows are read (`lazy_wrap.rs`).
    pub(super) fn move_lines(&mut self, delta: isize, with_selection: bool) {
        self.resolve_for_caret();
        let row_count = self.row_count();
        if row_count == 0 {
            return;
        }
        let cursor = self.edit.borrow().cursor;
        let cur_line = self.line_for_cursor(cursor) as isize;
        let last = row_count as isize - 1;
        let target_line = (cur_line + delta).clamp(0, last);
        if target_line == cur_line {
            return;
        }
        let cur_line = cur_line as usize;
        let target_line = target_line as usize;
        // Preserve horizontal position (pixel column, not byte column),
        // measured relative to the current line's aligned start so left /
        // center / right alignment all keep the caret in the same column.
        let target = {
            let rows = self.rows();
            let cur_line_x = rows
                .get(cur_line)
                .map(|l| self.line_x_start(&l))
                .unwrap_or(self.padding);
            let cur_x = self.pos_for_cursor(cursor).x - cur_line_x;
            // Find byte offset in target_line closest to `cur_x` (`long_row.rs`).
            let Some(line) = rows.get(target_line) else {
                return;
            };
            line.start + self.row_nearest_boundary(&line, cur_x)
        };
        self.move_cursor_to(target, with_selection);
    }
}

/// One indentation level, code-editor style: spaces, not a hard tab. Matches
/// the plain-Tab insertion the widget already used.
const INDENT: &str = "    ";
/// Number of spaces removed by a single outdent when a line is space-indented.
const TAB_WIDTH: usize = 4;

/// Byte offsets of the start of every logical line (`\n`-delimited) that the
/// selection `[lo, hi)` touches. For an empty selection this is just the
/// caret's line. The exclusive end `hi` is stepped back one byte so a
/// selection that stops exactly at a line start does not drag that next line
/// into an indent/outdent — the caret is "before" it, not on it.
fn touched_line_starts(text: &str, lo: usize, hi: usize) -> Vec<usize> {
    let first = text[..lo].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let end_pos = if hi > lo { hi - 1 } else { lo };
    let mut starts = Vec::new();
    let mut s = first;
    loop {
        starts.push(s);
        match text[s..].find('\n') {
            Some(off) => {
                let next = s + off + 1;
                if next > end_pos {
                    break;
                }
                s = next;
            }
            None => break,
        }
    }
    starts
}

/// Bytes of leading indentation a single outdent strips from `line`: one hard
/// tab, or up to [`TAB_WIDTH`] leading spaces (fewer if the line has fewer).
fn leading_outdent_len(line: &str) -> usize {
    if line.starts_with('\t') {
        1
    } else {
        // Every leading space is one byte, so the count is also the byte len.
        line.chars()
            .take_while(|&c| c == ' ')
            .take(TAB_WIDTH)
            .count()
    }
}

impl TextArea {
    /// The word before the caret, the next character and whether nothing is
    /// selected ([`Widget::caret_word`]), read without copying the text.
    /// While a composition shows, the caret is its start, as for
    /// `text_up_to_caret`.
    pub(super) fn caret_word_now(&self) -> Option<crate::widget::CaretWord> {
        use crate::widgets::on_screen_keyboard::word_before_caret;
        if self.composition.is_some() {
            let before = self.text_up_to_caret()?;
            return Some(crate::widget::CaretWord {
                word: word_before_caret(&before).to_string(),
                next: None,
                collapsed: true,
            });
        }
        let st = self.edit.borrow();
        let (lo, hi) = settled_range(&st);
        Some(crate::widget::CaretWord {
            word: word_before_caret(st.text.get(..lo)?).to_string(),
            next: st.text.get(hi..).and_then(|t| t.chars().next()),
            collapsed: lo == hi,
        })
    }

    /// Put `text` in place of the `bytes` bytes before a collapsed caret as
    /// one undo step ([`Widget::replace_before_caret`]): the word is
    /// selected and `text` inserted over it, and the step starts from where
    /// the last edit left the caret. `false` (nothing changed) while disabled
    /// or read-only, with a selection or composition, or when the filter
    /// refuses `text`.
    pub(super) fn replace_before_caret_now(&mut self, bytes: usize, text: &str) -> bool {
        if !self.enabled_now() || self.read_only || self.composition.is_some() {
            return false;
        }
        self.settle_caret();
        let (normalized, _) = normalize_line_endings(text, 0);
        if self.text_filter_cut(normalized.as_str()) != Some(normalized.as_str()) {
            return false;
        }
        {
            let mut st = self.edit.borrow_mut();
            if st.cursor != st.anchor {
                return false;
            }
            match st.cursor.checked_sub(bytes) {
                Some(lo) if st.text.is_char_boundary(lo) => st.anchor = lo,
                _ => return false,
            }
        }
        self.insert_str(&normalized);
        true
    }
}
