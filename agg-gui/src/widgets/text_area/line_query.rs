//! Line queries on a [`TextAreaHistory`]: how many source lines the buffer
//! has, and the caret's line and column, for a status bar or a line-number
//! gutter that paints every frame beside the area.
//!
//! Counting the newlines of the buffer, or those before the caret, costs the
//! size of the file, tens of milliseconds a frame at 100 MB. The area already
//! keeps the start of every source line, in the line index its word wrap
//! diffs each edit against (`wrap_cache.rs`, [`LineIndex`]). Each re-wrap
//! hands the history a weak reference to that index, and the index records
//! the [`TextEditState::epoch`] of the text it holds, so a query whose buffer
//! is at that epoch is a binary search over the line starts. Otherwise (no
//! area has wrapped the buffer, or it was written from outside since its
//! last layout) the query counts newlines. Either way the answer is kept
//! for the epoch and caret it was given at, so an idle frame asks nothing of
//! the text, and an edit or a caret move costs a binary search and the
//! characters between the caret and the start of its line.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use super::highlight_cache::LineIndex;
use super::TextAreaHistory;
use crate::widgets::text_field_core::TextEditState;

/// `(epoch, caret, (line, column))`: the last caret answer and what it was
/// given.
type CaretMemo = (u64, usize, (usize, usize));

/// The line index a history's queries read, and their last answers; kept in
/// the history handle (`history.rs`).
#[derive(Default)]
pub(super) struct LineQueries {
    /// The line index of the area last wrapped on the handle.
    index: RefCell<Weak<RefCell<LineIndex>>>,
    /// `(epoch, line count)` of the last [`TextAreaHistory::line_count`].
    count: Cell<Option<(u64, usize)>>,
    /// `(epoch, caret, (line, column))` of the last
    /// [`TextAreaHistory::caret_line_col`].
    caret: Cell<Option<CaretMemo>>,
}

#[cfg(test)]
thread_local! {
    /// Queries answered by scanning the text (tests: an area's queries must
    /// read its line index).
    static SCANS: Cell<u64> = const { Cell::new(0) };
}

/// Line queries this thread answered by scanning the text (tests only).
#[cfg(test)]
pub(super) fn scan_count() -> u64 {
    SCANS.with(Cell::get)
}

fn note_scan() {
    #[cfg(test)]
    SCANS.with(|c| c.set(c.get() + 1));
}

impl LineQueries {
    /// Read the line index `index` from now on (an area calls it as it
    /// re-wraps the handle's buffer).
    pub(super) fn follow(&self, index: Weak<RefCell<LineIndex>>) {
        *self.index.borrow_mut() = index;
    }

    /// The followed index, if it holds the text of `st` (by epoch).
    fn current(&self, st: &TextEditState) -> Option<Rc<RefCell<LineIndex>>> {
        let index = self.index.borrow().upgrade()?;
        let current = index.borrow().epoch() == Some(st.epoch);
        current.then_some(index)
    }

    fn line_count(&self, st: &TextEditState) -> usize {
        if let Some((epoch, n)) = self.count.get() {
            if epoch == st.epoch {
                return n;
            }
        }
        let n = match self.current(st) {
            Some(index) => index.borrow().starts().len(),
            None => {
                note_scan();
                st.text.bytes().filter(|&b| b == b'\n').count() + 1
            }
        };
        self.count.set(Some((st.epoch, n)));
        n
    }

    fn caret_line_col(&self, st: &TextEditState) -> (usize, usize) {
        if let Some((epoch, cursor, answer)) = self.caret.get() {
            if epoch == st.epoch && cursor == st.cursor {
                return answer;
            }
        }
        let mut at = st.cursor.min(st.text.len());
        while !st.text.is_char_boundary(at) {
            at -= 1;
        }
        let (line, start) = match self.current(st) {
            Some(index) => {
                let index = index.borrow();
                let line = index.line_of(at);
                (line, index.starts().get(line).copied().unwrap_or(0))
            }
            None => {
                note_scan();
                let before = &st.text.as_bytes()[..at];
                let line = before.iter().filter(|&&b| b == b'\n').count();
                let start = before
                    .iter()
                    .rposition(|&b| b == b'\n')
                    .map_or(0, |p| p + 1);
                (line, start)
            }
        };
        let answer = (line, st.text[start.min(at)..at].chars().count());
        self.caret.set(Some((st.epoch, st.cursor, answer)));
        answer
    }
}

impl TextAreaHistory {
    /// How many source lines the buffer has: one more than its newlines, so
    /// an empty buffer has one. Read from the line index of the area on this
    /// handle when it is current, and kept until the text changes (see the
    /// module header of `line_query.rs`), so calling it every frame is cheap.
    pub fn line_count(&self) -> usize {
        let inner = self.inner();
        let st = inner.edit.borrow();
        inner.lines.line_count(&st)
    }

    /// The caret's source line and column, both counted from 0; the column
    /// counts `char`s from the start of the line, not bytes. A caret inside a
    /// character counts as at its start. As cheap to call every frame as
    /// [`line_count`](Self::line_count).
    pub fn caret_line_col(&self) -> (usize, usize) {
        let inner = self.inner();
        let st = inner.edit.borrow();
        inner.lines.caret_line_col(&st)
    }
}
