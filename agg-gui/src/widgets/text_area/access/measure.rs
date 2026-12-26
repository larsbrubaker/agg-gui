//! Where the characters of a row are, for the lines a screen reader is told
//! (`access/lines.rs`): at the pens the caret is drawn at (`row_x.rs`), taken
//! all at once, as asking for the caret's place at each of a long row's
//! characters would take the square of its length. And which of them start
//! words, read from around the row alone, as a source line can be megabytes.
//!
//! An unwrapped line of 100 KB takes some 20 ms to shape, too long for every
//! letter typed into it. So the places in a long row are kept ([`LongRow`]),
//! and after an edit only those about it are taken anew: the rest stand, or
//! moved by the width it added, as the row's own checkpoints do
//! (`row_pens.rs`).

use std::ops::Range;
use std::rc::Rc;

use super::super::edit_journal::Span;
use super::super::long_row::long_pens;
use super::super::row_pens::PensSlot;
use super::super::row_x::with_short_run;
use super::super::rows::RowRef;
use super::super::wrap_resume::SHAPE_CONTEXT;
use super::super::TextArea;
use crate::access::access_word_starts;
use crate::text::{with_pen_shaper, PenRun, TextShapeHints};
use crate::widgets::text_field_core::floor_char_boundary;

/// Bytes of a row shaped before its trailing spaces, so that the first of them
/// is placed as after the letter it follows.
const CONTEXT: usize = 64;

/// Most bytes of spaces looked through for the word before them.
const MAX_SPACES: usize = 4096;

/// The places taken in a row measured through its checkpoints.
#[derive(Clone)]
pub(super) struct LongRow {
    /// Where the row starts in the text.
    pub start: usize,
    /// How it was shaped.
    hints: TextShapeHints,
    /// Bytes of the row, ascending, each with the caret's x there.
    places: Rc<[(usize, f64)]>,
}

impl LongRow {
    /// The same row after an edit before it.
    pub fn moved_to(&self, start: usize) -> Self {
        Self {
            start,
            ..self.clone()
        }
    }

    /// The pens at the bytes `at` of the row, `known` before the edit `span`.
    fn measure(
        area: &TextArea,
        row: &RowRef<'_>,
        pens: &PensSlot,
        at: &[usize],
        known: Option<(&Self, Option<Span>)>,
    ) -> Self {
        let hints = pens.with(|p| p.hints(row.text));
        let known = known.filter(|(old, _)| old.start == row.start && old.hints == hints);
        // The edit in bytes of the row; past all of them when there was none.
        let end = row.text.len();
        let (from, old_end, new_end) = match known.and_then(|(_, span)| span) {
            Some((from, old_end, new_end)) if from >= row.start => {
                (from - row.start, old_end - row.start, new_end - row.start)
            }
            // The row starts after it, or in what it put in.
            Some(_) => (0, end, end),
            None => (end + SHAPE_CONTEXT, usize::MAX, usize::MAX),
        };
        let past = new_end.saturating_add(SHAPE_CONTEXT);
        let places = known.map_or(&[][..], |(old, _)| &old.places);
        let mut next = 0;
        let was = |&at: &usize| -> Option<f64> {
            let old = if at + SHAPE_CONTEXT <= from {
                at
            } else if at >= past {
                at - new_end + old_end
            } else {
                return None;
            };
            while places.get(next).is_some_and(|place| place.0 < old) {
                next += 1;
            }
            let place = places.get(next).filter(|place| place.0 == old);
            place.map(|place| place.1)
        };
        let was: Vec<Option<f64>> = at.iter().map(was).collect();
        // The first place after the edit tells how far the edit moved it and
        // all after it.
        let moved = (0..at.len()).find(|&i| at[i] >= past && was[i].is_some());
        let anew = |i: usize| was[i].is_none() || moved == Some(i);
        let asked: Vec<usize> = (0..at.len()).filter(|&i| anew(i)).collect();
        let bytes: Vec<usize> = asked.iter().map(|&i| at[i]).collect();
        let found = with_pen_shaper(&area.font, area.font_size, |shaper| {
            pens.with(|p| p.pens_at(row.text, &bytes, shaper))
        });
        let mut xs: Vec<f64> = was.iter().map(|x| x.unwrap_or_default()).collect();
        for (&i, x) in asked.iter().zip(found) {
            xs[i] = x;
        }
        if let Some((moved, before)) = moved.and_then(|i| Some((i, was[i]?))) {
            let by = xs[moved] - before;
            let after = xs.iter_mut().zip(&was).skip(moved + 1);
            after.for_each(|(x, was)| *x += was.map_or(0.0, |_| by));
        }
        Self {
            start: row.start,
            hints,
            places: at.iter().copied().zip(xs).collect(),
        }
    }
}

/// The x of every character boundary of `range`, a part of the text of `row`
/// or of what a wrap hides after it, from the row's start. What is hidden has
/// no width, as the caret never goes there. With it, what to keep of a long
/// row, which is `known` from before the edit `span`.
pub(super) fn boundaries(
    area: &TextArea,
    text: &str,
    row: &RowRef<'_>,
    range: Range<usize>,
    known: Option<(&LongRow, Option<Span>)>,
) -> Option<(Vec<f64>, Option<LongRow>)> {
    let part = text.get(range.clone())?;
    let from = range.start.checked_sub(row.start)?;
    let shown = row.text.len();
    let mut at: Vec<usize> = part
        .char_indices()
        .map(|(at, _)| from + at)
        .chain([from + part.len()])
        .collect();
    let after = at.split_off(at.partition_point(|&at| at <= shown));
    if after.is_empty() {
        return Some(pens(area, row, &at, known));
    }
    let told_end = at.last() == Some(&shown);
    if !told_end {
        at.push(shown);
    }
    let (mut xs, long) = pens(area, row, &at, known);
    let end = xs.last().copied()?;
    if !told_end {
        xs.pop();
    }
    let last = row.end.checked_sub(row.start)?.max(shown);
    let context = floor_char_boundary(row.text, shown.saturating_sub(CONTEXT));
    let mut run = PenRun::default();
    if last > shown {
        let shaped = text.get(row.start + context..row.start + last)?;
        let hints = TextShapeHints::of_text(shaped);
        with_pen_shaper(&area.font, area.font_size, |shaper| {
            shaper.pen_positions_with(shaped, &hints, &mut run);
        });
    }
    let pen = |at: usize| run.x.get(at - context).copied().unwrap_or_default();
    xs.extend(after.iter().map(|&at| end + pen(at.min(last)) - pen(shown)));
    Some((xs, long))
}

/// The caret's x at each of `at`, ascending character boundaries of the row's
/// text, and what to keep of a long row.
fn pens(
    area: &TextArea,
    row: &RowRef<'_>,
    at: &[usize],
    known: Option<(&LongRow, Option<Span>)>,
) -> (Vec<f64>, Option<LongRow>) {
    if let Some(pens) = long_pens(row) {
        let long = LongRow::measure(area, row, pens, at, known);
        let xs = long.places.iter().map(|place| place.1).collect();
        return (xs, Some(long));
    }
    let xs = with_short_run(&area.font, area.font_size, row.text, |short| {
        let run = &short.run;
        // The cluster the last boundary was in: its start, its end and how
        // many characters it has. They share its advance evenly.
        let mut cluster = (0, 0, 1);
        let mut into = 0;
        let mut counted = 0;
        at.iter()
            .map(|&b| {
                if run.cluster_start.get(b).copied().unwrap_or(true) {
                    return run.x.get(b).copied().unwrap_or_default();
                }
                if b >= cluster.1 {
                    let is_start = |&b: &usize| run.cluster_start.get(b).copied().unwrap_or(false);
                    let start = (0..b).rev().find(is_start).unwrap_or(0);
                    let end = run.next_cluster(b);
                    let all = row.text.get(start..end).map_or(1, |s| s.chars().count());
                    (cluster, into, counted) = ((start, end, all.max(1)), 0, start);
                }
                into += row.text.get(counted..b).map_or(0, |s| s.chars().count());
                counted = b;
                let (from, to) = (run.x[cluster.0], run.x[cluster.1]);
                from + (to - from) * into as f64 / cluster.2 as f64
            })
            .collect()
    });
    (xs, None)
}

/// Where the words of `range` start, a part of the source line that starts at
/// `line_start` of `text`. Reads the text from the character before the spaces
/// before it: where the editor's rule stops next is the same from there as
/// from the start of the line.
pub(super) fn word_starts(text: &str, line_start: usize, range: Range<usize>) -> Vec<usize> {
    let before = text.get(line_start..range.start).unwrap_or("");
    let near = &before[floor_char_boundary(before, before.len().saturating_sub(MAX_SPACES))..];
    let word = near.trim_end_matches([' ', '\t']);
    let skipped = near.len() - word.len();
    let last = word.chars().next_back().map_or(0, char::len_utf8);
    // At the start of the line, the line break before it.
    let from = match range.start - skipped - last {
        from if from == line_start && last == 0 => from.saturating_sub(1),
        from => from,
    };
    let Some(read) = text.get(from..range.end) else {
        return Vec::new();
    };
    let mut starts = access_word_starts(read, range.start - from..range.end - from);
    starts.iter_mut().for_each(|at| *at += from);
    starts
}

/// Whether a word starts at `at`, inside a source line; `None` for a space,
/// where the characters after it matter too.
pub(super) fn is_word_start(text: &str, line_start: usize, at: usize) -> Option<bool> {
    let c = text.get(at..)?.chars().next()?;
    if matches!(c, ' ' | '\t') {
        return None;
    }
    let before = text.get(line_start..at)?.chars().next_back()?;
    let from = at - before.len_utf8();
    let two = text.get(from..at + c.len_utf8())?;
    Some(!access_word_starts(two, before.len_utf8()..two.len()).is_empty())
}
