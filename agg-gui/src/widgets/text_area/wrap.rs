//! Word-wrapping for [`TextArea`](super::TextArea): splits each source line
//! (paragraph) into visual rows, byte ranges of the line, so the widget's
//! cursor, selection and hit-testing (`geometry.rs`, `edit_ops.rs`) can map
//! between rows and text offsets. The rows are kept per line in the line
//! index (`line_index.rs`, `line_tree.rs`) and read through `rows.rs`; the
//! incremental wrap (`wrap_cache.rs`) wraps the lines an edit touched. Split
//! out of `text_area.rs` to keep that file under the project's 800-line cap.
//!
//! [`wrap_text_indexed`] wraps a whole text into owned rows
//! ([`WrappedLine`]); the tests compare the incremental wrap with it.

use super::line_tree::{LineRows, Row};
use super::row_pens::LONG_ROW;
use super::*;
use crate::text::{with_pen_shaper, PenRun, PenShaper};
#[cfg(test)]
use {super::row_pens::PensSlot, super::rows::RowRef};

/// A single visual line produced by [`wrap_text_indexed`]: a row as an owned
/// value, for tests to build and compare (the area keeps its rows as byte
/// ranges, `rows.rs`).
#[cfg(test)]
#[derive(Clone, Debug, Default)]
pub(super) struct WrappedLine {
    /// Inclusive byte offset into the source `text` where this visual
    /// line's content begins.
    pub(super) start: usize,
    /// Exclusive byte offset where this visual line's content ends
    /// (not including a trailing newline).
    pub(super) end: usize,
    /// Rendered text for this visual line (a substring of the source).
    pub(super) text: String,
    /// Whether this visual line ended because of an explicit `\n` in
    /// the source (vs. a soft wrap at word boundary).  Used to choose
    /// whether moving the cursor past the end of the line lands on
    /// the next visual line or just past the newline character.
    pub(super) hard_break: bool,
    /// Pen checkpoints along the row, made when a long row is first
    /// measured (`row_pens.rs`); they describe `text`, so they move with the
    /// row and go with it when its text changes.
    pub(super) pens: PensSlot,
}

#[cfg(test)]
impl WrappedLine {
    /// The row as the area reads one (`rows.rs`): the first row of a line
    /// that starts where it does.
    pub(super) fn as_row(&self) -> RowRef<'_> {
        RowRef {
            index: 0,
            start: self.start,
            end: self.end,
            text: &self.text,
            pens: Some(&self.pens),
        }
    }
}

/// Wrap `text` at `max_width` and return the visual lines along with
/// byte-offset ranges back into the source.  Explicit `\n` always
/// produces a line break; between newlines, word-boundary soft wraps
/// keep each visual line ≤ `max_width`.  An empty source still returns
/// one empty line (so the cursor has somewhere to sit).
///
/// Each paragraph (source line) wraps on its own ([`wrap_paragraph`]), so
/// the incremental re-wrap in `wrap_cache.rs` re-wraps only the source lines
/// an edit touched and gets exactly the rows this function would.
#[cfg(test)]
pub(super) fn wrap_text_indexed(
    font: &Arc<Font>,
    text: &str,
    font_size: f64,
    max_width: f64,
) -> Vec<WrappedLine> {
    let mut out: Vec<WrappedLine> = Vec::new();
    let mut scratch = PenRun::default();
    let mut rows = Vec::new();
    with_pen_shaper(font, font_size, |shaper| {
        let mut para_start = 0usize;
        for para in text.split('\n') {
            let para_abs_end = para_start + para.len();
            let had_newline = text.as_bytes().get(para_abs_end) == Some(&b'\n');
            rows.clear();
            wrap_paragraph(para, max_width, shaper, &mut scratch, &mut rows);
            let last = rows.len().saturating_sub(1);
            for (k, row) in rows.iter().enumerate() {
                out.push(WrappedLine {
                    start: para_start + row.start,
                    end: para_start + row.end,
                    text: para[row.start..row.end].trim_end().to_string(),
                    hard_break: had_newline && k == last,
                    pens: PensSlot::default(),
                });
            }
            para_start = para_abs_end + usize::from(had_newline);
        }
    });
    out
}

/// How many rows `text` wraps into at `max_width`: the length of
/// [`wrap_text_indexed`]'s rows, without making them (a measure of the
/// height the text needs, `widget_impl.rs`).
pub(super) fn count_rows(font: &Arc<Font>, text: &str, font_size: f64, max_width: f64) -> usize {
    let mut scratch = PenRun::default();
    let mut rows = Vec::new();
    with_pen_shaper(font, font_size, |shaper| {
        text.split('\n')
            .map(|para| {
                rows.clear();
                wrap_paragraph(para, max_width, shaper, &mut scratch, &mut rows);
                rows.len()
            })
            .sum()
    })
}

/// The rows a line entry keeps for `para` wrapped into `rows`
/// (`line_tree.rs`): `None` when they are the one row a short line that
/// fits makes (its whole text), so most lines cost nothing beyond their
/// length. A long row keeps its own, for its pen checkpoints
/// (`row_pens.rs`).
pub(super) fn line_rows(para: &str, rows: Vec<Row>) -> Option<Box<LineRows>> {
    let plain = match &rows[..] {
        [] => true,
        [row] => row.start == 0 && row.end == para.len() && para.trim_end().len() < LONG_ROW,
        _ => false,
    };
    (!plain).then(|| Box::new(LineRows(rows, None, 0, None)))
}

/// Wrap one paragraph `para` (a source line without its `'\n'`), appending
/// its rows to `out` in bytes of `para`. An empty paragraph is one empty
/// row.
///
/// Widths come from one shaping of the paragraph
/// ([`PenShaper::pen_positions`], reused in `scratch`): the width of
/// `para[a..b]` is the pen position at `b` minus the one at `a`, for `a`
/// and `b` between glyph clusters, where rows break. A
/// paragraph whose whole width fits is one line; a short one is known to fit
/// without shaping ([`PenShaper::surely_fits`]), and an unbounded width
/// (unwrapped mode, `no_wrap.rs`) breaks only at newlines without measuring
/// anything.
pub(super) fn wrap_paragraph(
    para: &str,
    max_width: f64,
    shaper: &mut PenShaper,
    scratch: &mut PenRun,
    out: &mut Vec<Row>,
) {
    let fits_whole =
        para.is_empty() || max_width.is_infinite() || shaper.surely_fits(para, max_width) || {
            shaper.pen_positions(para, scratch);
            scratch.x[para.len()] <= max_width
        };
    if fits_whole {
        // One line: the paragraph as is (its painted text trims trailing
        // whitespace, as the wrapping loop below trims it).
        out.push(Row {
            start: 0,
            end: para.len(),
            pens: Default::default(),
        });
        return;
    }
    let pens = WholeRun(&*scratch);
    let mut cursor = 0usize; // byte offset within `para`
    while cursor < para.len() {
        let Some(row) = next_row(para, cursor, max_width, &pens) else {
            break; // a whole run always answers
        };
        out.push(Row {
            start: cursor,
            end: row.break_at,
            pens: Default::default(),
        });
        cursor = row.next_start;
    }
}

/// Pen positions of a paragraph, by byte of the paragraph, for
/// [`next_row`]: a shaping of the whole paragraph ([`WholeRun`]) or of a
/// window of it (`wrap_resume.rs`).
pub(super) trait ParagraphPens {
    /// The pen position at cluster start `b`; only differences are used.
    fn x(&self, b: usize) -> f64;
    /// The first cluster start after byte `b`, the paragraph's end at most;
    /// `None` where the pens cannot tell (past a window's reliable end).
    fn next_cluster(&self, b: usize) -> Option<usize>;
}

/// The pens of one shaping of the whole paragraph.
pub(super) struct WholeRun<'a>(pub(super) &'a PenRun);

impl ParagraphPens for WholeRun<'_> {
    fn x(&self, b: usize) -> f64 {
        self.0.x[b]
    }
    fn next_cluster(&self, b: usize) -> Option<usize> {
        Some(self.0.next_cluster(b))
    }
}

/// Where a row starting at a byte of the paragraph breaks
/// ([`next_row`]).
pub(super) struct RowBreak {
    /// Exclusive end of the row's bytes (before the whitespace it ends at).
    pub(super) break_at: usize,
    /// Where the next row starts: past the whitespace after `break_at`.
    pub(super) next_start: usize,
}

/// The row of `para` starting at `line_start` (a cluster start before the
/// paragraph's end): the longest run of clusters that fits `max_width`,
/// broken after the last whitespace in it when the paragraph goes on, else
/// at the last cluster that fits (one cluster at least). `None` when `pens`
/// could not answer for a byte the row needs.
///
/// A break inside a glyph cluster splits what is drawn as one thing, and is
/// measured wrong ([`PenShaper::pen_positions`]), so rows break between
/// clusters. The decision reads the paragraph from `line_start` up to the
/// first cluster that overflows and the whitespace after the break, and the
/// pens of that stretch, which is what lets `wrap_resume.rs` re-make only the
/// rows near an edit.
pub(super) fn next_row(
    para: &str,
    line_start: usize,
    max_width: f64,
    pens: &impl ParagraphPens,
) -> Option<RowBreak> {
    // Find the longest prefix of `para[line_start..]` that fits in
    // `max_width`.  Use word boundaries — fall back to the full prefix when
    // no boundary is available (long unbroken token).
    let mut fit_end = line_start;
    let mut last_word_end: Option<usize> = None;
    let mut idx = line_start;
    while idx < para.len() {
        let next = pens.next_cluster(idx)?;
        let w = pens.x(next) - pens.x(line_start);
        if w > max_width && fit_end > line_start {
            break;
        }
        fit_end = next;
        // Record word boundaries as we pass them.
        if next < para.len() {
            let next_ch = para[next..].chars().next().unwrap_or(' ');
            if next_ch.is_whitespace() {
                last_word_end = Some(next);
            }
        }
        idx = next;
    }
    // Decide where to break: the last word boundary if we have one AND
    // we're not at the end of the paragraph; else just at `fit_end`.
    let break_at = match last_word_end {
        Some(word_end) if fit_end < para.len() => word_end,
        _ => fit_end.max(pens.next_cluster(line_start)?),
    };
    // Skip over the whitespace we just consumed as a separator.
    let mut next_start = break_at;
    while next_start < para.len() {
        let ch = para[next_start..].chars().next().unwrap_or('x');
        if !ch.is_whitespace() || ch == '\n' {
            break;
        }
        next_start = pens.next_cluster(next_start)?;
    }
    Some(RowBreak {
        break_at,
        next_start,
    })
}
