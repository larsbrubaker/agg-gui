//! Undo / redo for [`TextArea`], ported from agg-sharp's
//! `TextEditUndoHistory` (Gui/TextWidgets/TextEditUndoHistory.cs) and the
//! undo half of `InternalTextEditWidget` (`Undo`, `Redo`, `ClearUndoHistory`,
//! `SetTextAsUndoBaseline`, the `Text` setter) plus its line-end
//! normalisation (`TextLineEndings`).
//!
//! As in C#, every step pairs the state the previous step (or the last undo,
//! redo or reset) left with the state after it, so each step undoes to
//! exactly where the one before it left off. A caret moved without editing
//! is not restored by undo. Unlike C# (whose `MergeTypingDuringUndo` never
//! merged anything), a run of typing or of Backspaces is one step, up to a
//! word boundary, a caret move, a pause or any other edit, as in VS Code:
//! the rules are in `undo_group.rs`.
//!
//! The edit funnels in `edit_ops.rs` call [`TextArea::begin_undoable_edit`]
//! before and [`TextArea::record_edits_as`] (handing over the edits they
//! made, and naming the edit's kind for coalescing) after they change the
//! text, so a step holds only the bytes it changed (`undo_stack.rs`). A change
//! made through the shared [`TextEditState`] handle by someone else (another
//! view writing back, a replace, a reload the app does not clear), detected by
//! its content epoch, becomes a step of its own when the area next edits,
//! undoes or redoes: undo takes it back as one, and a redo can no longer
//! overwrite it. Text the program sets as a baseline (`set_text`,
//! `set_text_as_undo_baseline`, `with_text`, `clear_undo_history` and
//! `TextAreaHistory::clear`) is not a step: it is where the next one starts.
//! An input-method composition shown in the buffer (`ime.rs`) is neither:
//! every edit funnel, undo and redo cancels it first (putting back the
//! selection it displaced), so a preedit never enters the history, and one
//! whose range a write from outside made stale is dropped without touching
//! the text. A write that does not bump the epoch is not seen at all.
//!
//! The steps live in a [`TextAreaHistory`](super::TextAreaHistory) handle
//! (`history.rs`, the stacks in `undo_stack.rs`): each area owns one unless
//! it is built on a shared one, which keeps the steps when the app rebuilds
//! the area.
//!
//! A text area holds only `'\n'` line ends: loading, setting and pasting text
//! turn `"\r\n"` and a lone `'\r'` into `'\n'`, so a click at a visual
//! position maps to the same index the user sees.

use super::caret_api::byte_of_char;
use super::text_edit::Edit;
use super::undo_group::EditKind;
use super::*;

/// The capacity a text area's buffer of `len` bytes is given
/// ([`text_buffer_capacity`](crate::widgets::text_field_core::text_buffer_capacity),
/// beside the buffer's type so an app can size a buffer it fills itself).
pub(super) use crate::widgets::text_field_core::text_buffer_capacity as buffer_capacity;

/// Give `text` the room a text area's buffer keeps for edits (an eighth of
/// its length, at most 16 MB), when it has less: for a buffer an app builds
/// itself and hands to a [`TextEditState`](crate::widgets::text_field_core::TextEditState),
/// so its first insert does not double it. Text set through the area
/// (`with_text`, `set_text`, `set_text_as_undo_baseline`) gets it already.
pub fn reserve_text_headroom(text: &mut String) {
    let want = buffer_capacity(text.len());
    if text.capacity() < want {
        text.reserve_exact(want - text.len());
    }
}

/// A copy of `text` as a buffer with the room [`reserve_text_headroom`]
/// gives, made in one copy: for an app that keeps the text it was given (a
/// document's saved copy) and hands the area a buffer of its own.
pub fn text_with_headroom(text: &str) -> String {
    let mut out = String::with_capacity(buffer_capacity(text.len()));
    out.push_str(text);
    out
}

/// `text` as a buffer: line ends normalised (see [`normalize_line_endings`]),
/// with the room [`buffer_capacity`] gives. Text without a `'\r'` is kept
/// as it is, not copied.
pub(super) fn normalize_owned(text: String) -> String {
    if !text.as_bytes().contains(&b'\r') {
        let mut text = text;
        reserve_text_headroom(&mut text);
        return text;
    }
    normalize_with_capacity(&text, 0, buffer_capacity(text.len())).0
}

/// C#'s `TextLineEndings.Normalize(text, charIndex, out normalizedCharIndex)`:
/// `"\r\n"` and a lone `'\r'` become `'\n'`, and `char_index` (a character
/// index into `text`) moves to the same character in the result.
pub fn normalize_line_endings(text: &str, char_index: usize) -> (String, usize) {
    normalize_with_capacity(text, char_index, text.len())
}

/// [`normalize_line_endings`] into a string of `capacity` bytes. Text
/// without a `'\r'` is copied whole rather than a character at a time.
pub(super) fn normalize_with_capacity(
    text: &str,
    char_index: usize,
    capacity: usize,
) -> (String, usize) {
    if !text.as_bytes().contains(&b'\r') {
        let mut out = String::with_capacity(capacity.max(text.len()));
        out.push_str(text);
        let index = if char_index == 0 {
            0
        } else {
            text.chars().take(char_index).count()
        };
        return (out, index);
    }
    let mut out = String::with_capacity(capacity.max(text.len()));
    let mut normalized_index = 0usize;
    let mut chars = text.chars().enumerate().peekable();
    while let Some((i, c)) = chars.next() {
        if c == '\r' {
            out.push('\n');
            if chars.peek().map(|&(_, n)| n) == Some('\n') {
                chars.next();
            }
        } else {
            out.push(c);
        }
        if i < char_index {
            normalized_index += 1;
        }
    }
    (out, normalized_index)
}

impl TextArea {
    /// Bring the history up to the buffer before an edit: a change made
    /// through the shared state by someone else becomes a step of its own.
    /// Called by every edit funnel (and undo and redo) before it changes the
    /// text. A composition shown in the buffer is cancelled first, so the
    /// preedit is never part of a step and its range is never left stale. Then
    /// the caret and anchor are put where an edit can cut the text.
    pub(super) fn begin_undoable_edit(&mut self) {
        self.end_composition(true);
        self.settle_caret();
        let st = self.edit.borrow();
        let mut history = self.history.inner_mut();
        history.undo.catch_up(&st);
        history.undo.break_group_if_caret_moved(&st);
    }

    /// [`begin_undoable_edit`](Self::begin_undoable_edit), then make the
    /// caret and selection as they are now the ones undoing the next step
    /// puts back, for an edit away from the caret (the line clipboard's cut
    /// and line paste, `line_clipboard.rs`) where the caret the last step left
    /// would be the wrong place to return to.
    pub(super) fn begin_undoable_edit_at_caret(&mut self) {
        self.begin_undoable_edit();
        let st = self.edit.borrow();
        self.history.inner_mut().undo.take_caret(&st);
    }

    /// Make the edit just applied one undo step of its own (C#'s
    /// `RecordEdit`). An edit that left the text as it was (a backspace at
    /// the start) adds no step. The history finds what changed by comparing
    /// the text with where the last step left it, which reads the whole
    /// text: for edits nobody described (a key chord's intercept); the
    /// funnels say what they did with [`record_edits_as`](Self::record_edits_as).
    pub(super) fn record_edit(&mut self) {
        let st = self.edit.borrow();
        self.history.inner_mut().undo.record(&st, EditKind::Other);
    }

    /// Record `edits`, just applied in order to the text, as an edit of
    /// `kind`: it extends the newest step when it continues that step's run
    /// (`undo_group.rs`), otherwise it is a new step. Edits that changed
    /// nothing add no step.
    pub(super) fn record_edits_as(&mut self, kind: EditKind, edits: Vec<Edit>) {
        let st = self.edit.borrow();
        self.history.inner_mut().undo.record_edits(&st, kind, edits);
    }

    /// End the run of typing or deleting the newest step belongs to, so the
    /// next edit is a step of its own. The caret and selection moves call it
    /// (`edit_ops.rs`), so moving away and back still ends the run.
    pub(super) fn break_undo_group(&self) {
        self.history.inner_mut().undo.break_group();
    }

    /// Undo the last edit (Cmd/Ctrl+Z). Nothing happens when there is none,
    /// or while the area is read-only (`read_only.rs`).
    pub fn undo(&mut self) {
        if self.read_only {
            return;
        }
        self.begin_undoable_edit();
        let moved = {
            let mut st = self.edit.borrow_mut();
            self.history.inner_mut().undo.undo(&mut st)
        };
        if moved {
            self.after_history_move();
        }
    }

    /// Redo the last undone edit (Cmd/Ctrl+Shift+Z, Ctrl+Y). Nothing happens
    /// when there is none, or while the area is read-only; a new edit (or an
    /// outside change) after an undo forgets what was undone.
    pub fn redo(&mut self) {
        if self.read_only {
            return;
        }
        self.begin_undoable_edit();
        let moved = {
            let mut st = self.edit.borrow_mut();
            self.history.inner_mut().undo.redo(&mut st)
        };
        if moved {
            self.after_history_move();
        }
    }

    /// Whether [`undo`](Self::undo) has a step to take back (never while
    /// read-only). A composition shown in the buffer does not count: the
    /// committed text is what is compared with the last step.
    pub fn can_undo(&self) -> bool {
        if self.read_only {
            return false;
        }
        match self.live_committed_text() {
            Some(committed) => {
                let history = self.history.inner();
                history.undo.step_count() > 0 || history.undo.differs_from_baseline(&committed)
            }
            None => self.history.can_undo(),
        }
    }

    /// Whether [`redo`](Self::redo) has a step to reapply (never while
    /// read-only).
    pub fn can_redo(&self) -> bool {
        if self.read_only {
            return false;
        }
        match self.live_committed_text() {
            Some(committed) => {
                let history = self.history.inner();
                history.undo.redo_step_count() > 0
                    && !history.undo.differs_from_baseline(&committed)
            }
            None => self.history.can_redo(),
        }
    }

    /// The text without the composition, while one whose range still
    /// describes the buffer is shown.
    fn live_committed_text(&self) -> Option<String> {
        let epoch = self.edit.borrow().epoch;
        self.composition
            .as_ref()
            .filter(|c| c.epoch == epoch)
            .map(|_| self.committed_text())
    }

    /// Forget every step; the current text becomes where undo stops (C#'s
    /// `ClearUndoHistory`). Clears a shared [`TextAreaHistory`](super::TextAreaHistory)
    /// for every area on it.
    pub fn clear_undo_history(&mut self) {
        self.history.clear();
    }

    /// Load `text` as the start of the undo history, with the caret (and an
    /// empty selection) at character `char_index` (C#'s
    /// `SetTextAsUndoBaseline`): loading a document is not an undo step.
    /// Line ends are normalised to `'\n'`, the caret following its
    /// character. Fires [`on_change`](Self::on_change) as C#'s
    /// `OnTextChanged` does. Closes an open suggestion list: its span was
    /// the old text's.
    pub fn set_text_as_undo_baseline(&mut self, text: &str, char_index: usize) {
        self.suggest_close();
        let (text, index) = normalize_with_capacity(text, char_index, buffer_capacity(text.len()));
        {
            let mut st = self.edit.borrow_mut();
            let byte = byte_of_char(&text, index);
            st.text = text;
            st.cursor = byte;
            st.anchor = byte;
            st.note_text_change();
        }
        self.mark_dirty();
        self.notify_change();
        self.clear_undo_history();
        crate::animation::request_draw();
    }

    /// Replace the text programmatically (C#'s `Text` setter): line ends are
    /// normalised, and new text puts the caret at its start with nothing
    /// selected. It is not an undo step, but the next edit's undo returns to
    /// it. Setting the text the area already holds changes nothing; new text
    /// closes an open suggestion list, whose span was the old text's.
    pub fn set_text(&mut self, text: &str) {
        let (text, _) = normalize_with_capacity(text, 0, buffer_capacity(text.len()));
        if self.edit.borrow().text == text {
            return;
        }
        self.suggest_close();
        {
            let mut st = self.edit.borrow_mut();
            st.text = text;
            st.cursor = 0;
            st.anchor = 0;
            st.note_text_change();
        }
        self.accept_current_text();
        self.mark_dirty();
        self.notify_change();
        crate::animation::request_draw();
    }

    /// Make the buffer as it is now where the next step starts.
    fn accept_current_text(&mut self) {
        let st = self.edit.borrow();
        self.history.inner_mut().undo.accept(&st);
    }

    /// Re-wrap, notify and re-show the caret after an undo or redo moved the
    /// text (the history already starts the next step there).
    fn after_history_move(&mut self) {
        self.mark_dirty();
        self.notify_change();
        self.ensure_cursor_visible();
        crate::animation::request_draw();
    }
}
