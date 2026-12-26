//! Which part of a text longer than [`ACCESS_TEXT_LIMIT`] a screen reader is
//! told: whole source lines around the caret and the view, or, where a single
//! line is longer than that, a piece of it.
//!
//! What has to be in the part is the caret and the view when both fit, else
//! the one the user is at: the caret while the area has the focus, else the
//! view. A part is picked with that in its middle and then stays, following
//! the edits, until the caret or view come within [`MARGIN`] of its edge or
//! typing makes it too long. So a caret moving line by line hears the same
//! runs again and again, and each new part costs its lines once.

use std::ops::Range;

use super::super::edit_journal::Span;
use super::super::line_index::LineIndex;
use super::super::line_tree::{BYTES, LINES};
use super::super::TextArea;
use crate::access::ACCESS_TEXT_LIMIT;
use crate::widgets::text_field_core::floor_char_boundary;

/// The bytes a new part has at most: less than the limit, so that typing into
/// it does not at once make it too long.
const PICKED: usize = ACCESS_TEXT_LIMIT / 4 * 3;

/// How near its edge the caret or view move the part.
const MARGIN: usize = ACCESS_TEXT_LIMIT / 12;

/// The bytes of the text that are told.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Part {
    pub range: Range<usize>,
    /// It is a piece of one source line.
    pub cut: bool,
}

/// What the part has to hold.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Wanted {
    range: Range<usize>,
    /// The place in it that matters most.
    point: usize,
}

/// The text and its source lines.
#[derive(Clone, Copy)]
pub(super) struct Lines<'a> {
    pub index: &'a LineIndex,
    pub text: &'a str,
}

impl Lines<'_> {
    /// The source line that holds byte `at`: its number and its bytes, the
    /// line break included. The last line for the end of the text.
    pub fn line_at(&self, at: usize) -> (usize, Range<usize>) {
        let tree = self.index.tree();
        let last = || tree.line(self.index.line_count().saturating_sub(1));
        match tree.locate(BYTES, at).or_else(last) {
            Some(found) => {
                let end = found.start + tree.entry(found).len();
                (found.line, found.start..end)
            }
            None => (0, 0..self.text.len()),
        }
    }

    fn line_len(&self, line: usize) -> usize {
        let tree = self.index.tree();
        let found = tree.locate(LINES, line);
        found.map_or(0, |found| tree.entry(found).len())
    }

    fn floor(&self, at: usize) -> usize {
        floor_char_boundary(self.text, at)
    }
}

impl Part {
    /// All of a text short enough.
    pub fn whole(text: &str) -> Self {
        Self {
            range: 0..text.len(),
            cut: false,
        }
    }

    /// The part for what is `wanted`: `old` for as long as it does.
    pub fn choose(old: Option<Self>, wanted: &Wanted, lines: Lines<'_>) -> Self {
        let Some(old) = old.filter(|old| old.holds(&wanted.range, lines.text)) else {
            return Self::pick(wanted, lines);
        };
        let (above, below) = old.is_near(&wanted.range, lines.text);
        if !above && !below {
            return old;
        }
        // Where the next line is too long to have beside this, a new part is
        // no better.
        let new = Self::pick(wanted, lines);
        let (still_above, still_below) = new.is_near(&wanted.range, lines.text);
        if (above && !still_above) || (below && !still_below) {
            new
        } else {
            old
        }
    }

    /// The part after an edit made of its bytes what `span` says; `None` when
    /// that is no part to go on with.
    pub fn follow(self, span: Option<Span>, old_len: usize, lines: Lines<'_>) -> Option<Self> {
        let len = lines.text.len();
        let moved = |at: usize, inside: fn(Span) -> usize| match span {
            Some((start, _, _)) if at <= start => at,
            Some((_, old_end, new_end)) if at >= old_end => at - old_end + new_end,
            Some(span) => inside(span),
            None => at,
        };
        let start = lines.floor(moved(self.range.start, |span| span.0));
        let end = match self.range.end == old_len {
            true => len,
            false => lines.floor(moved(self.range.end, |span| span.2)),
        };
        let first = lines.line_at(start).1;
        if self.cut {
            let is_piece = first.len() > ACCESS_TEXT_LIMIT && start < end && end <= first.end;
            return (is_piece && end - start <= ACCESS_TEXT_LIMIT).then_some(Self {
                range: start..end,
                cut: true,
            });
        }
        let last = lines.line_at(end).1;
        let end = if end == last.start { end } else { last.end };
        let range = first.start..end;
        (range.start < range.end && range.len() <= ACCESS_TEXT_LIMIT)
            .then_some(Self { range, cut: false })
    }

    /// `wanted` is in it. The place after its last byte is another line's,
    /// unless the text ends there.
    fn holds(&self, wanted: &Range<usize>, text: &str) -> bool {
        self.range.start <= wanted.start
            && (wanted.end < self.range.end || self.range.end == text.len())
    }

    /// Whether `wanted` is near its first and its last byte, with more text
    /// beyond.
    fn is_near(&self, wanted: &Range<usize>, text: &str) -> (bool, bool) {
        let (start, end) = (self.range.start, self.range.end);
        (
            start > 0 && wanted.start < start + MARGIN,
            end < text.len() && wanted.end + MARGIN > end,
        )
    }

    fn pick(wanted: &Wanted, lines: Lines<'_>) -> Self {
        let (mut first, start) = lines.line_at(wanted.range.start);
        let (mut last, end) = lines.line_at(wanted.range.end);
        let mut range = start.start..end.end;
        let mut middle = wanted.range.clone();
        if range.len() > PICKED {
            (first, range) = lines.line_at(wanted.point);
            last = first;
            middle = wanted.point..wanted.point;
        }
        if range.len() > ACCESS_TEXT_LIMIT {
            return Self::cut(wanted.point, range, lines);
        }
        // Line by line, on the side that has less so far.
        let count = lines.index.line_count();
        let (mut above, mut below) = (first > 0, last + 1 < count);
        while above || below {
            let has_above = middle.start - range.start;
            let has_below = range.end.saturating_sub(middle.end);
            let up = above && (!below || has_above <= has_below);
            let next = if up { first - 1 } else { last + 1 };
            let len = lines.line_len(next);
            let fits = range.len() + len <= PICKED;
            if up {
                if fits {
                    (first, range.start) = (next, range.start - len);
                }
                above = fits && first > 0;
            } else {
                if fits {
                    (last, range.end) = (next, range.end + len);
                }
                below = fits && last + 1 < count;
            }
        }
        Self { range, cut: false }
    }

    /// A piece of the source line `line` around `point`: whole rows of it when
    /// it is wrapped.
    fn cut(point: usize, line: Range<usize>, lines: Lines<'_>) -> Self {
        let start = point.saturating_sub(PICKED / 2).max(line.start);
        let end = (start + PICKED).min(line.end);
        let start = end.saturating_sub(PICKED).max(line.start);
        let tree = lines.index.tree();
        let rows = tree
            .locate(BYTES, line.start)
            .and_then(|at| tree.entry(at).rows.as_deref());
        let row_start = |at: usize| {
            let rows = &rows?.0;
            let after = rows.partition_point(|row| line.start + row.start <= at);
            let start = line.start + rows.get(after.checked_sub(1)?)?.start;
            (at - start < MARGIN).then_some(start)
        };
        let whole_rows = |at: usize| match at == line.end {
            true => at,
            false => row_start(at).unwrap_or_else(|| lines.floor(at)),
        };
        Self {
            range: whole_rows(start)..whole_rows(end),
            cut: true,
        }
    }
}

impl TextArea {
    /// What a part of the text has to hold now (see the module header).
    pub(super) fn wanted_for_access(&self) -> Wanted {
        let rows = self.rows();
        let last = rows.len().saturating_sub(1);
        let row_at = |y: f64| ((y / self.cached_line_h).floor().max(0.0) as usize).min(last);
        let top = rows.get(row_at(self.vbar.offset));
        let bottom = rows.get(row_at(self.vbar.offset + self.inner_height()));
        let end = bottom.map_or(0, |row| row.end);
        let start = top.map_or(0, |row| {
            // Scrolled along a line too long to be told whole.
            let along = self.h_offset > 0.0 && row.text.len() > PICKED;
            let into = along.then(|| self.row_nearest_boundary(&row, self.h_offset));
            row.start + into.unwrap_or(0)
        });
        let len = rows.text().len();
        let view = start.min(len)..end.clamp(start.min(len), len);
        let caret = self.edit.borrow().cursor.min(len);
        let both = view.start.min(caret)..view.end.max(caret);
        let point = if self.focused { caret } else { view.start };
        let range = if both.len() + 2 * MARGIN <= PICKED {
            both
        } else if self.focused {
            caret..caret
        } else {
            view
        };
        Wanted { range, point }
    }
}
