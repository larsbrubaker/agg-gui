//! Measuring and painting rows of a [`TextArea`] by how long they are: a row
//! shorter than [`LONG_ROW`] is measured whole, as text always was, and a
//! long one (an unwrapped line of minified JSON or a log) through its pen
//! checkpoints (`row_pens.rs`), so the caret, a selection edge, a click, an
//! alignment shift and the paint cost a window of the row rather than all
//! of it.
//!
//! Paint draws only the clusters in view (a font size of slack on either
//! side, as `paint_highlighted_line` keeps, and [`CUT_CONTEXT`] bytes more so
//! contextual forms at the edges see their neighbours): the plain text from
//! the last cluster before the view to the first after it, at the pen a drawing of
//! the whole row puts that cluster at; highlighted text as the colour
//! segments meeting that range, each at the measure of the text before it
//! (from the checkpoints), where `paint_highlighted_line` places a segment
//! of a short row. The segments come from the spans that meet the range alone when
//! the stateful highlighter's spans are in order (found by binary search,
//! `highlight_cache.rs`); otherwise from the whole row's segmentation, cut
//! to the range. Every cut is drawn with the row's shaping hints
//! ([`DrawCtx::fill_text_with`], `row_pens.rs`), so it is shaped under the
//! script and direction a drawing of the whole row takes.

use super::highlight::segment_highlight;
use super::row_pens::{PensSlot, LONG_ROW};
use super::rows::RowRef;
use super::*;
use crate::color::Color;
use crate::text::with_pen_shaper;

/// Whether `line` is measured through its pen checkpoints: it is long, and
/// its text shapes the same a window at a time (`row_pens.rs`,
/// [`shapes_by_window`](super::row_pens::shapes_by_window)); a long row of
/// right-to-left or complex-script text is measured and painted whole.
pub(super) fn is_long(line: &RowRef<'_>) -> bool {
    long_pens(line).is_some()
}

/// The pen checkpoints of `line` when it is measured through them
/// ([`is_long`]). Every row that long keeps a slot of its own (`wrap.rs`,
/// `line_rows`).
pub(super) fn long_pens<'a>(line: &RowRef<'a>) -> Option<&'a PensSlot> {
    line.pens
        .filter(|pens| line.text.len() >= LONG_ROW && pens.with(|p| p.by_window(line.text)))
}

/// Bytes a long row's drawn cut reaches past the view on either side
/// (`row_bytes_in_view`).
const CUT_CONTEXT: usize = 64;

/// The colour segments of row bytes `lo..hi`: `segments` (a partition of
/// the row, `segment_highlight`'s) cut to the range.
fn cut_segments(
    segments: &[(usize, usize, Color)],
    lo: usize,
    hi: usize,
) -> Vec<(usize, usize, Color)> {
    let first = segments.partition_point(|s| s.1 <= lo);
    segments[first..]
        .iter()
        .take_while(|s| s.0 < hi)
        .map(|&(s, e, c)| (s.max(lo), e.min(hi), c))
        .collect()
}

impl TextArea {
    /// The advance of `seg`, a prefix of `line` (its text up to some byte,
    /// or its source bytes on into the trailing whitespace its text leaves
    /// out): the x of the byte `seg` ends at, from the row's start.
    pub(super) fn row_prefix_x(&self, line: &RowRef<'_>, seg: &str) -> f64 {
        let Some(pens) = long_pens(line) else {
            return measure_advance(&self.font, seg, self.font_size);
        };
        with_pen_shaper(&self.font, self.font_size, |shaper| {
            pens.with(|p| p.prefix_x(line.text, seg, shaper))
        })
    }

    /// The advance of `line`'s text.
    pub(super) fn row_width(&self, line: &RowRef<'_>) -> f64 {
        let Some(pens) = long_pens(line) else {
            return measure_advance(&self.font, line.text, self.font_size);
        };
        with_pen_shaper(&self.font, self.font_size, |shaper| {
            pens.with(|p| p.width(line.text, shaper))
        })
    }

    /// The character boundary of `line`'s text (a byte offset into it)
    /// nearest `rel_x` from the row's start, by summing each character's
    /// own advance; the first of equals. A click (`byte_offset_at`) and a
    /// vertical caret move (`move_lines`) place the caret with it.
    pub(super) fn row_nearest_boundary(&self, line: &RowRef<'_>, rel_x: f64) -> usize {
        if let Some(pens) = long_pens(line) {
            return with_pen_shaper(&self.font, self.font_size, |shaper| {
                pens.with(|p| p.nearest_by_char_sums(line.text, rel_x, shaper))
            });
        }
        let txt = line.text;
        let mut best_byte = 0usize;
        let mut best_delta = f64::INFINITY;
        let mut acc = 0.0_f64;
        let mut prev_byte = 0usize;
        for (i, _c) in txt.char_indices().chain(std::iter::once((txt.len(), ' '))) {
            let w_here = if i > prev_byte {
                measure_advance(&self.font, &txt[prev_byte..i], self.font_size)
            } else {
                0.0
            };
            acc += w_here;
            let d = (acc - rel_x).abs();
            if d < best_delta {
                best_delta = d;
                best_byte = i;
            }
            prev_byte = i;
        }
        best_byte
    }

    /// The bytes of a long `line` drawn at `x0` that meet `visible_x` (with
    /// a font size of slack), and the cut drawn for them: `(view, cut)`,
    /// each `(first, its pen, end)`, the first a cluster start at or before
    /// the view's left edge (the cut's [`CUT_CONTEXT`] bytes before that),
    /// the end one at or past its right (the cut's that many bytes after).
    fn row_bytes_in_view(
        &self,
        line: &RowRef<'_>,
        pens: &PensSlot,
        x0: f64,
        visible_x: (f64, f64),
    ) -> ((usize, usize), (usize, f64, usize)) {
        let slack = self.font_size.abs();
        let (left, right) = (visible_x.0 - slack - x0, visible_x.1 + slack - x0);
        let text = line.text;
        with_pen_shaper(&self.font, self.font_size, |shaper| {
            pens.with(|p| {
                let first = if left > 0.0 {
                    p.cluster_at_or_before(text, left, shaper).0
                } else {
                    0
                };
                let end = p.cluster_at_or_after(text, right, shaper).max(first);
                // The cut reaches `CUT_CONTEXT` bytes past the view on either
                // side, so a contextual form at the view's edge (`calt`) sees
                // the text it sees in a drawing of the whole row.
                let (cut_first, pen) =
                    p.cluster_at_or_before_byte(text, first.saturating_sub(CUT_CONTEXT), shaper);
                let cut_end = p
                    .cluster_at_or_after_byte(text, end.saturating_add(CUT_CONTEXT), shaper)
                    .max(end);
                ((first, end), (cut_first, pen, cut_end))
            })
        })
    }

    /// Paint a long row (see the module header): `x0` is its start, the
    /// clip's sideways extent is `visible_x`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_long_row(
        &self,
        ctx: &mut dyn DrawCtx,
        line: &RowRef<'_>,
        x0: f64,
        baseline_y: f64,
        base_color: Color,
        muted_color: Color,
        visible_x: (f64, f64),
    ) {
        let text = line.text;
        let Some(pens) = long_pens(line) else {
            ctx.fill_text(text, x0, baseline_y);
            return;
        };
        let ((first, end), (cut_first, pen, cut_end)) =
            self.row_bytes_in_view(line, pens, x0, visible_x);
        let hints = pens.with(|p| p.hints(text));
        let Some(mut segments) =
            self.row_segments_in(line, muted_color, base_color, cut_first, cut_end)
        else {
            ctx.fill_text_with(&text[cut_first..cut_end], x0 + pen, baseline_y, &hints);
            return;
        };
        // Colour segments are drawn one by one, so only the two the view's
        // edges fall in take the cut's context: those wholly outside the
        // view are not drawn.
        segments.retain(|&(s, e, _)| s < end && e > first);
        // A segment starts at the measure of the text before it, as
        // `paint_highlighted_line` places it, except one cut at `cut_first`
        // inside a colour run, which starts at the pen of `cut_first`.
        let cut_inside = segments.first().is_some_and(|seg| seg.0 == cut_first)
            && !self.colour_boundary(line, cut_first);
        let starts: Vec<f64> = with_pen_shaper(&self.font, self.font_size, |shaper| {
            pens.with(|p| {
                segments
                    .iter()
                    .enumerate()
                    .map(|(i, &(s, _, _))| {
                        if i == 0 && cut_inside {
                            pen
                        } else {
                            p.prefix_x(text, &text[..s], shaper)
                        }
                    })
                    .collect()
            })
        });
        for (&(s, e, color), at) in segments.iter().zip(starts) {
            ctx.set_fill_color(color);
            ctx.fill_text_with(&text[s..e], x0 + at, baseline_y, &hints);
        }
    }

    /// Whether a colour run of `line`'s highlighting starts or ends at byte
    /// `at`, so a segment starting there is placed at the measure of the
    /// text before it.
    fn colour_boundary(&self, line: &RowRef<'_>, at: usize) -> bool {
        at == 0
            || self
                .row_segments_in(line, Color::default(), Color::default(), at - 1, at + 1)
                .is_some_and(|segs| segs.iter().any(|s| s.0 == at))
    }

    /// The colour segments of `line`'s bytes `lo..hi` (a partition of the
    /// range, colours as the whole row's segmentation gives them), or `None`
    /// when the row has no highlighting and no muted part.
    fn row_segments_in(
        &self,
        line: &RowRef<'_>,
        muted_color: Color,
        base_color: Color,
        lo: usize,
        hi: usize,
    ) -> Option<Vec<(usize, usize, Color)>> {
        if let Some(segments) = self.ordered_segments_in(line, muted_color, base_color, lo, hi) {
            return segments;
        }
        let spans = self.line_spans(line, muted_color)?;
        Some(cut_segments(
            &segment_highlight(line.text, &spans, base_color),
            lo,
            hi,
        ))
    }

    /// [`row_segments_in`](Self::row_segments_in) from the stateful
    /// highlighter's spans that meet the range, when they are in order and a
    /// muted part (if any) falls on character boundaries; `None` when the
    /// whole row's segmentation is needed instead.
    fn ordered_segments_in(
        &self,
        line: &RowRef<'_>,
        muted_color: Color,
        base_color: Color,
        lo: usize,
        hi: usize,
    ) -> Option<Option<Vec<(usize, usize, Color)>>> {
        if self.highlighter.is_some() {
            return None;
        }
        let text = line.text;
        let muted = self.muted_range().and_then(|(start, end)| {
            let a = start.max(line.start).saturating_sub(line.start);
            let b = end.min(line.end).saturating_sub(line.start).min(text.len());
            (a < b).then_some((a, b))
        });
        if muted.is_some_and(|(a, b)| !text.is_char_boundary(a) || !text.is_char_boundary(b)) {
            return None;
        }
        let mut runs: Vec<(usize, usize, Color)> = Vec::new();
        let highlighted = match self.stateful.as_ref() {
            None => false,
            Some(engine) => {
                let index = self.wrap_cache.index();
                let source = index.line_of(line.start);
                let off = line.start - index.line_start(source);
                match engine.spans_ordered(source) {
                    Some((_, false)) => return None,
                    Some((spans, true)) => {
                        let (from, to) = (off + lo, off + hi);
                        let first = spans.partition_point(|s| s.1 <= from);
                        for &(s, e, color) in spans[first..].iter().take_while(|s| s.0 < to) {
                            // Cut to the row, kept when its ends are
                            // character boundaries of it, then to the range.
                            let (s, e) = (
                                s.max(off) - off,
                                e.min(off + text.len()).saturating_sub(off),
                            );
                            if s < e && text.is_char_boundary(s) && text.is_char_boundary(e) {
                                let (s, e) = (s.max(lo), e.min(hi));
                                if s < e {
                                    runs.push((s, e, color));
                                }
                            }
                        }
                        true
                    }
                    None => false,
                }
            }
        };
        if !highlighted && muted.is_none() {
            return Some(None);
        }
        // Fill the gaps with the ambient colour, then lay the muted part over.
        let mut segments = Vec::with_capacity(runs.len() * 2 + 3);
        let mut pos = lo;
        for (s, e, color) in runs {
            if s > pos {
                segments.push((pos, s, base_color));
            }
            segments.push((s, e, color));
            pos = e;
        }
        if pos < hi {
            segments.push((pos, hi, base_color));
        }
        if let Some((a, b)) = muted {
            let (a, b) = (a.max(lo), b.min(hi));
            if a < b {
                let mut over = Vec::with_capacity(segments.len() + 2);
                for &(s, e, color) in &segments {
                    if s < a {
                        over.push((s, e.min(a), color));
                    }
                    // The muted part goes in once, at the first segment it meets.
                    let meets = s < b && e > a;
                    if meets && over.last().is_none_or(|l: &(usize, usize, Color)| l.1 <= a) {
                        over.push((a, b, muted_color));
                    }
                    if e > b {
                        over.push((s.max(b), e, color));
                    }
                }
                segments = over;
            }
        }
        Some(Some(segments))
    }
}
