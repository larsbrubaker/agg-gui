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

use super::*;
use crate::color::Color;
use crate::text::with_pen_shaper;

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
    /// A segment starting at byte `s` is drawn at `x0` plus the advance of
    /// `text[..s]`, where the caret and the selection put that byte, so a
    /// kern pair or ligature split by a colour boundary keeps its place. That
    /// advance is not measured from the line's start for every segment, which
    /// would make painting quadratic in the line's length (seconds for a 2 KB
    /// unwrapped line): the pen walks the line once, and each step measures a window
    /// from the start of the previous segment to the end of this one, minus
    /// the previous segment alone. The window holds the glyphs on both sides
    /// of the boundary, so what shaping does across it (kerning, contextual
    /// forms, a cluster) is counted as measuring the whole prefix counts it,
    /// for any effect that reaches no further back than the previous segment.
    ///
    /// Segments wholly left of `visible_x` are measured and not drawn, with a
    /// shaper that leaves the shape cache to the text on screen
    /// ([`PenShaper::advance`](crate::text::PenShaper::advance)); the walk
    /// stops at the first segment past its right edge. A font size of slack
    /// on either side keeps the ink that overhangs a glyph's advance (italic,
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
        let mut pen = SegmentPen::new(x0);
        // Walk past the segments that end left of the view.
        let mut first = 0;
        if x0 < left {
            with_pen_shaper(&self.font, self.font_size, |shaper| {
                while let Some(&(s, e, _)) = segments.get(first) {
                    let end = pen.end_of(text, e, |t| shaper.advance(t));
                    if end >= left {
                        break;
                    }
                    pen.step(text, s, e, end, |t| shaper.advance(t));
                    first += 1;
                }
            });
        }
        let measure = |t: &str| measure_advance(&self.font, t, self.font_size);
        for &(s, e, color) in segments.iter().skip(first) {
            if pen.x > right {
                break;
            }
            ctx.set_fill_color(color);
            ctx.fill_text(&text[s..e], pen.x, baseline_y);
            let end = pen.end_of(text, e, measure);
            pen.step(text, s, e, end, measure);
        }
    }
}

/// The pen of [`TextArea::paint_highlighted_line`]'s walk: where the current
/// segment starts, and the window that carries shaping context across the
/// boundary before it.
struct SegmentPen {
    /// `x0` plus the advance of the text before the current segment.
    x: f64,
    /// Start byte of the previous segment (the window's start), `0` first.
    window_start: usize,
    /// Advance of `text[window_start..s]` for the current segment's `s`.
    window_base: f64,
}

impl SegmentPen {
    fn new(x0: f64) -> Self {
        Self {
            x: x0,
            window_start: 0,
            window_base: 0.0,
        }
    }

    /// Where the segment `text[s..e]` the pen stands at ends: the pen plus
    /// the advance of the window up to `e` less the window up to `s`.
    fn end_of(&self, text: &str, e: usize, measure: impl FnOnce(&str) -> f64) -> f64 {
        self.x + measure(&text[self.window_start..e]) - self.window_base
    }

    /// Move to the next segment, which starts at `end` (from
    /// [`end_of`](Self::end_of)); the window now starts at `s`.
    fn step(
        &mut self,
        text: &str,
        s: usize,
        e: usize,
        end: f64,
        measure: impl FnOnce(&str) -> f64,
    ) {
        self.x = end;
        self.window_start = s;
        self.window_base = measure(&text[s..e]);
    }
}
