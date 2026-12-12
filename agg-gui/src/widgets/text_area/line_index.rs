//! [`LineIndex`]: where every source line of a [`TextArea`](super::TextArea)'s
//! text starts and which rows it wraps into, without a copy of the text.
//!
//! The lines and rows live in a [`LineTree`] (`line_tree.rs`): line lengths
//! and line-relative rows in chunks under a Fenwick tree, so the line holding
//! a byte or a row, and where a line starts in bytes and rows, are found in
//! logarithmic time, and an edit rewrites only the lines it touched. The word
//! wrap (`wrap_cache.rs`) owns the index and moves it along each edit by the
//! bytes the edit changed ([`LineIndex::apply_span`]), which the undo
//! history's edit journal reports (`edit_journal.rs`); a change the journal
//! cannot account for rebuilds the index from the text
//! ([`LineIndex::reset_with`]). The index is shared (`Rc<RefCell<_>>`) with
//! the history handle's line queries (`line_query.rs`) and the scroll watch's
//! row queries (`scroll.rs`), which trust it at the epoch it records; the
//! stateful highlighter (`highlight_cache.rs`) reads its lines and is handed
//! each edit's [`LineSplice`]; the area reads its rows through `rows.rs`.

use super::line_tree::{LineEntry, LineRows, LineTree, Located, BYTES, LINES, ROWS};

/// Where an edit landed, in source lines: lines `first..old_end` of the old
/// text became lines `first..new_end` of the new text; the lines after them
/// are unchanged text, shifted by `new_end - old_end`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LineSplice {
    pub(crate) first: usize,
    pub(crate) old_end: usize,
    pub(crate) new_end: usize,
}

/// The source lines and rows of a text; see the module header.
#[derive(Default)]
pub(crate) struct LineIndex {
    tree: LineTree,
    /// The [`TextEditState::epoch`](crate::widgets::text_field_core::TextEditState::epoch)
    /// of the text, when its keeper says so (`wrap_cache.rs`); `None` after
    /// any change until it does. A reader that holds only the edit state (the
    /// line queries of `line_query.rs`) trusts the index at that epoch alone.
    epoch: Option<u64>,
}

/// The lines of `piece`, text that starts at byte `lo` of the text and runs
/// to a line break or (`at_end`) to the text's end, as entries wrapped by
/// `wrap`, in order. Text that ends the whole text ends with its last line,
/// empty after a final `'\n'`.
fn lines_of<'a, 'w: 'a>(
    piece: &'a str,
    lo: usize,
    at_end: bool,
    wrap: &'a mut WrapLine<'w>,
) -> impl Iterator<Item = LineEntry> + use<'a, 'w> {
    let mut start = lo;
    let tail = at_end && (piece.is_empty() || piece.ends_with('\n'));
    piece
        .split_inclusive('\n')
        .map(Some)
        .chain(tail.then_some(None))
        .map(move |line| {
            let line = line.unwrap_or("");
            let hard_break = line.ends_with('\n');
            let para = &line[..line.len() - usize::from(hard_break)];
            let entry = LineEntry::new(line.len(), wrap(start, para, hard_break));
            start += line.len();
            entry
        })
}

impl LineIndex {
    /// Whether the index holds a text (it holds none until first built).
    pub(crate) fn is_built(&self) -> bool {
        self.tree.total(LINES) > 0
    }

    /// How many source lines the text has (`0` before it is built).
    pub(crate) fn line_count(&self) -> usize {
        self.tree.total(LINES)
    }

    /// Bytes of the indexed text.
    pub(crate) fn text_len(&self) -> usize {
        self.tree.total(BYTES)
    }

    /// How many rows the lines wrap into.
    pub(crate) fn row_count(&self) -> usize {
        self.tree.total(ROWS)
    }

    /// The lines and rows, for the row reader (`rows.rs`) and the wrap.
    pub(super) fn tree(&self) -> &LineTree {
        &self.tree
    }

    /// Where line `i` starts (the text's length past the last line).
    pub(crate) fn line_start(&self, i: usize) -> usize {
        self.tree.line(i).map_or(self.text_len(), |at| at.start)
    }

    /// Byte range `[start, end)` of source line `i`, without its `'\n'`.
    #[cfg(test)]
    pub(crate) fn line_range(&self, i: usize) -> (usize, usize) {
        match self.tree.line(i) {
            Some(at) => {
                let len = self.tree.entry(at).len();
                let newline = usize::from(i + 1 < self.line_count());
                (at.start, at.start + len.saturating_sub(newline))
            }
            None => (self.text_len(), self.text_len()),
        }
    }

    /// Source line `i` of `text`, the indexed text.
    #[cfg(test)]
    pub(crate) fn line<'a>(&self, text: &'a str, i: usize) -> &'a str {
        let (start, end) = self.line_range(i);
        text.get(start..end).unwrap_or("")
    }

    /// The source line holding byte `offset` (the last line past the end).
    pub(crate) fn line_of(&self, offset: usize) -> usize {
        match self.tree.locate(BYTES, offset) {
            Some(at) => at.line,
            None => self.line_count().saturating_sub(1),
        }
    }

    /// The first row of source line `line` (the row count past the last).
    pub(crate) fn first_row_of_line(&self, line: usize) -> usize {
        self.tree
            .line(line)
            .map_or(self.row_count(), |at| at.first_row)
    }

    /// The source line row `row` belongs to (the last line past the end).
    pub(crate) fn line_of_row(&self, row: usize) -> usize {
        match self.tree.locate(ROWS, row) {
            Some(at) => at.line,
            None => self.line_count().saturating_sub(1),
        }
    }

    /// The byte ranges `[start, end)` of the source lines from `first` on,
    /// without their `'\n'`s, in order.
    pub(crate) fn line_ranges_from(
        &self,
        first: usize,
    ) -> impl Iterator<Item = (usize, usize)> + '_ {
        let count = self.line_count();
        self.tree
            .line(first)
            .into_iter()
            .flat_map(move |at| self.tree.iter_from(at))
            .map(move |(at, entry)| {
                let newline = usize::from(at.line + 1 < count);
                (at.start, at.start + entry.len().saturating_sub(newline))
            })
    }

    /// The edit-state epoch of the indexed text, if known (see the field).
    pub(crate) fn epoch(&self) -> Option<u64> {
        self.epoch
    }

    /// Record that the indexed text is the edit state's text at `epoch`.
    pub(crate) fn set_epoch(&mut self, epoch: u64) {
        self.epoch = Some(epoch);
    }

    /// Where every source line starts, in order (tests: a whole index to
    /// compare).
    #[cfg(test)]
    pub(crate) fn starts(&self) -> Vec<usize> {
        self.line_ranges_from(0).map(|(start, _)| start).collect()
    }

    /// Index `text` from scratch, one plain row per line.
    #[cfg(test)]
    pub(crate) fn reset(&mut self, text: &str) {
        self.reset_with(text, &mut |_, _, _| None);
    }

    /// Index `text` from scratch, each line's rows from `wrap` (see
    /// [`apply_span`](Self::apply_span)).
    pub(super) fn reset_with(&mut self, text: &str, wrap: &mut WrapLine<'_>) {
        self.epoch = None;
        self.tree = LineTree::build(lines_of(text, 0, true, wrap));
    }

    /// Wrap every line of `text` (the indexed text) again with `wrap`,
    /// keeping the lines.
    pub(super) fn rewrap_all(&mut self, text: &str, wrap: &mut WrapLine<'_>) {
        let count = self.line_count();
        let mut entries = Vec::with_capacity(count);
        if let Some(first) = self.tree.line(0) {
            for (at, entry) in self.tree.iter_from(first) {
                let hard_break = at.line + 1 < count;
                let end = at.start + entry.len().saturating_sub(usize::from(hard_break));
                let para = text.get(at.start..end).unwrap_or("");
                entries.push(LineEntry::new(
                    entry.len(),
                    wrap(at.start, para, hard_break),
                ));
            }
        }
        self.tree = LineTree::build(entries);
    }

    /// Move the index along an edit of its text: old bytes `span.0..span.1`
    /// became bytes `span.0..span.2` of `text`, the new text, and the bytes
    /// around them did not change. The lines the edit touched are replaced by
    /// the new text's lines there, each wrapped by `wrap` (given where the
    /// line starts, its text without the `'\n'`, and whether a `'\n'` ends
    /// it; `None` is one plain row). Returns which lines changed, or `None`
    /// when the span does not describe `text`: the index is then built from
    /// it afresh, each line wrapped by `rebuild` (`wrap` may be made for the
    /// edit alone, such as the word wrap's, which holds the edited line's
    /// old rows, and must not see the lines of a rebuild).
    pub(super) fn apply_span(
        &mut self,
        text: &str,
        span: (usize, usize, usize),
        wrap: &mut WrapLine<'_>,
        rebuild: &mut WrapLine<'_>,
    ) -> Option<LineSplice> {
        let (a, old_end, new_end) = span;
        let old_len = self.text_len();
        let fits = self.is_built()
            && a <= old_end
            && old_end <= old_len
            && a <= new_end
            && (old_len + new_end).checked_sub(old_end) == Some(text.len());
        if !fits {
            self.reset_with(text, rebuild);
            return None;
        }
        self.epoch = None;
        let first = self.line_of(a);
        let last = self.line_of(old_end);
        let lo = self.line_start(first);
        let old_hi = self
            .tree
            .line(last)
            .map_or(old_len, |at| at.start + self.tree.entry(at).len());
        let new_hi = old_hi + new_end - old_end;
        let Some(changed) = text.get(lo..new_hi) else {
            self.reset_with(text, rebuild);
            return None;
        };
        // The touched lines run to the text's end when the last of them is
        // its last line (which a final `'\n'` leaves empty, past the edit).
        let at_end = last + 1 == self.line_count();
        let fits = if at_end {
            new_hi == text.len()
        } else {
            changed.ends_with('\n')
        };
        if !fits {
            // The span does not end the touched lines where they end: it
            // does not describe this text.
            self.reset_with(text, rebuild);
            return None;
        }
        let entries: Vec<LineEntry> = lines_of(changed, lo, at_end, wrap).collect();
        let new_count = entries.len();
        self.tree.replace(first..last + 1, entries);
        Some(LineSplice {
            first,
            old_end: last + 1,
            new_end: first + new_count,
        })
    }

    /// Take the rows out of line `line` (it is about to be re-wrapped from
    /// them, `wrap_resume.rs`).
    pub(super) fn take_rows(&mut self, line: usize) -> Option<Box<LineRows>> {
        self.tree.take_rows(line)
    }

    /// Line `line`, located, for the row reader.
    pub(super) fn locate_line(&self, line: usize) -> Option<Located> {
        self.tree.line(line)
    }

    /// The lines of `lines` not wrapped yet (`lazy_wrap.rs`): each line's
    /// number and byte range without its `'\n'`, in order.
    pub(super) fn estimated_lines(
        &self,
        lines: std::ops::Range<usize>,
    ) -> Vec<(usize, usize, usize)> {
        let count = self.line_count();
        let Some(first) = self.tree.line(lines.start) else {
            return Vec::new();
        };
        self.tree
            .iter_from(first)
            .take(lines.end.saturating_sub(lines.start))
            .filter(|(_, entry)| entry.is_estimated())
            .map(|(at, entry)| {
                let newline = usize::from(at.line + 1 < count);
                (
                    at.line,
                    at.start,
                    at.start + entry.len().saturating_sub(newline),
                )
            })
            .collect()
    }

    /// Put the rows a wrap made into line `line`, which was not wrapped;
    /// returns how many rows it had and has now. The text is unchanged, so
    /// the epoch stands.
    pub(super) fn resolve(
        &mut self,
        line: usize,
        rows: Option<Box<LineRows>>,
    ) -> Option<(usize, usize)> {
        self.tree.resolve(line, rows)
    }
}

/// How a line is wrapped as the index takes it in: given where the line
/// starts, its text without the `'\n'`, and whether a `'\n'` ends it, its
/// rows (`None`: one plain row).
pub(super) type WrapLine<'a> = dyn FnMut(usize, &str, bool) -> Option<Box<LineRows>> + 'a;
