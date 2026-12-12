//! Word-wrapping for [`TextArea`](super::TextArea): splits the source text into
//! visual lines with byte-offset ranges back into the source, so the widget's
//! cursor, selection and hit-testing (`geometry.rs`, `edit_ops.rs`) can map
//! between visual lines and text offsets. Split out of `text_area.rs` to keep
//! that file under the project's 800-line cap.

use super::row_pens::PensSlot;
use super::*;
use crate::text::{with_pen_shaper, PenRun, PenShaper};

/// A single visual line produced by [`wrap_text_indexed`].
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

/// Wrap `text` at `max_width` and return the visual lines along with
/// byte-offset ranges back into the source.  Explicit `\n` always
/// produces a line break; between newlines, word-boundary soft wraps
/// keep each visual line ≤ `max_width`.  An empty source still returns
/// one empty line (so the cursor has somewhere to sit).
///
/// Each paragraph (source line) wraps on its own ([`wrap_paragraph`]), so
/// the incremental re-wrap in `wrap_cache.rs` re-wraps only the source lines
/// an edit touched and gets exactly the rows this function would.
pub(super) fn wrap_text_indexed(
    font: &Arc<Font>,
    text: &str,
    font_size: f64,
    max_width: f64,
) -> Vec<WrappedLine> {
    let mut out: Vec<WrappedLine> = Vec::new();
    let mut scratch = PenRun::default();
    with_pen_shaper(font, font_size, |shaper| {
        let mut para_start = 0usize;
        for para in split_keep_newlines(text) {
            let para_abs_end = para_start + para.len();
            let had_newline = text.as_bytes().get(para_abs_end) == Some(&b'\n');
            wrap_paragraph(
                para,
                para_start,
                had_newline,
                max_width,
                shaper,
                &mut scratch,
                &mut out,
            );
            para_start = if had_newline {
                para_abs_end + 1
            } else {
                para_abs_end
            };
        }
    });
    if out.is_empty() {
        out.push(WrappedLine {
            start: 0,
            end: 0,
            text: String::new(),
            hard_break: false,
            pens: PensSlot::default(),
        });
    }
    out
}

/// Wrap one paragraph `para` (a source line without its `'\n'`) that starts
/// at byte `para_abs_start` of the text, appending its visual lines to `out`.
/// `hard_break` marks the last of them as ending at a `'\n'` (every source
/// line but the text's last).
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
    para_abs_start: usize,
    hard_break: bool,
    max_width: f64,
    shaper: &mut PenShaper,
    scratch: &mut PenRun,
    out: &mut Vec<WrappedLine>,
) {
    let first_row = out.len();
    let fits_whole =
        para.is_empty() || max_width.is_infinite() || shaper.surely_fits(para, max_width) || {
            shaper.pen_positions(para, scratch);
            scratch.x[para.len()] <= max_width
        };
    if fits_whole {
        // One line: the paragraph as is, trailing whitespace trimmed from the
        // painted text as the wrapping loop below trims it.
        out.push(WrappedLine {
            start: para_abs_start,
            end: para_abs_start + para.len(),
            text: para.trim_end().to_string(),
            hard_break,
            pens: PensSlot::default(),
        });
        return;
    }
    let pens = WholeRun(&*scratch);
    let mut cursor = 0usize; // byte offset within `para`
    while cursor < para.len() {
        let Some(row) = next_row(para, cursor, max_width, &pens) else {
            break; // a whole run always answers
        };
        out.push(WrappedLine {
            start: para_abs_start + cursor,
            end: para_abs_start + row.break_at,
            text: para[cursor..row.break_at].trim_end().to_string(),
            hard_break: false,
            pens: PensSlot::default(),
        });
        cursor = row.next_start;
    }
    // Mark the paragraph's last visual line as ending with a hard
    // break if the source had a newline after it.
    if hard_break && out.len() > first_row {
        if let Some(last) = out.last_mut() {
            last.hard_break = true;
        }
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

/// Iterator over paragraph chunks — everything between `\n` boundaries
/// (newline is NOT included in the yielded chunk, but the caller can
/// detect its presence by comparing chunk byte-ranges to the source).
fn split_keep_newlines(text: &str) -> impl Iterator<Item = &str> + '_ {
    // `split('\n')` already gives the right semantics: consecutive \n's
    // yield empty strings so cursor can sit on blank lines, and a
    // trailing \n produces a final empty string (a blank final line).
    text.split('\n')
}
