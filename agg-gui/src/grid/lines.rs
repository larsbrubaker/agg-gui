//! The sizes of the lines along one axis of a grid, and the walk over the
//! lines in view. `grid/mod.rs` has the rules (half-open lines, zero sizes);
//! `view.rs` and `motion.rs` build on this file, as does the `Table` widget.

use std::ops::Range;

/// One line: which it is, where it starts and how long it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineSpan {
    pub line: usize,
    pub start: f64,
    pub size: f64,
}

impl LineSpan {
    /// Where the line ends, which is where the next one starts unless there is
    /// space between them ([`LineSizes::space_before`]).
    pub fn end(&self) -> f64 {
        self.start + self.size
    }
}

/// The sizes of the lines along one axis, from the first, which starts at 0.
///
/// An implementation gives [`count`](Self::count), [`start`](Self::start),
/// [`size`](Self::size) and [`at`](Self::at). These must agree: sizes are
/// never negative, and `at` returns the line whose `start` is at or before
/// the position and whose end is after it. The other methods follow from
/// them; override one where the storage has a shorter way (`[f64]` does, so
/// that stepping from line to line never adds up the sizes again). Lines meet
/// unless [`space_before`](Self::space_before) keeps them apart. The other
/// methods look lines up with `at`, so `at` must not call them, except one
/// that is overridden.
pub trait LineSizes {
    /// How many lines there are, zero-size ones included.
    fn count(&self) -> usize;

    /// Where `line` starts; [`total`](Self::total) for any line past the end.
    fn start(&self, line: usize) -> f64;

    /// How long `line` is; 0 for a hidden one, and past the end.
    fn size(&self, line: usize) -> f64;

    /// The line that owns `pos`: `None` before 0, and from the end of the
    /// last line on. Never a zero-size line. The space before a line is the
    /// line's own here, so a position in it gives the line after it.
    fn at(&self, pos: f64) -> Option<usize>;

    /// Empty space between the line before `line` and `line`, in which nothing
    /// is painted and nothing is hit: the margins between the pages of a
    /// sheet, or room above each group of a list. It is part of
    /// [`start`](Self::start), which is where `line` itself starts, and not of
    /// [`size`](Self::size). 0 for a zero-size line; a group that starts with
    /// hidden lines has its space before the first one shown. At
    /// [`count`](Self::count) and past it, the space after the last line.
    fn space_before(&self, _line: usize) -> f64 {
        0.0
    }

    /// All lines together.
    fn total(&self) -> f64 {
        self.start(self.count())
    }

    /// [`at`](Self::at), with where the line starts and how long it is.
    fn span_at(&self, pos: f64) -> Option<LineSpan> {
        self.at(pos).map(|line| LineSpan {
            line,
            start: self.start(line),
            size: self.size(line),
        })
    }

    /// The next line after `span` that has a size.
    fn span_after(&self, span: LineSpan) -> Option<LineSpan> {
        let line = self.next_sized(span.line.checked_add(1)?)?;
        Some(LineSpan {
            line,
            start: self.start(line),
            size: self.size(line),
        })
    }

    /// The first line at or after `line` that has a size.
    fn next_sized(&self, line: usize) -> Option<usize> {
        if line >= self.count() {
            return None;
        }
        if self.size(line) > 0.0 {
            return Some(line);
        }
        // A run of zero-size lines starts where the next sized line does, so
        // one lookup passes the whole run, however long.
        let found = self.at(self.start(line))?;
        if found > line {
            return Some(found);
        }
        // `at` rounded to the wrong side.
        (line + 1..self.count()).find(|&l| self.size(l) > 0.0)
    }

    /// The last line at or before `line` that has a size.
    fn prev_sized(&self, line: usize) -> Option<usize> {
        let line = line.min(self.count().checked_sub(1)?);
        if self.size(line) > 0.0 {
            return Some(line);
        }
        // The line that owns the position just before the run.
        let found = self.at(self.start(line).next_down())?;
        if found < line {
            return Some(found);
        }
        (0..line).rev().find(|&l| self.size(l) > 0.0)
    }
}

/// `count` lines all of one `size`. Every question is answered at once,
/// however many lines there are.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UniformLines {
    pub count: usize,
    /// Below 0 counts as 0.
    pub size: f64,
}

impl LineSizes for UniformLines {
    fn count(&self) -> usize {
        self.count
    }

    fn start(&self, line: usize) -> f64 {
        line.min(self.count) as f64 * self.size.max(0.0)
    }

    fn size(&self, line: usize) -> f64 {
        if line < self.count {
            self.size.max(0.0)
        } else {
            0.0
        }
    }

    fn at(&self, pos: f64) -> Option<usize> {
        if !(pos >= 0.0 && pos < self.total()) {
            return None;
        }
        let line = ((pos / self.size) as usize).min(self.count - 1);
        // The division can round over a line's edge: go by `start`, so the
        // start of a line is always the line's own.
        if self.start(line) > pos {
            Some(line - 1)
        } else if line + 1 < self.count && self.start(line + 1) <= pos {
            Some(line + 1)
        } else {
            Some(line)
        }
    }
}

/// One size per line; below 0 counts as 0.
///
/// `start`, `at` and `total` add the sizes up from the first line each time.
/// Nothing is kept, so sizes edited in place are right at the next question.
/// For very many lines, or many questions a frame, keep an index of your own.
impl LineSizes for [f64] {
    fn count(&self) -> usize {
        self.len()
    }

    fn start(&self, line: usize) -> f64 {
        self[..line.min(self.len())]
            .iter()
            .fold(0.0, |sum, size| sum + size.max(0.0))
    }

    fn size(&self, line: usize) -> f64 {
        self.get(line).map_or(0.0, |size| size.max(0.0))
    }

    fn at(&self, pos: f64) -> Option<usize> {
        self.span_at(pos).map(|span| span.line)
    }

    fn span_at(&self, pos: f64) -> Option<LineSpan> {
        if pos.is_nan() || pos < 0.0 {
            return None;
        }
        let mut start = 0.0;
        for (line, size) in self.iter().enumerate() {
            let size = size.max(0.0);
            let end = start + size;
            if pos < end {
                return Some(LineSpan { line, start, size });
            }
            start = end;
        }
        None
    }

    fn span_after(&self, span: LineSpan) -> Option<LineSpan> {
        let line = self.next_sized(span.line.checked_add(1)?)?;
        Some(LineSpan {
            line,
            start: span.end(),
            size: self.size(line),
        })
    }

    fn next_sized(&self, line: usize) -> Option<usize> {
        let rest = self.get(line..)?;
        rest.iter().position(|size| *size > 0.0).map(|n| line + n)
    }

    fn prev_sized(&self, line: usize) -> Option<usize> {
        let upto = line.saturating_add(1).min(self.len());
        self[..upto].iter().rposition(|size| *size > 0.0)
    }
}

/// The lines with any part in `from..to`, in order, zero-size ones left out.
/// A line that only touches the span's edge is not in it.
pub fn lines_in<L: LineSizes + ?Sized>(lines: &L, from: f64, to: f64) -> LinesIn<'_, L> {
    let next = if from < to {
        lines.span_at(from.max(0.0))
    } else {
        None
    };
    LinesIn {
        lines,
        next,
        to,
        end: usize::MAX,
    }
}

/// The lines of `range` that have a size, in order.
pub fn lines_between<L: LineSizes + ?Sized>(lines: &L, range: Range<usize>) -> LinesIn<'_, L> {
    let next = lines.next_sized(range.start).map(|line| LineSpan {
        line,
        start: lines.start(line),
        size: lines.size(line),
    });
    LinesIn {
        lines,
        next,
        to: f64::INFINITY,
        end: range.end,
    }
}

/// Lines one after another: see [`lines_in`] and [`lines_between`].
#[derive(Debug)]
pub struct LinesIn<'a, L: LineSizes + ?Sized> {
    lines: &'a L,
    next: Option<LineSpan>,
    /// Lines from this position on are left out.
    to: f64,
    /// As are lines from this one on.
    end: usize,
}

impl<L: LineSizes + ?Sized> Iterator for LinesIn<'_, L> {
    type Item = LineSpan;

    fn next(&mut self) -> Option<LineSpan> {
        let span = self
            .next
            .take()
            .filter(|s| s.start < self.to && s.line < self.end)?;
        // Not looked for past the span, where a search could be long.
        if span.end() < self.to && span.line + 1 < self.end {
            self.next = self.lines.span_after(span);
        }
        Some(span)
    }
}
