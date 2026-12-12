//! Re-wrapping a long paragraph from its edit, for the incremental word wrap
//! (`wrap_cache.rs`): a keystroke inside a megabyte line (minified JSON, a
//! log line) re-makes the few rows around the edit rather than the line's
//! thousands, and shapes a window of the line rather than all of it.
//!
//! The rows of a paragraph come one after another from [`next_row`]
//! (`wrap.rs`), each decided by the text from its start to the first cluster
//! that overflows the width (and the whitespace after its break), and by the
//! pens of that stretch. Pens depend on the text around them only as far as
//! shaping looks (kerning, contextual forms, clusters), which is taken to be
//! less than [`SHAPE_CONTEXT`] bytes. So:
//!
//! - **Rows before the edit stay.** Pens never decrease, so once the text
//!   from a row's start to a point well before the edit is wider than the
//!   width, that row and every row before it broke before reading anywhere
//!   near the edit. The re-wrap resumes at the row after it.
//! - **Rows after the edit line up again.** A row starting past the edit by
//!   more than [`SHAPE_CONTEXT`] at a byte where an old row started (moved by
//!   the edit's length change) is followed by the same rows as before: the
//!   text and its pens from there on are the same. The re-wrap stops there;
//!   the old rows after it only move.
//!
//! Between the two, rows are made by [`next_row`] on pens shaped a window at
//! a time ([`Window`]), each window starting [`SHAPE_CONTEXT`] bytes before
//! the first row it serves so that row's pens are those of the whole line.
//! Widths are differences of pens, as in a whole-line wrap; with the usual
//! fonts (advances in font units times a power-of-two scale) they are exact,
//! so the rows equal a whole-line wrap's (`resume_wrap_tests.rs` checks that
//! after random edits of long lines, at 14 px and at a 1.1 zoom of it). At a
//! scale that is not a power of two the advances are rounded, and a window's
//! pens, summed from the window's start, can differ from the whole line's in
//! the last bits; a row whose width is within those bits of the wrap width
//! could then break one cluster apart from a whole wrap's, until the next row
//! that starts where an old one did. That tolerance (a few ulps of a pen, far
//! below a pixel) is accepted rather than summing every pen from the line's
//! start, which would cost the line again on every keystroke.
//!
//! rustybuzz takes a shaping's script and direction from the first strong
//! character of what it is given, so every window is shaped under the
//! paragraph's ([`TextShapeHints::of_text`]), as a whole-line wrap shapes it.
//! They are kept with the paragraph's rows and carried over the next edit
//! (`row_pens.rs`, `hints_after_edit`), so a keystroke does not look for the
//! deciding letter again through a long line that has none.
//! Only a paragraph whose text shapes the same a window at a time is
//! re-wrapped this way ([`shapes_by_window`](super::row_pens::shapes_by_window)):
//! one holding right-to-left or complex-script text is wrapped whole
//! (`wrap_cache.rs`).

use super::line_tree::Row;
use super::row_pens::{hints_after_edit, DecidedHints};
use super::wrap::{next_row, ParagraphPens};
use crate::text::{PenRun, PenShaper, TextShapeHints};
use crate::widgets::text_field_core::floor_char_boundary;

/// Bytes of text on either side of a point that shaping is taken to look
/// across (kerning, contextual alternates, clusters).
pub(super) const SHAPE_CONTEXT: usize = 256;

/// `at` clamped to `text` and moved on to a character boundary.
pub(super) fn ceil_char_boundary(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at += 1;
    }
    at
}

/// Paragraphs at least this long are re-wrapped from their edit; shorter ones
/// are wrapped whole, which costs about the same.
pub(super) const LONG_PARAGRAPH: usize = 8 * 1024;

/// Bytes a window shapes at first; a row that needs more doubles it.
const WINDOW: usize = 16 * 1024;

/// What [`rewrap_from_edit`] made: old rows `first..old_end` of the
/// paragraph are replaced by `rows`; the old rows from `old_end` on are the
/// new rows after them, moved by the edit's length change. Rows are in
/// bytes of the paragraph, as a line keeps them (`line_tree.rs`). `hints`
/// are the paragraph's, kept with its rows for the next edit.
pub(super) struct Resumed {
    pub(super) first: usize,
    pub(super) old_end: usize,
    pub(super) rows: Vec<Row>,
    pub(super) hints: DecidedHints,
}

/// An edited paragraph: its new text and the bytes the edit changed, in
/// paragraph offsets: old bytes `edit.0..edit.1` became new bytes
/// `edit.0..edit.2`; and its shaping hints before the edit, when known
/// (`line_tree.rs`, `LineRows`).
pub(super) struct EditedParagraph<'a> {
    pub(super) para: &'a str,
    pub(super) edit: (usize, usize, usize),
    pub(super) hints: Option<DecidedHints>,
}

/// Pens of the paragraph from one shaping of `para[start..end]`. Only bytes
/// before [`reliable_end`](Self::reliable_end) are answered: past it, text
/// beyond the window could change the shaping.
struct Window<'a> {
    start: usize,
    end: usize,
    len: usize,
    run: &'a mut PenRun,
    /// The paragraph's shaping hints, which every window takes.
    hints: TextShapeHints,
}

impl Window<'_> {
    /// Shape `para` from [`SHAPE_CONTEXT`] before `from` (its start at most)
    /// through `to`, both moved onto char boundaries.
    fn cover(&mut self, para: &str, shaper: &mut PenShaper, from: usize, to: usize) {
        self.start = floor_char_boundary(para, from.saturating_sub(SHAPE_CONTEXT));
        self.end = ceil_char_boundary(para, to);
        self.len = para.len();
        shaper.pen_positions_with(&para[self.start..self.end], &self.hints, self.run);
    }

    fn reliable_end(&self) -> usize {
        if self.end == self.len {
            self.len
        } else {
            self.end.saturating_sub(SHAPE_CONTEXT)
        }
    }

    /// Whether a row starting at `b` can be decided from this window.
    fn serves(&self, b: usize) -> bool {
        (self.start == 0 || self.start + SHAPE_CONTEXT <= b) && b < self.reliable_end()
    }
}

impl ParagraphPens for Window<'_> {
    fn x(&self, b: usize) -> f64 {
        self.run.x[b - self.start]
    }
    fn next_cluster(&self, b: usize) -> Option<usize> {
        let next = self.start + self.run.next_cluster(b - self.start);
        (next <= self.reliable_end()).then_some(next)
    }
}

/// Re-make the rows of `p` (a paragraph at least [`LONG_PARAGRAPH`] long,
/// wrapped at a finite `max_width`) around its edit; `old_rows` are its rows
/// before the edit, in old paragraph offsets. See the module header.
pub(super) fn rewrap_from_edit(
    p: &EditedParagraph<'_>,
    max_width: f64,
    shaper: &mut PenShaper,
    scratch: &mut PenRun,
    old_rows: &[Row],
) -> Resumed {
    let para = p.para;
    let (_, old_edit_end, new_edit_end) = p.edit;
    let delta = new_edit_end as isize - old_edit_end as isize;
    // The paragraph's hints, carried over the edit when they were known
    // ([`hints_after_edit`]): a line with no letter is not read through
    // for one on every keystroke.
    let decided = match p.hints {
        Some(old) => hints_after_edit(old, para, p.edit),
        None => TextShapeHints::of_text_decided(para),
    };
    let hints = decided.0;
    let first = resume_row(p, max_width, (shaper, &hints), old_rows);
    let mut cursor = old_rows.get(first).map_or(0, |r| r.start);
    // Rows past this byte are decided by unchanged text.
    let settled = new_edit_end.saturating_add(SHAPE_CONTEXT);
    let mut window = Window {
        start: 0,
        end: 0,
        len: para.len(),
        run: scratch,
        hints,
    };
    let mut rows = Vec::new();
    let mut old_end = old_rows.len();
    while cursor < para.len() {
        if !rows.is_empty() && cursor >= settled {
            let old_start = cursor as isize - delta;
            if let Ok(k) = old_rows.binary_search_by_key(&old_start, |r| r.start as isize) {
                old_end = k;
                break;
            }
        }
        let mut span = WINDOW;
        let row = loop {
            if !window.serves(cursor) {
                window.cover(para, shaper, cursor, cursor + span);
            }
            if let Some(row) = next_row(para, cursor, max_width, &window) {
                break row;
            }
            // The row runs past the window: shape a longer one from it.
            span = span.saturating_mul(2);
            window.cover(para, shaper, cursor, cursor + span);
        };
        rows.push(Row {
            start: cursor,
            end: row.break_at,
            pens: Default::default(),
        });
        cursor = row.next_start;
    }
    // Whether the paragraph's last row ends at a `'\n'` is the row reader's
    // to say (`rows.rs`): it is the line's last row.
    Resumed {
        first,
        old_end,
        rows,
        hints: decided,
    }
}

/// The first old row the edit can change: the row after the last one whose
/// text up to well before the edit, measured under the paragraph's `hints`,
/// is already wider than `max_width` (see the module header), or the
/// paragraph's first row.
fn resume_row(
    p: &EditedParagraph<'_>,
    max_width: f64,
    (shaper, hints): (&mut PenShaper, &TextShapeHints),
    old_rows: &[Row],
) -> usize {
    let para = p.para;
    let edit = p.edit.0;
    // Two contexts back: one for the shaping near the edit, one for the
    // cluster an overflow ends in and the character after it.
    let before = floor_char_boundary(para, edit.saturating_sub(2 * SHAPE_CONTEXT));
    let start = |r: &Row| r.start;
    let mut row = old_rows
        .partition_point(|r| start(r) <= before)
        .saturating_sub(1);
    while row > 0 {
        let prev = start(&old_rows[row - 1]);
        if prev <= before && shaper.advance_with(&para[prev..before], hints) > max_width {
            break;
        }
        row -= 1;
    }
    row
}
