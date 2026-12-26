//! The visual lines a screen reader is told of a [`TextArea`], kept from one
//! update to the next.
//!
//! A line is measured when it is first told. After an edit every row of the
//! part told (`access/part.rs`) is looked up among the lines told before, at
//! the place the edit moved it from, and one that reads the same is only moved.
//! What the edit was, the undo history's journal says (`edit_journal.rs`), or
//! else a comparison of the text with the lines; either is only a hint where to
//! look, as each line's text is compared before it is used again.
//!
//! The lines are placed on a page of their own, row under row from wherever
//! the first one told was, and the text's offset puts that page where the area
//! paints it. So scrolling, and rows found or lost above the view, change the
//! offset alone.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::{Rc, Weak};

use super::super::edit_journal::{cover, Span};
use super::super::line_tree::{LineEntry, Row};
use super::super::rows::RowRef;
use super::super::wrap::wrap_paragraph;
use super::super::{TextArea, TextHAlign};
use super::measure::{boundaries, is_word_start, word_starts, LongRow};
use super::part::{Lines, Part, Wanted};
use crate::access::{AccessText, AccessTextLine, ACCESS_TEXT_LIMIT};
use crate::geometry::Rect;
use crate::text::{with_pen_shaper, PenRun};
use crate::widgets::text_field_core::{floor_char_boundary, TextEditState};

/// The text last told, if any client ever asked.
#[derive(Default)]
pub(in super::super) struct AccessCache(RefCell<Option<Box<Told>>>);

/// The text as it was told.
struct Told {
    text: AccessText,
    /// What is known of each of its lines.
    notes: Vec<Note>,
    /// The place of its first line on the lines' page, in rows.
    first_row: i64,
    /// The buffer it is of; held so that no other buffer gets its address.
    buffer: Weak<RefCell<TextEditState>>,
    epoch: u64,
    len: usize,
    look: Look,
    part: Part,
    /// What the part was chosen for, of a text told in part.
    wanted: Option<Wanted>,
    /// The rows too long to measure again for every letter, by their start.
    long: Vec<LongRow>,
}

/// What of a row its line depends on besides its text.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Note {
    /// The bytes before what the wrap hides.
    shown: usize,
    before: Before,
}

/// What is before a row, for the words in it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Before {
    Nothing,
    LineBreak,
    /// The same source line; whether a word starts with the row.
    Line {
        word: bool,
    },
    /// It has to be measured each time.
    Unknown,
}

/// What besides the text the lines were made for, as bits.
#[derive(Clone, Copy, PartialEq)]
struct Look {
    font: u64,
    tabular_digits: bool,
    typography: u64,
    wrap: Option<(u64, u64)>,
    font_size: u64,
    line_height: u64,
    padding: u64,
    align: TextHAlign,
    /// The width a line is aligned in; none on the left.
    aligned_in: Option<u64>,
}

impl Look {
    fn of(area: &TextArea) -> Self {
        let align = area.resolved_h_align();
        let wrapped = area.wrap_cache.wrapped_at();
        Self {
            font: area.font.shape_id(),
            tabular_digits: area.font.tabular_digits(),
            typography: crate::font_settings::current_thread_typography_epoch(),
            wrap: wrapped.map(|(width, size)| (width.to_bits(), size.to_bits())),
            font_size: area.font_size.to_bits(),
            line_height: area.cached_line_h.to_bits(),
            padding: area.padding.to_bits(),
            align,
            aligned_in: (align != TextHAlign::Left).then(|| area.inner_width().to_bits()),
        }
    }
}

impl AccessCache {
    /// The text of `area` as it is told now: as last told while the rows are
    /// behind the text, and `None` when it never was.
    pub(super) fn told(&self, area: &TextArea) -> Option<AccessText> {
        let mut kept = self.0.borrow_mut();
        if area.is_laid_out() && bring_up(area, &mut kept).is_some() {
            if let Some(told) = kept.as_deref_mut() {
                let (anchor, caret) = area.anchor_and_caret();
                let (x, y) = told.offset(area);
                let text = told.text.clone();
                told.text = text
                    .with_selection(told.settled(anchor), told.settled(caret))
                    .with_offset(x, y);
            }
        }
        kept.as_ref().map(|told| told.text.clone())
    }
}

/// Make the lines in `kept` those of `area`. `None`, and nothing changed, when
/// its rows do not fit its text.
fn bring_up(area: &TextArea, kept: &mut Option<Box<Told>>) -> Option<()> {
    let st = area.edit.borrow();
    let index = area.wrap_cache.index();
    let lines = Lines {
        index: &index,
        text: &st.text,
    };
    let look = Look::of(area);
    let is_long = lines.text.len() > ACCESS_TEXT_LIMIT;
    let wanted = is_long.then(|| area.wanted_for_access());
    let is_buffer = |told: &&mut Told| told.buffer.as_ptr() == Rc::as_ptr(&area.edit);
    let mut old = kept.as_deref_mut().filter(is_buffer);
    let unchanged = |told: &Told| told.epoch == st.epoch && told.look == look;
    if let Some(told) = old.as_deref_mut().filter(|told| unchanged(told)) {
        if told.wanted == wanted {
            return Some(());
        }
        if let Some(wanted) = &wanted {
            if Part::choose(Some(told.part.clone()), wanted, lines) == told.part {
                told.wanted = Some(wanted.clone());
                return Some(());
            }
        }
    }
    let old = old.as_deref();
    let (span, is_compared) = old.map_or((None, false), |told| told.span_to(area, &st));
    let part = match &wanted {
        Some(wanted) => {
            let followed = old.and_then(|told| told.part.clone().follow(span, told.len, lines));
            Part::choose(followed, wanted, lines)
        }
        None => Part::whole(lines.text),
    };
    let mut making = Making {
        area,
        lines,
        part: part.range.clone(),
        old: old.filter(|told| told.look == look),
        span,
        is_compared,
        made: Vec::new(),
        notes: Vec::new(),
        reused: None,
        long: Vec::new(),
    };
    making.make()?;
    // The lines before an edit keep their place on the page.
    let same_start = old.filter(|told| moved(span, told.part.range.start) == part.range.start);
    let first_row = match (same_start, making.reused) {
        (Some(told), _) => told.first_row,
        (None, Some((new, was))) => {
            let first = old.map_or(0, |told| told.first_row);
            first + was as i64 - new as i64
        }
        (None, None) => 0,
    };
    let height = area.cached_line_h;
    let placed = making.made.iter().zip(first_row..).map(|(line, row)| {
        let bounds = line.bounds();
        let y = -(row + 1) as f64 * height;
        line.moved_to(line.range().start, Rect { y, ..bounds })
    });
    let text = AccessText::new(placed.collect()).with_partial(wanted.is_some());
    let told = Told {
        text,
        notes: making.notes,
        first_row,
        buffer: Rc::downgrade(&area.edit),
        epoch: st.epoch,
        len: lines.text.len(),
        look,
        part,
        wanted,
        long: making.long,
    };
    *kept = Some(Box::new(told));
    Some(())
}

/// Where the byte `at` of the old text is after the edit `span`; the start of
/// what it put in for one it took out.
fn moved(span: Option<Span>, at: usize) -> usize {
    match span {
        Some((start, old_end, new_end)) if at > start && at >= old_end => at - old_end + new_end,
        Some((start, ..)) => at.min(start),
        None => at,
    }
}

impl Told {
    /// The edit that made the text now of the one told, `None` when it is the
    /// same; and whether that was found by comparing the two, which sees
    /// nothing of what is before or after the part told.
    fn span_to(&self, area: &TextArea, now: &TextEditState) -> (Option<Span>, bool) {
        if self.epoch == now.epoch {
            return (None, false);
        }
        let history = area.history.try_inner();
        let chain = history
            .filter(|history| Rc::ptr_eq(&history.edit, &area.edit))
            .and_then(|history| history.undo.journal().chain(self.epoch, now.epoch));
        match chain {
            Some(chain) => (cover(&chain.spans), false),
            None => (Some(self.compared_with(&now.text)), true),
        }
    }

    /// The edit that made `now` of the text told, as far as its lines show.
    fn compared_with(&self, now: &str) -> Span {
        let lines = &self.text.lines;
        let mut start = self.part.range.start;
        for line in lines.iter() {
            if now.get(line.range()) != Some(line.text()) {
                break;
            }
            start = line.range().end;
        }
        let new = |old: usize| (old + now.len()).checked_sub(self.len);
        let mut end = self.part.range.end;
        for line in lines.iter().rev() {
            let range = line.range();
            let is_same = range.start >= start
                && new(range.start).is_some_and(|from| {
                    from >= start && now.get(from..from + range.len()) == Some(line.text())
                });
            if !is_same {
                break;
            }
            end = range.start;
        }
        let end = end.max(start);
        (start, end, new(end).unwrap_or(start).max(start))
    }

    /// The line told that starts at byte `start`.
    fn line_from(&self, start: usize) -> Option<usize> {
        let lines = &self.text.lines;
        lines
            .binary_search_by_key(&start, |line| line.range().start)
            .ok()
    }

    /// The long row told that starts at byte `start`, if the row is one.
    fn long_at(&self, start: usize) -> Option<&LongRow> {
        let found = self.long.binary_search_by_key(&start, |long| long.start);
        found.ok().map(|at| &self.long[at])
    }

    /// `offset` as a place in the text told: not inside a character and, but
    /// for a part, not past the end, wherever the owner of the buffer put it.
    fn settled(&self, offset: usize) -> usize {
        let lines = &self.text.lines;
        let after = lines.partition_point(|line| line.range().start <= offset);
        let Some(line) = after.checked_sub(1).map(|at| &lines[at]) else {
            return offset;
        };
        let range = line.range();
        if offset > range.end && self.text.partial {
            return offset;
        }
        range.start + floor_char_boundary(line.text(), offset - range.start)
    }

    /// Where the lines' page is in the area now: from the row at the top of
    /// the view, whose place the area knows whatever it guesses of others;
    /// with that not told, from the caret's.
    fn offset(&self, area: &TextArea) -> (f64, f64) {
        let rows = area.rows();
        let height = area.cached_line_h;
        let last = rows.len().saturating_sub(1);
        let top = ((area.vbar.offset / height).floor().max(0.0) as usize).min(last);
        let caret = || rows.row_for_byte(area.edit.borrow().cursor);
        let told = |row: usize| Some((row, self.line_from(rows.get(row)?.start)?));
        let (row, line) = told(top).or_else(|| told(caret())).unwrap_or_else(|| {
            let start = self.part.range.start;
            (rows.first_starting_after(start).saturating_sub(1), 0)
        });
        let above = row as i64 - (self.first_row + line as i64);
        (-area.h_offset, area.content_top_y() - above as f64 * height)
    }
}

/// The lines of a part of the text as they are made.
struct Making<'a> {
    area: &'a TextArea,
    lines: Lines<'a>,
    part: Range<usize>,
    /// The lines told before, made for the same look.
    old: Option<&'a Told>,
    span: Option<Span>,
    /// The `span` was found by comparing ([`Told::span_to`]).
    is_compared: bool,
    /// The lines so far, not placed yet.
    made: Vec<AccessTextLine>,
    notes: Vec<Note>,
    /// The first line that was told before, and which it was.
    reused: Option<(usize, usize)>,
    long: Vec<LongRow>,
}

impl<'a> Making<'a> {
    /// Go through the source lines of the part. `None` when a row is not one
    /// of the text.
    fn make(&mut self) -> Option<()> {
        let index = self.lines.index;
        let (count, len) = (index.line_count(), self.lines.text.len());
        let first = index.tree().line(self.lines.line_at(self.part.start).0)?;
        for (at, entry) in index.tree().iter_from(first) {
            // The empty last line is where the text ends.
            if at.start >= self.part.end && !(at.start == len && self.part.end == len) {
                break;
            }
            let breaks = usize::from(at.line + 1 < count);
            self.source_line(at.start, entry, breaks)?;
        }
        Some(())
    }

    /// The rows of the source line at `start`, which ends in as many line
    /// breaks as `breaks`.
    fn source_line(&mut self, start: usize, entry: &LineEntry, breaks: usize) -> Option<()> {
        let end = start + entry.len();
        let shown = entry.len().checked_sub(breaks)?;
        if entry.is_estimated() {
            if self.reuse_source_line(start..end) {
                return Some(());
            }
            // One that is only told in part holds the caret or the view, and
            // is wrapped by the area.
            if start < self.part.start || end > self.part.end {
                return None;
            }
            let rows = self.wrap(self.lines.text.get(start..start + shown)?);
            return self.rows(start..end, &rows);
        }
        match entry.rows.as_deref() {
            Some(rows) => self.rows(start..end, &rows.0),
            None => {
                let row = Row {
                    start: 0,
                    end: shown,
                    pens: Default::default(),
                };
                self.rows(start..end, &[row])
            }
        }
    }

    /// The rows the area will wrap `line` into when it comes to it.
    fn wrap(&self, line: &str) -> Vec<Row> {
        let mut rows = Vec::new();
        let (width, size) = self.area.wrap_cache.wrapped_at().unwrap_or_default();
        with_pen_shaper(&self.area.font, size, |shaper| {
            wrap_paragraph(line, width, shaper, &mut PenRun::default(), &mut rows);
        });
        rows
    }

    /// Take over all lines told of a source line that reads the same.
    fn reuse_source_line(&mut self, line: Range<usize>) -> bool {
        let Some((old, first)) = self.told_at(line.start) else {
            return false;
        };
        if self.before(line.start, line.start) != old.notes[first].before {
            return false;
        }
        let (mut at, mut last) = (line.start, first);
        while at < line.end {
            let Some(told) = old.text.lines.get(last) else {
                return false;
            };
            let end = at + told.range().len();
            if end > line.end || self.lines.text.get(at..end) != Some(told.text()) {
                return false;
            }
            (at, last) = (end, last + 1);
        }
        // It ended there before, too.
        let is_end =
            |line: &AccessTextLine| line.text().ends_with('\n') || line.range().end == old.len;
        if last == first || !is_end(&old.text.lines[last - 1]) {
            return false;
        }
        let mut at = line.start;
        for was in first..last {
            let len = old.text.lines[was].range().len();
            self.reuse(old, was, at);
            at += len;
        }
        true
    }

    /// The rows of the source line `line` that are in the part.
    fn rows(&mut self, line: Range<usize>, rows: &[Row]) -> Option<()> {
        let part = self.part.clone();
        let after = rows.partition_point(|row| line.start + row.start <= part.start);
        let first = after.saturating_sub(1);
        for (at, row) in rows.iter().enumerate().skip(first) {
            let start = line.start + row.start;
            if at > first && start >= part.end {
                break;
            }
            let next = rows.get(at + 1).map(|next| line.start + next.start);
            self.row(row, start..next.unwrap_or(line.end), line.start)?;
        }
        Some(())
    }

    /// The line of `row`, which takes up `whole` with what the wrap hides.
    fn row(&mut self, row: &Row, whole: Range<usize>, line_start: usize) -> Option<()> {
        let text = self.lines.text;
        let range = whole.start.max(self.part.start)..whole.end.min(self.part.end);
        let shown_end = whole.start + row.end.checked_sub(row.start)?;
        let note = Note {
            shown: shown_end.clamp(range.start, range.end) - range.start,
            // Where a piece of a row is depends on the row.
            before: match range == whole {
                true => self.before(line_start, range.start),
                false => Before::Unknown,
            },
        };
        if note.before != Before::Unknown {
            if let Some((old, was)) = self.told_at(range.start) {
                let told = &old.text.lines[was];
                if old.notes[was] == note && text.get(range.clone()) == Some(told.text()) {
                    self.reuse(old, was, range.start);
                    return Some(());
                }
            }
        }
        let row = RowRef {
            index: 0,
            start: whole.start,
            end: shown_end,
            text: text.get(whole.start..shown_end)?.trim_end(),
            pens: Some(&row.pens),
        };
        // The places in a row told from its middle on depend on what is before
        // that, of which a comparison knows nothing.
        let is_seen = |old: &&Told| !self.is_compared || whole.start >= old.part.range.start;
        let known = self.old.filter(is_seen);
        let known = known.and_then(|old| old.long_at(whole.start));
        let known = known.map(|long| (long, self.span));
        let (mut xs, long) = boundaries(self.area, text, &row, range.clone(), known)?;
        self.long.extend(long);
        let (left, right) = (*xs.first()?, *xs.last()?);
        xs.iter_mut().for_each(|x| *x -= left);
        let start = match self.area.resolved_h_align() {
            TextHAlign::Left => self.area.padding,
            _ => self.area.line_x_start(&row) + self.area.h_offset,
        };
        let width = (right - left).max(0.0);
        let bounds = Rect::new(start + left, 0.0, width, self.area.cached_line_h);
        let words = word_starts(text, line_start, range.clone());
        let line = AccessTextLine::new(text, range, bounds, xs, &words);
        self.made.push(line);
        self.notes.push(note);
        Some(())
    }

    /// What is before the row at `start` in the source line at `line_start`.
    fn before(&self, line_start: usize, start: usize) -> Before {
        if start == 0 {
            Before::Nothing
        } else if start == line_start {
            Before::LineBreak
        } else {
            is_word_start(self.lines.text, line_start, start)
                .map_or(Before::Unknown, |word| Before::Line { word })
        }
    }

    /// The line told that may be the one now at `start`: the one before the
    /// edit that started there, or the one after it that it moved there.
    fn told_at(&self, start: usize) -> Option<(&'a Told, usize)> {
        let old = self.old?;
        let was = match self.span {
            Some((from, old_end, new_end)) if start > from && start >= new_end => {
                start - new_end + old_end
            }
            // An edit at the start of a line may have moved the line on.
            Some((from, old_end, new_end)) if start == from && start == new_end => {
                let moved = old.line_from(old_end);
                return moved.map(|was| (old, was));
            }
            _ => start,
        };
        Some((old, old.line_from(was)?))
    }

    /// Take over the line `was` of `old`, now at `start`.
    fn reuse(&mut self, old: &Told, was: usize, start: usize) {
        self.reused.get_or_insert((self.made.len(), was));
        let line = &old.text.lines[was];
        if let Some(long) = old.long_at(line.range().start) {
            self.long.push(long.moved_to(start));
        }
        self.made.push(line.moved_to(start, line.bounds()));
        self.notes.push(old.notes[was]);
    }
}
