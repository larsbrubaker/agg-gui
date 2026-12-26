//! The line clipboard: with nothing selected, Copy, Cut and Paste work on the
//! caret's whole line, as code editors do (VS Code's
//! `editor.emptySelectionClipboard`). Off by default, because a plain text box
//! copies and cuts nothing without a selection and pastes at the caret, and
//! apps rely on that; [`TextArea::with_line_clipboard_when_empty`] turns it on.
//!
//! The line is the caret's logical line, between newlines in the text rather
//! than a soft-wrapped visual row, with its line ending (`"\n"` or `"\r\n"`, as
//! the buffer holds it). The last line, which has no ending, gets a `"\n"`, so
//! pasting it gives a whole line.
//!
//! - Copy puts the line on the clipboard; the caret, the selection and the
//!   text stay as they are, and a read-only area copies the line too.
//! - Cut puts the line on the clipboard and takes it out of the text, as one
//!   undo step. The last line takes the line ending before it along, so no
//!   empty line is left behind. The caret goes to the line that takes the cut
//!   line's place (the next one, or the one above when the last line was cut)
//!   at the same column, clamped to that line's length, as VS Code does. A
//!   read-only area refuses it and leaves the clipboard alone.
//! - Both mark the clipboard text as a line copy
//!   ([`crate::clipboard::set_line_text`]). Paste with nothing selected,
//!   while the clipboard still holds exactly that text
//!   ([`crate::clipboard::is_line_copy`]), inserts it at the start of the
//!   caret's line, wherever the caret is in it: the line goes in above, and the
//!   caret keeps its place in its own line, now one line lower, so pasting
//!   again stacks another copy above. One undo step. Paste over a selection
//!   replaces the selection as usual, and a clipboard any other copy has
//!   written since (in this program or another) pastes at the caret.
//! - An input method's composition (`ime.rs`) is never part of the line:
//!   Copy reads the committed text and leaves the composition showing; Cut
//!   and Paste cancel it first, as every edit does, and only then read the
//!   caret, so their offsets describe the buffer they edit. A composition
//!   that had displaced a selection puts it back, and Cut and Paste then work
//!   on that selection as usual.
//!
//! The clipboard verbs in `context_menu.rs` (`clipboard_copy`,
//! `clipboard_cut`, `clipboard_paste`), behind the Ctrl/Cmd chords
//! (`event_impl.rs`), the right-click menu and the touch toolbar, fall back to
//! this module when nothing is selected; the right-click menu enables Copy,
//! and Cut while the area is editable, without a selection while this is on.
//! A browser's Paste button reads the system clipboard asynchronously and
//! delivers it as `Ctrl+V` (`widget/app/touch.rs`), keeping the page's
//! clipboard, and so the marker, when the text read is the same.

use super::text_edit::replace_recorded;
use super::undo_group::EditKind;
use super::*;

impl TextArea {
    /// Make Copy, Cut and Paste with nothing selected work on the caret's
    /// whole line (`true`), or copy and cut nothing and paste at the caret
    /// (`false`, the default). See `line_clipboard.rs`.
    pub fn with_line_clipboard_when_empty(mut self, line_clipboard: bool) -> Self {
        self.line_clipboard_when_empty = line_clipboard;
        self
    }

    /// Whether Copy, Cut and Paste with nothing selected work on the caret's
    /// whole line.
    pub fn line_clipboard_when_empty(&self) -> bool {
        self.line_clipboard_when_empty
    }

    /// What Copy and Cut put on the clipboard with nothing selected: the
    /// caret's logical line with its line ending, or `"\n"` added when it is
    /// the last line and has none. Read from the committed text, so a
    /// composition an input method is showing is never part of it (a
    /// selection copy never takes it either: the caret is collapsed while one
    /// shows).
    pub(super) fn caret_line_for_copy(&self) -> String {
        let (text, caret) = self.committed_text_and_caret();
        let mut line = text[line_range(&text, caret)].to_string();
        if !line.ends_with('\n') {
            line.push('\n');
        }
        line
    }

    /// Cut with nothing selected: the caret's line onto the clipboard (marked
    /// as a line copy) and out of the text, as one undo step. The caller has
    /// checked that the area is editable.
    pub(super) fn cut_caret_line(&mut self) {
        // Every offset is read after this, which cancels any composition
        // (taking its preedit out of the buffer), as the edit funnels do.
        self.begin_undoable_edit_at_caret();
        if self.selection().is_some_and(|(lo, hi)| lo != hi) {
            // The composition had displaced a selection and put it back:
            // that is what there is to cut.
            self.clipboard_cut();
            return;
        }
        let line = self.caret_line_for_copy();
        crate::clipboard::set_line_text(&line);
        let (cut, column, caret_line_start) = {
            let st = self.edit.borrow();
            let text = st.text.as_str();
            let range = line_range(text, st.cursor);
            let cursor = st.cursor.clamp(range.start, range.end);
            let column = text[range.start..cursor].chars().count();
            if text[range.clone()].ends_with('\n') || range.start == 0 {
                // The next line (or nothing) moves up into the cut line's place.
                (range.clone(), column, range.start)
            } else {
                // The last line, without an ending: its line ending before it
                // goes too, and the caret lands on the line above.
                let ending = if text[..range.start].ends_with("\r\n") {
                    2
                } else {
                    1
                };
                let above = text[..range.start - ending]
                    .rfind('\n')
                    .map_or(0, |nl| nl + 1);
                (range.start - ending..range.end, column, above)
            }
        };
        if cut.is_empty() {
            return;
        }
        let mut st = self.edit.borrow_mut();
        let edit = replace_recorded(&mut st.text, cut, "");
        let caret = column_in_line(&st.text, caret_line_start, column);
        set_caret(&mut st, caret);
        st.note_text_change();
        drop(st);
        self.record_edits_as(EditKind::Other, vec![edit]);
        self.mark_dirty();
        self.notify_change();
    }

    /// Paste `text` as a whole line above the caret's line when the line
    /// clipboard is on, nothing is selected and `text` is the clipboard's
    /// line copy; `false` (nothing done) when the paste is an ordinary one.
    /// The caller has checked that the area is editable.
    pub(super) fn paste_as_line(&mut self, text: &str) -> bool {
        if !self.line_clipboard_when_empty || !crate::clipboard::is_line_copy(text) {
            return false;
        }
        // A composition is not text yet: cancel it (putting back any
        // selection it displaced) before reading the caret or the selection,
        // as the ordinary paste the caller falls back to would.
        self.end_composition(true);
        self.settle_caret();
        if self.selection().is_some_and(|(lo, hi)| lo != hi) {
            return false;
        }
        let (normalized, _) = normalize_line_endings(text, 0);
        let (line_start, cursor) = {
            let st = self.edit.borrow();
            (line_range(&st.text, st.cursor).start, st.cursor)
        };
        // The text filter judges the line as it would an insertion at the
        // line's start; a line it would refuse or cut short pastes as usual.
        set_caret(&mut self.edit.borrow_mut(), line_start);
        let accepted = self.text_filter_cut(&normalized) == Some(normalized.as_str());
        set_caret(&mut self.edit.borrow_mut(), cursor);
        if !accepted {
            return false;
        }
        self.begin_undoable_edit_at_caret();
        let mut st = self.edit.borrow_mut();
        let edit = replace_recorded(&mut st.text, line_start..line_start, &normalized);
        set_caret(&mut st, cursor + normalized.len());
        st.note_text_change();
        drop(st);
        self.record_edits_as(EditKind::Other, vec![edit]);
        self.mark_dirty();
        self.notify_change();
        true
    }
}

/// The logical line holding byte `caret` of `text` as a byte range: from its
/// start to past its line ending (or to the end of the text on the last line).
fn line_range(text: &str, caret: usize) -> std::ops::Range<usize> {
    let caret = crate::widgets::text_field_core::floor_char_boundary(text, caret);
    let start = text[..caret].rfind('\n').map_or(0, |nl| nl + 1);
    let end = text[caret..]
        .find('\n')
        .map_or(text.len(), |nl| caret + nl + 1);
    start..end
}

/// Put a plain caret (nothing selected) at `at`.
fn set_caret(st: &mut TextEditState, at: usize) {
    st.cursor = at;
    st.anchor = at;
}

/// The byte offset `column` characters into the line starting at `start`,
/// clamped to the line's end (before its `"\n"` or `"\r\n"`).
fn column_in_line(text: &str, start: usize, column: usize) -> usize {
    let line = &text[start..];
    let line = &line[..line.find('\n').unwrap_or(line.len())];
    let line = line.strip_suffix('\r').unwrap_or(line);
    start
        + line
            .char_indices()
            .nth(column)
            .map_or(line.len(), |(i, _)| i)
}
