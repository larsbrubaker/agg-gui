//! A syntax highlighter for [`TextArea`] that carries state from one source
//! line to the next, so constructs that span lines (block comments, raw and
//! triple-quoted strings, fenced code) colour every line they cover.
//!
//! [`StatefulHighlighter`] is the public trait; [`TextArea::with_stateful_highlighter`]
//! installs one. The widget keeps the entry state of a line every few dozen
//! lines, and the spans of the painted lines, in a cache (`highlight_cache.rs`)
//! and, at each `layout`, brings it up to the text through the last row the
//! band paints ([`TextArea::refresh_highlight`]). The source lines it re-highlighted become
//! a visual-row range (`highlight_change`) that `plan_dirty_strip` (`band.rs`)
//! folds into the strip it repaints, so a `/*` typed above recolours the rows
//! below it in the same frame. Painting reads the cached spans and cuts them to
//! each wrapped row ([`TextArea::row_spans`], called from `muted.rs`).
//!
//! The per-row closure of [`TextArea::with_highlighter`] is unchanged and
//! uncached: it may read state outside the area (the colour it returns can
//! change without the text changing), which a cache would hide.

use super::highlight_cache::StateCache;
use super::*;
use crate::color::Color;

/// One coloured run `(start_byte, end_byte, color)`, relative to its line.
pub type HighlightSpan = (usize, usize, Color);

/// A line highlighter that carries state between source lines.
///
/// The widget calls [`highlight_line`](Self::highlight_line) once per source
/// line (text between `'\n'`s, never a wrapped row) it paints, in order from
/// the top, handing each line the state the line above it left; a line it
/// walks past without painting it (every line above the view, on a jump to
/// the end of a long file) goes through [`next_state`](Self::next_state)
/// instead. Both must be pure functions of the line and the state: the
/// result is cached and reused until the line's text or its entry state
/// changes. Colours that follow the theme are fine (the cache is dropped
/// when the visuals change); for any other outside input, bump
/// [`revision`](Self::revision).
pub trait StatefulHighlighter: 'static {
    /// What a line hands the next one, such as "inside a block comment,
    /// nested twice". `Default` is the state the first line starts in. Keep it
    /// small: the cache compares it to decide where an edit's effect stops.
    type State: Clone + PartialEq + Default + 'static;

    /// The coloured runs of `line` (byte ranges relative to it; bytes not
    /// covered paint in the ambient text colour) and the state it leaves for
    /// the next line.
    fn highlight_line(
        &self,
        line: &str,
        state_in: &Self::State,
    ) -> (Vec<HighlightSpan>, Self::State);

    /// The state `line`, entered in `state_in`, leaves for the next line:
    /// what [`highlight_line`](Self::highlight_line) returns with its spans,
    /// and it must be exactly that. The widget calls it for the lines it
    /// walks past without painting them, so a jump to the end of a 100 MB
    /// file makes no spans for the lines above the view.
    ///
    /// The default calls `highlight_line` and drops the spans. A highlighter
    /// that can follow the state without making spans (no keyword lookups,
    /// colours or allocations) overrides it with that faster scan, and a
    /// highlighter that wraps another one forwards it as it forwards
    /// `highlight_line`, or the wrapped one's scan goes unused.
    fn next_state(&self, line: &str, state_in: &Self::State) -> Self::State {
        self.highlight_line(line, state_in).1
    }

    /// A number that changes whenever something outside the text changes the
    /// highlighting (a setting, a language switch); a change re-highlights
    /// every line. The default never changes.
    ///
    /// An area rebuilt on the same `TextAreaHistory` takes over the cached
    /// highlighting of the area before it when its highlighter is of the same
    /// type with the same revision (`layout_park.rs`). So instances of one
    /// type that highlight differently, such as one per language, must each
    /// report a different revision.
    fn revision(&self) -> u64 {
        0
    }
}

/// Source lines past the last painted row to highlight too, so a row that
/// scrolls in with the next wheel notch is ready.
const LOOKAHEAD_LINES: usize = 8;

impl TextArea {
    /// Install a highlighter that carries state between lines (see
    /// [`StatefulHighlighter`]). Replaces any [`with_highlighter`](Self::with_highlighter)
    /// closure.
    pub fn with_stateful_highlighter(mut self, highlighter: impl StatefulHighlighter) -> Self {
        self.highlighter = None;
        self.stateful = Some(Box::new(StateCache::new(highlighter)));
        self
    }

    /// Install a per-visual-line closure highlighter (see [`LineHighlighter`]).
    /// Replaces any [`with_stateful_highlighter`](Self::with_stateful_highlighter).
    pub fn with_highlighter(
        mut self,
        cb: impl Fn(&str) -> Vec<(usize, usize, crate::color::Color)> + 'static,
    ) -> Self {
        self.stateful = None;
        self.highlighter = Some(Rc::new(cb));
        self
    }

    /// The first and last wrapped rows the next raster paints: the band (or
    /// the inner rect without one), clamped to the text.
    fn painted_rows(&self) -> (usize, usize) {
        let n = self.row_count();
        if n == 0 || self.cached_line_h <= 0.0 {
            return (0, 0);
        }
        let (clip_lo, clip_hi) = self.band_clip_y();
        let offset = if self.band.active {
            self.band.anchor
        } else {
            self.vbar.offset
        };
        let top = self.bounds.height - self.padding - self.v_align_shift() + offset;
        let last = ((top - clip_lo) / self.cached_line_h).ceil().max(0.0) as usize;
        let first = ((top - clip_hi) / self.cached_line_h).floor().max(0.0) as usize;
        let last = last.min(n - 1);
        (first.min(last), last)
    }

    /// Bring the stateful highlighter's cache up to the text through the last
    /// painted row, keeping spans for the painted lines only, and record the
    /// rows it recoloured in `highlight_change`. Called from `layout` once
    /// the wrap, scroll and band are settled.
    pub(super) fn refresh_highlight(&mut self) {
        self.highlight_change = None;
        let (first_row, last_row) = self.painted_rows();
        let Some(engine) = self.stateful.as_mut() else {
            return;
        };
        // The engine follows the wrap's line index edit by edit
        // (`refresh_wrap`); one installed after the index was built starts
        // from scratch at its size.
        let index = self.wrap_cache.index();
        if engine.line_count() != index.line_count() {
            engine.reset(index.line_count());
        }
        engine.check_made_under();
        let first = index.line_of_row(first_row);
        let upto = index.line_of_row(last_row) + LOOKAHEAD_LINES;
        let st = self.edit.borrow();
        let changed = engine.highlight_through(&index, &st.text, (first, upto));
        drop(st);
        self.highlight_change = changed.map(|(a, b)| self.rows_of_source_lines(a, b));
    }

    /// The inclusive wrapped-row range showing source lines `first..=last`.
    fn rows_of_source_lines(&self, first: usize, last: usize) -> (usize, usize) {
        if self.stateful.is_none() {
            return (0, 0);
        }
        let index = self.wrap_cache.index();
        let a = index.first_row_of_line(first);
        let b = index.first_row_of_line(last + 1).saturating_sub(1);
        let n = index.row_count().saturating_sub(1);
        (a.min(n), b.max(a).min(n))
    }

    /// The stateful highlighter's spans for one wrapped row, relative to the
    /// row's text; `None` without a stateful highlighter or before its line is
    /// highlighted.
    pub(super) fn row_spans(&self, row: &RowRef<'_>) -> Option<Vec<HighlightSpan>> {
        let engine = self.stateful.as_ref()?;
        let index = self.wrap_cache.index();
        let line = index.line_of(row.start);
        let (spans, ordered) = engine.spans_ordered(line)?;
        let off = row.start - index.line_start(line);
        let end = off + row.text.len();
        // Spans in order and apart that meet the row are a run of them, found
        // by binary search: a megabyte line has hundreds of thousands, and
        // every painted row of it would otherwise look at each.
        let spans = if ordered {
            let first = spans.partition_point(|s| s.1 <= off);
            let past = first + spans[first..].partition_point(|s| s.0 < end);
            &spans[first..past]
        } else {
            spans
        };
        Some(
            spans
                .iter()
                .filter_map(|&(s, e, color)| {
                    let (s, e) = (s.max(off), e.min(end));
                    (s < e).then(|| (s - off, e - off, color))
                })
                .collect(),
        )
    }

    /// The stateful highlighter's revision, for the cache signature (`0`
    /// without one).
    pub(super) fn highlight_revision(&self) -> u64 {
        self.stateful.as_ref().map_or(0, |e| e.revision())
    }
}
