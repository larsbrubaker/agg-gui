//! Wrapping only what is seen: a [`TextArea`](super::TextArea)'s word wrap
//! (`wrap_cache.rs`) wraps the lines in and around the view and the caret's,
//! and gives every other line an estimate of its rows.
//!
//! A whole-text wrap (a text opened or set, a new width or font) and the
//! lines a large paste brings in go through [`wrap_lazily`]: a line that
//! surely fits ([`PenShaper::surely_fits`]) is one row; a line the font's
//! one-advance fast path measures ([`PenShaper::uniform_step`], ASCII in a
//! monospaced code font) is wrapped for real, which costs no shaping and is
//! exact; any other line, which would be shaped, gets an estimate from its
//! length in characters and the font's average advance, and is marked not
//! wrapped (`line_tree.rs`). So opening a 100 MB file shapes nothing beyond
//! what is shown, and the row count of monospaced ASCII is exact from the
//! start.
//!
//! The area wraps the estimated lines for real ([`WrapCache::resolve_lines`])
//! before it reads their rows for anything it shows or measures: in every
//! layout, the lines of the rows in view and a margin of a view and a half
//! above and below it, which covers the over-scan band (`band.rs`) and a
//! PageUp or PageDown ([`TextArea::resolve_view`]), and the lines around the
//! caret's ([`TextArea::resolve_around_caret`]), so the caret paint, the
//! input-method area and `insert_bar_position`, which read the caret's row
//! without resolving it, see its real rows after any layout; and before a
//! key reads the caret's row, and again once the caret has moved, the lines
//! around it ([`TextArea::resolve_for_caret`]), so ArrowUp and ArrowDown,
//! PageUp and PageDown, and Home and End on a wrapped row move over real
//! rows wherever the view is. A line whose estimate was wrong changes the row count: the
//! row at the top of the view keeps its line (the scroll offset moves by the
//! rows gained or lost above it), unless the view was at the end, which it
//! stays at, so the last row stays at the bottom; and the band is painted
//! afresh.
//!
//! Which answers are estimates: the row count, the content height and the
//! scroll bar, and the row of a line (or the line of a row) past lines not
//! wrapped yet. Rows and lines map onto each other consistently either way
//! (a row past estimated lines belongs to exactly one line, the one the view
//! shows there once it is scrolled to), so scrolling to a line's first row,
//! Ctrl+End, PageDown and Go to Line land on the right line; the lines in
//! view, and so their rows and the gutter's numbers for them, are exact.
//!
//! The height a large text needs for a tight fit is counted the same way
//! ([`estimate_rows`]), so measuring it shapes nothing either.

use std::ops::Range;
use std::sync::Arc;

use super::band::PendingRepaint;
use super::line_tree::{LineEntry, LineRows};
use super::wrap::{line_rows, wrap_paragraph};
use super::wrap_cache::WrapCache;
use super::TextArea;
use crate::text::{with_pen_shaper, Font, PenRun, PenShaper};

/// Text measured once per whole-text wrap for the average advance an
/// estimate uses ([`Estimator`]).
const SAMPLE: &str = "the quick brown fox jumps over the lazy dog THE QUICK BROWN FOX 0123456789";

/// The font's average advance, measured at the first line that needs an
/// estimate, for one whole-text wrap.
#[derive(Default)]
pub(super) struct Estimator {
    average: Option<f64>,
}

impl Estimator {
    /// The rows `para` is estimated to wrap into at `max_width`: its
    /// characters times the average advance, over the width (one at least).
    fn rows(&mut self, para: &str, max_width: f64, shaper: &mut PenShaper) -> usize {
        let average = *self
            .average
            .get_or_insert_with(|| shaper.advance(SAMPLE) / SAMPLE.len() as f64);
        let width = para.chars().count() as f64 * average;
        (width / max_width.max(1.0)).ceil().max(1.0) as usize
    }
}

/// How a line is taken into the index when it need not be wrapped now (see
/// the module header): its rows, or [`LineRows::estimate`] of them.
pub(super) fn wrap_lazily(
    para: &str,
    max_width: f64,
    shaper: &mut PenShaper,
    scratch: &mut PenRun,
    estimator: &mut Estimator,
) -> Option<Box<LineRows>> {
    let exact = para.is_empty()
        || max_width.is_infinite()
        || shaper.surely_fits(para, max_width)
        || shaper.uniform_step(para).is_some();
    if exact {
        let mut rows = Vec::new();
        wrap_paragraph(para, max_width, shaper, scratch, &mut rows);
        return line_rows(para, rows);
    }
    Some(LineRows::estimate(estimator.rows(para, max_width, shaper)))
}

/// How many rows `text` wraps into at `max_width`, each line taken as
/// [`wrap_lazily`] takes it: counted for real where that costs no shaping,
/// estimated elsewhere. The height a large text needs, measured without
/// shaping it (`TextArea::measure_min_height`, `widget_impl.rs`).
pub(super) fn estimate_rows(font: &Arc<Font>, text: &str, font_size: f64, max_width: f64) -> usize {
    let mut scratch = PenRun::default();
    let mut estimator = Estimator::default();
    with_pen_shaper(font, font_size, |shaper| {
        text.split('\n')
            .map(|para| {
                let rows = wrap_lazily(para, max_width, shaper, &mut scratch, &mut estimator);
                LineEntry::new(para.len(), rows).row_count()
            })
            .sum()
    })
}

/// What [`WrapCache::resolve_lines`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Resolved {
    /// Lines wrapped for real.
    pub(super) lines: usize,
    /// Whether any of them made another number of rows than estimated.
    pub(super) count_changed: bool,
}

impl WrapCache {
    /// Wrap the lines of `lines` that are not wrapped yet, in `text` (the
    /// buffer at content epoch `epoch`), at the width and size the index was
    /// last wrapped at. Nothing is done when the index holds another text.
    pub(super) fn resolve_lines(
        &mut self,
        font: &Arc<Font>,
        text: &str,
        epoch: u64,
        lines: Range<usize>,
    ) -> Resolved {
        let Some((max_width, font_size)) = self.wrapped_at() else {
            return Resolved::default();
        };
        let index_rc = self.shared_index().upgrade();
        let Some(index_rc) = index_rc else {
            return Resolved::default();
        };
        let mut index = index_rc.borrow_mut();
        if index.epoch() != Some(epoch) || index.text_len() != text.len() {
            return Resolved::default();
        }
        let pending = index.estimated_lines(lines);
        if pending.is_empty() {
            return Resolved::default();
        }
        let mut done = Resolved::default();
        let scratch = self.scratch_mut();
        with_pen_shaper(font, font_size, |shaper| {
            for (line, start, end) in pending {
                let para = text.get(start..end).unwrap_or("");
                let mut rows = Vec::new();
                wrap_paragraph(para, max_width, shaper, scratch, &mut rows);
                if let Some((before, after)) = index.resolve(line, line_rows(para, rows)) {
                    done.lines += 1;
                    done.count_changed |= before != after;
                }
            }
        });
        done
    }
}

impl TextArea {
    /// Wrap the lines in `lines` that are not wrapped yet, keeping the line
    /// at the top of the view where it is, or the view at the end when it
    /// was there (see the module header). Returns whether any line was
    /// wrapped.
    fn resolve_lines_anchored(&mut self, lines: Range<usize>) -> bool {
        let line_h = self.cached_line_h;
        let offset = self.vbar.offset;
        // Within the half pixel the offset is rounded by, as the scroll
        // bar's `at_end` allows.
        let at_end = offset >= self.max_scroll_y() - 0.5;
        let top_row = (offset / line_h).floor().max(0.0) as usize;
        let (anchor_line, in_line) = {
            let index = self.wrap_cache.index();
            let line = index.line_of_row(top_row);
            (line, top_row.saturating_sub(index.first_row_of_line(line)))
        };
        let frac = offset - top_row as f64 * line_h;
        let st = self.edit.borrow();
        let done = self
            .wrap_cache
            .resolve_lines(&self.font, &st.text, st.epoch, lines);
        drop(st);
        if done.count_changed {
            let top = {
                let index = self.wrap_cache.index();
                let first = index.first_row_of_line(anchor_line);
                let rows = index.first_row_of_line(anchor_line + 1) - first;
                first + in_line.min(rows.saturating_sub(1))
            };
            self.vbar.offset = if at_end {
                // Scrolled to the end, it stays there: the last row at the
                // bottom, whatever the rows above it came to.
                self.settled_offset(self.max_scroll_y())
            } else {
                // The offset lands on a whole pixel (`sync_scroll` rounds
                // it), inside the anchored row, so the row at the top stays.
                let lo = (top as f64 * line_h).ceil();
                let hi = ((top + 1) as f64 * line_h).ceil() - 1.0;
                (top as f64 * line_h + frac).round().clamp(lo, hi.max(lo))
            };
            // The rows moved under the band: paint it afresh, planned anew.
            self.pending_repaint = PendingRepaint::Full;
            self.band.active = false;
            self.sync_scroll();
            self.publish_scroll_rows();
        }
        done.lines > 0
    }

    /// Wrap the lines of the rows in view and a view and a half above and
    /// below it that are not wrapped yet (see the module header). Each round
    /// may bring other lines into that range (estimates too high), so it
    /// repeats until none is left there.
    pub(super) fn resolve_view(&mut self) {
        let line_h = self.cached_line_h;
        if !self.word_wrap || line_h <= 0.0 {
            return;
        }
        let view = (self.inner_height() / line_h).ceil() as usize + 1;
        let margin = view + view / 2 + 1;
        for _ in 0..64 {
            let top = (self.vbar.offset / line_h).floor().max(0.0) as usize;
            let lines = {
                let index = self.wrap_cache.index();
                let first = index.line_of_row(top.saturating_sub(margin));
                let last = index.line_of_row(top + view + margin);
                first..last + 1
            };
            if !self.resolve_lines_anchored(lines) {
                break;
            }
        }
    }

    /// Wrap every line not wrapped yet, as scrolling over the whole text
    /// would (tests: the rows to compare with a whole wrap).
    #[cfg(test)]
    pub(super) fn wrap_everything(&mut self) {
        let st = self.edit.borrow();
        self.wrap_cache
            .resolve_lines(&self.font, &st.text, st.epoch, 0..usize::MAX);
    }

    /// Bring the rows a caret query reads up to date: the wrap made for the
    /// current text and width, and the lines around the caret's wrapped for
    /// real ([`resolve_around_caret`](Self::resolve_around_caret)). Every
    /// query that maps the caret to a row and moves it by rows calls this
    /// first (`move_lines`, the visual line's start and end in
    /// `edit_ops.rs`), as does the scroll to the caret after it moved
    /// ([`ensure_cursor_visible`](Self::ensure_cursor_visible)): a line the
    /// caret is on may be estimated while the view is elsewhere (a text
    /// opened with the caret at its end, a width change), and its estimated
    /// rows are not the ones the move would land on.
    pub(super) fn resolve_for_caret(&mut self) {
        let inner_w = self.inner_width();
        self.refresh_wrap(inner_w);
        self.resolve_around_caret();
    }

    /// Wrap the lines around the caret's, a view's worth of lines on each
    /// side, that are not wrapped yet: the caret's row and the rows a caret
    /// move or a scroll to it reads are then exact. A move by up to a page
    /// of rows stays inside them, every line being a row at least. Every
    /// layout calls it, after [`resolve_view`](Self::resolve_view), for the
    /// readers of the caret's row that take `&self` (the module header); a
    /// range already wrapped costs a walk over its lines' entries.
    pub(super) fn resolve_around_caret(&mut self) {
        let line_h = self.cached_line_h;
        if !self.word_wrap || line_h <= 0.0 {
            return;
        }
        let view = (self.inner_height() / line_h).ceil() as usize + 1;
        let cursor = self.edit.borrow().cursor;
        let line = self.wrap_cache.index().line_of(cursor);
        self.resolve_lines_anchored(line.saturating_sub(view)..line + view + 1);
    }
}
