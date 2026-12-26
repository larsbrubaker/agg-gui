//! Reading a [`TextArea`](super::TextArea)'s wrapped rows: [`Rows`], a view
//! of the line index's rows (`line_index.rs`, `line_tree.rs`) over the
//! buffer, and [`RowRef`], one row of it.
//!
//! The rows are not stored as text: each is a byte range of its source line
//! (`line_tree.rs`), and a [`RowRef`] slices the buffer for its text when it
//! is read. So the rows cost a few bytes per wrapped line, not a copy of the
//! file, and an edit moves no row outside the lines it touched. A [`Rows`]
//! holds the index and the buffer borrowed for as long as it lives, so it is
//! taken for one query or one paint and dropped before the buffer is written
//! (`TextArea::rows`).
//!
//! A row's text is its bytes with trailing whitespace trimmed, as the wrap
//! makes it (`wrap.rs`); `start..end` is its untrimmed range. A row is read
//! against the text it was wrapped from: a row the text has moved past since
//! the last layout (a write from outside, before the next re-wrap) reads as
//! empty where its range no longer fits the text, rather than panicking.
//!
//! A line not wrapped yet (`lazy_wrap.rs`) reads as the rows it is estimated
//! to make, each an even share of its bytes ([`estimated_row`]) pulled back to
//! a character boundary. The area wraps the lines in and around the view and
//! the caret's before it paints or measures them, so those rows are what a
//! row query far from both meets, not what is drawn.

use std::cell::Ref;

use super::line_index::LineIndex;
use super::line_tree::{estimated_row, LineEntry, Located};
use super::row_pens::PensSlot;

/// One wrapped row, read through [`Rows`]: its bytes, its text, and where
/// it sits in its source line.
#[derive(Clone, Copy, Debug)]
pub(super) struct RowRef<'a> {
    /// The row's index among all rows.
    pub(super) index: usize,
    /// Inclusive byte offset into the text where the row starts.
    pub(super) start: usize,
    /// Exclusive byte offset where the row ends (before a `'\n'`, and before
    /// the whitespace a soft wrap broke at).
    pub(super) end: usize,
    /// The row's text: `text[start..end]` with trailing whitespace trimmed.
    pub(super) text: &'a str,
    /// The row's pen checkpoints (`row_pens.rs`): a slot for every row kept
    /// apart from its line (wrapped and long lines), `None` for a line that
    /// is one short row.
    pub(super) pens: Option<&'a PensSlot>,
}

/// The rows of an area, borrowed with the text they slice (see the module
/// header).
pub(super) struct Rows<'a> {
    index: Ref<'a, LineIndex>,
    text: Ref<'a, str>,
}

impl<'a> Rows<'a> {
    pub(super) fn new(index: Ref<'a, LineIndex>, text: Ref<'a, str>) -> Self {
        Self { index, text }
    }

    /// The text the rows slice.
    pub(super) fn text(&self) -> &str {
        &self.text
    }

    /// How many rows there are (`0` before the first wrap).
    pub(super) fn len(&self) -> usize {
        self.index.row_count()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Row `k` of the line at `at`.
    fn row_of<'s>(&'s self, at: Located, entry: &'s LineEntry, k: usize) -> RowRef<'s> {
        let has_newline = at.line + 1 < self.index.line_count();
        let len = entry.len().saturating_sub(usize::from(has_newline));
        let plain = (0, len, None);
        let (start, end, pens) = match entry.rows.as_deref().and_then(|rows| rows.0.get(k)) {
            Some(row) => (row.start, row.end, Some(&row.pens)),
            None if entry.is_estimated() => {
                let (a, b) = estimated_row(len, entry.row_count(), k);
                (
                    self.floor_char(at.start + a) - at.start,
                    self.floor_char(at.start + b) - at.start,
                    None,
                )
            }
            None => plain,
        };
        let (start, end) = (at.start + start, at.start + end);
        RowRef {
            index: at.first_row + k,
            start,
            end,
            text: self.text.get(start..end).map_or("", str::trim_end),
            pens,
        }
    }

    /// `b`, or the character boundary before it (`b` past the text: as is).
    fn floor_char(&self, mut b: usize) -> usize {
        while b > 0 && b < self.text.len() && !self.text.is_char_boundary(b) {
            b -= 1;
        }
        b
    }

    /// Row `i`, if there is one.
    pub(super) fn get(&self, i: usize) -> Option<RowRef<'_>> {
        let tree = self.index.tree();
        let at = tree.locate(super::line_tree::ROWS, i)?;
        let entry = tree.entry(at);
        Some(self.row_of(at, entry, i - at.first_row))
    }

    /// The rows from `i` on, in order.
    pub(super) fn iter_from(&self, i: usize) -> impl Iterator<Item = RowRef<'_>> + '_ {
        let tree = self.index.tree();
        let start = tree.locate(super::line_tree::ROWS, i);
        let skip = start.map_or(0, |at| i - at.first_row);
        start
            .into_iter()
            .flat_map(move |at| tree.iter_from(at))
            .enumerate()
            .flat_map(move |(n, (at, entry))| {
                let from = if n == 0 { skip } else { 0 };
                (from..entry.row_count()).map(move |k| self.row_of(at, entry, k))
            })
    }

    /// The rows `range`, in order.
    pub(super) fn range(
        &self,
        range: std::ops::Range<usize>,
    ) -> impl Iterator<Item = RowRef<'_>> + '_ {
        self.iter_from(range.start).take(range.len())
    }

    /// The first row `keep` is false for, where `keep` (given a row's start
    /// and end) holds for a prefix of all rows and decides at the line
    /// holding byte `b`: it holds for every row of the lines before and
    /// fails for every row of the lines after. A binary search of that
    /// line's rows.
    fn partition_in_line(&self, b: usize, keep: impl Fn(usize, usize) -> bool) -> usize {
        let line = self.index.line_of(b);
        let Some(at) = self.index.locate_line(line) else {
            return self.len();
        };
        let entry = self.index.tree().entry(at);
        let k = match entry.rows.as_deref() {
            Some(rows) if !entry.is_estimated() => rows
                .0
                .partition_point(|r| keep(at.start + r.start, at.start + r.end)),
            _ => {
                // One plain row, or the estimated rows of a line not
                // wrapped yet: a binary search of the rows as read.
                let (mut lo, mut hi) = (0, entry.row_count());
                while lo < hi {
                    let mid = lo + (hi - lo) / 2;
                    let row = self.row_of(at, entry, mid);
                    if keep(row.start, row.end) {
                        lo = mid + 1;
                    } else {
                        hi = mid;
                    }
                }
                lo
            }
        };
        at.first_row + k
    }

    /// The first row whose end is at or past `b` (rows ordered by end, a
    /// binary search's `partition_point(|r| r.end < b)`).
    pub(super) fn first_ending_at_or_after(&self, b: usize) -> usize {
        self.partition_in_line(b, |_, end| end < b)
    }

    /// The first row whose start is at or past `b` (`partition_point(|r|
    /// r.start < b)`).
    pub(super) fn first_starting_at_or_after(&self, b: usize) -> usize {
        self.partition_in_line(b, |start, _| start < b)
    }

    /// The first row that starts past `b` (`partition_point(|r| r.start <=
    /// b)`).
    pub(super) fn first_starting_after(&self, b: usize) -> usize {
        self.partition_in_line(b, |start, _| start <= b)
    }

    /// Whether `row` ends its source line at a `'\n'` (vs. a soft wrap or
    /// the end of the text): the last row of a line that is not the last
    /// (tests' snapshots of the rows).
    #[cfg(test)]
    pub(super) fn ends_line_at_newline(&self, row: &RowRef<'_>) -> bool {
        let line = self.index.line_of_row(row.index);
        line + 1 < self.index.line_count()
            && self.index.first_row_of_line(line + 1) == row.index + 1
    }

    /// The row the caret at byte `b` is drawn on: the first row with
    /// `start <= b <= end` (a position at a soft wrap is the end of the row
    /// before it), else, in the spaces a wrap hides, the row they follow.
    /// Rows are in text order with starts and ends that never decrease, so it
    /// is the first row whose end reaches `b`, or the one before when that
    /// starts past `b`. Past the end of the text it is the last row.
    pub(super) fn row_for_byte(&self, b: usize) -> usize {
        let i = self.first_ending_at_or_after(b);
        match self.get(i) {
            Some(r) if r.start <= b => i,
            _ => i.saturating_sub(1),
        }
    }
}

impl super::TextArea {
    /// The area's rows over its buffer, for one query or one paint (see the
    /// module header): drop it before writing the buffer.
    pub(super) fn rows(&self) -> Rows<'_> {
        let text = Ref::map(self.edit.borrow(), |st| st.text.as_str());
        Rows::new(self.wrap_cache.index(), text)
    }

    /// How many rows the text wrapped into at the last layout (`0` before
    /// the first).
    pub(super) fn row_count(&self) -> usize {
        self.wrap_cache.index().row_count()
    }

    /// The rows as owned values (tests: the rows to compare and index).
    #[cfg(test)]
    pub(super) fn cached_lines(&self) -> Vec<super::wrap::WrappedLine> {
        let rows = self.rows();
        rows.iter_from(0)
            .map(|r| super::wrap::WrappedLine {
                start: r.start,
                end: r.end,
                text: r.text.to_string(),
                hard_break: rows.ends_line_at_newline(&r),
                pens: Default::default(),
            })
            .collect()
    }
}
