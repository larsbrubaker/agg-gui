//! Syntax-highlight segmentation and painting for [`TextArea`].
//!
//! A caller-supplied highlighter (see `TextArea::with_highlighter`) hands back
//! coloured byte spans for a line of text. Those spans are advisory: they may
//! overlap, arrive out of order, run past the end of the line, or land mid-UTF-8.
//! Painting them naively — the ambient text first, then each span on top — draws
//! highlighted glyphs twice, and the second alpha pass thickens their fringes.
//!
//! This module turns the advisory spans into a *partition* of the line
//! ([`segment_highlight`]) and paints that partition ([`TextArea::paint_highlighted_line`]),
//! so the AA text path in `widget_impl`'s `paint` fills every glyph exactly once.
//! The segmentation is pure and side-effect free so it can be unit-tested in
//! isolation (`segment_highlight_tests`).

use super::row_x::{boundary_pen, with_short_run};
use super::*;
use crate::color::Color;
use crate::text::{TextDirection, TextShapeHints};

/// Split a highlighted line into gap-free, non-overlapping colour segments
/// covering `[0, text.len())` exactly once.
///
/// Bytes covered by a valid span take that span's colour; every uncovered
/// gap takes `base_color`. This is the segmentation the AA text path needs:
/// each glyph is emitted by exactly one segment, so highlighted tokens never
/// accumulate a second alpha pass on their fringes (which made them look
/// subtly bolder) and no fill work is duplicated.
///
/// Spans are validated defensively — reversed, out-of-range, or
/// non-char-boundary spans are dropped. Spans are processed in start order
/// and the first span to cover a byte wins any overlap, so the output stays
/// strictly non-overlapping even if a highlighter hands back sloppy ranges.
pub(crate) fn segment_highlight(
    text: &str,
    spans: &[(usize, usize, Color)],
    base_color: Color,
) -> Vec<(usize, usize, Color)> {
    let len = text.len();
    let mut valid: Vec<(usize, usize, Color)> = spans
        .iter()
        .copied()
        .filter(|&(s, e, _)| {
            s < e && e <= len && text.is_char_boundary(s) && text.is_char_boundary(e)
        })
        .collect();
    valid.sort_by_key(|&(s, _, _)| s);

    let mut out: Vec<(usize, usize, Color)> = Vec::new();
    let mut pos = 0usize;
    for (s, e, color) in valid {
        if e <= pos {
            // Fully behind already-emitted output — first span won this byte.
            continue;
        }
        // Clamp a partially overlapping start up to the emitted frontier.
        let s = s.max(pos);
        if s > pos {
            out.push((pos, s, base_color)); // uncovered gap
        }
        out.push((s, e, color));
        pos = e;
    }
    if pos < len {
        out.push((pos, len, base_color));
    }
    out
}

impl TextArea {
    /// Paint one wrapped line as gap-free, non-overlapping colour segments so
    /// every glyph is filled exactly once (see [`segment_highlight`]). Byte
    /// offsets in `spans` are relative to `text`. `visible_x` is the
    /// horizontal extent of the clip, in the coordinates of `x0`.
    ///
    /// A segment starting at byte `s` is drawn at `x0` plus the pen of `s` in
    /// one shaping of the whole line (`row_x.rs`), where a drawing of the
    /// whole line puts that glyph and where the caret and the selection put
    /// that byte, so a kern pair or contextual form split by a colour
    /// boundary keeps its place. The line is shaped once, under its own
    /// script and direction ([`TextShapeHints::of_text`](crate::text::TextShapeHints::of_text)),
    /// and kept (`row_x.rs`), so a paint does not shape it again; every
    /// segment of a left-to-right line is drawn with those hints, so one
    /// that starts in another script than the line is shaped as the whole
    /// line shapes it. A right-to-left line's segments are each shaped on
    /// their own until there is a bidi pass, so a Latin or digit run in it
    /// reads left to right rather than mirrored; they start at the line's
    /// pens all the same, which for that line are the advance of the text
    /// before them, where the caret and a click put that byte.
    ///
    /// Segments wholly left of `visible_x` are not drawn, and the walk stops
    /// at the first segment past its right edge. A font size of slack on
    /// either side keeps the ink that overhangs a glyph's advance (italic,
    /// wide bearings) of a segment just out of view.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_highlighted_line(
        &self,
        ctx: &mut dyn DrawCtx,
        text: &str,
        spans: &[(usize, usize, Color)],
        x0: f64,
        baseline_y: f64,
        base_color: Color,
        visible_x: (f64, f64),
    ) {
        let slack = self.font_size.abs();
        let (left, right) = (visible_x.0 - slack, visible_x.1 + slack);
        let segments = segment_highlight(text, spans, base_color);
        with_short_run(&self.font, self.font_size, text, |row| {
            let pen = |b: usize| x0 + boundary_pen(text, &row.run, b);
            // There is no bidi pass yet: a right-to-left line's segments are
            // each shaped as they are on their own, so its Latin and digit
            // runs read left to right instead of mirrored under the line's
            // direction. They still start at the line's pens, as the caret
            // and a click place their first bytes.
            let hints = if row.hints.direction == Some(TextDirection::RightToLeft) {
                TextShapeHints::default()
            } else {
                row.hints
            };
            for &(s, e, color) in &segments {
                if pen(e) < left {
                    continue;
                }
                let at = pen(s);
                if at > right {
                    break;
                }
                ctx.set_fill_color(color);
                ctx.fill_text_with(&text[s..e], at, baseline_y, &hints);
            }
        });
    }
}
