//! Where the char boundaries of a [`TextArea`] row sit, from the pens of the
//! row as it is painted: the caret, a selection edge, the input-method area,
//! a click, a vertical caret move and the colour segments of a highlighted
//! row all place a boundary at the same x, so a click at the painted x of a
//! boundary lands on it and the caret is drawn where the glyph after it is.
//!
//! The x of a boundary is its pen in one shaping of the whole row under the
//! row's shaping hints ([`TextShapeHints::of_text`]): the summed advance of
//! every glyph whose cluster starts before it, kerning and contextual forms
//! across it included, which is where a drawing of the whole row
//! (`fill_text`) puts the glyph after it. Inside a cluster (a ligature, a
//! letter and its accents) there is no glyph edge, and the boundaries split
//! the cluster's advance evenly by character ([`boundary_pen`]).
//!
//! A short row is shaped whole, once per text: the pens of the rows asked
//! about are kept in a small per-thread cache ([`with_short_run`]), so the
//! caret, the selection and a highlighted row's paint do not shape a row
//! every frame. A long row (`long_row.rs`) takes its pens from its
//! checkpoints and the shaping of a window around the boundary
//! (`row_pens.rs`), so a click or a key in a megabyte line costs a window.
//! Bytes past a row's text (the trailing whitespace its text leaves out)
//! are placed at the measure of the text through them
//! ([`TextArea::row_prefix_x`]).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use super::long_row::long_pens;
use super::rows::RowRef;
use super::wrap_resume::SHAPE_CONTEXT;
use super::*;
use crate::text::{with_pen_shaper, PenRun, TextShapeHints};

/// The pen of char boundary `i` of `text`, shaped into `run`: the pen of the
/// cluster starting there, or, inside a cluster, the pen of its start plus
/// an even share per character of the cluster's advance (see the module
/// header).
pub(super) fn boundary_pen(text: &str, run: &PenRun, i: usize) -> f64 {
    if run.cluster_start.get(i).copied().unwrap_or(true) {
        return run.x.get(i).copied().unwrap_or_default();
    }
    let c = (0..i)
        .rev()
        .find(|&b| run.cluster_start.get(b).copied().unwrap_or(false))
        .unwrap_or(0);
    let n = run.next_cluster(i);
    let chars = |a: usize, b: usize| text.get(a..b).map_or(0, |s| s.chars().count());
    let (before, all) = (chars(c, i), chars(c, n).max(1));
    let (xc, xn) = (run.x[c], run.x[n]);
    xc + (xn - xc) * before as f64 / all as f64
}

/// The char boundary of `text` in `lo..=hi` whose pen ([`boundary_pen`],
/// plus `origin`) is nearest `x`, the first of equals, with its pen.
pub(super) fn nearest_in(
    text: &str,
    run: &PenRun,
    (lo, hi): (usize, usize),
    origin: f64,
    x: f64,
) -> (usize, f64) {
    let mut best = (lo, origin + boundary_pen(text, run, lo));
    let mut best_d = (best.1 - x).abs();
    let ends = text.get(lo..hi).unwrap_or("").char_indices().skip(1);
    for b in ends.map(|(i, _)| lo + i).chain(std::iter::once(hi)) {
        let pen = origin + boundary_pen(text, run, b);
        let d = (pen - x).abs();
        if d < best_d {
            (best, best_d) = ((b, pen), d);
        }
    }
    best
}

/// One short row shaped whole: its hints and its pens.
pub(super) struct ShortRun {
    pub(super) hints: TextShapeHints,
    pub(super) run: PenRun,
}

/// Font, size, tabular digits and letter-spacing interval of a shaping.
type RunKey = (u64, u64, bool, u64);

/// The pens of short rows asked about, by font and text (see the module
/// header), and the bytes of text they hold.
#[derive(Default)]
struct RunCache {
    rows: HashMap<RunKey, HashMap<Box<str>, Rc<ShortRun>>>,
    bytes: usize,
}

/// Text bytes [`RunCache`] holds before it is emptied; a row longer than
/// this (a long right-to-left line, measured whole) is shaped every time.
const CACHED_BYTES: usize = 1 << 20;

thread_local! {
    static SHORT_RUNS: RefCell<RunCache> = RefCell::new(RunCache::default());
}

#[cfg(test)]
thread_local! {
    /// Short rows shaped by [`with_short_run`] on this thread (tests).
    static SHORT_SHAPINGS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Short rows [`with_short_run`] shaped on this thread (tests only).
#[cfg(test)]
pub(super) fn short_shapings() -> u64 {
    SHORT_SHAPINGS.with(std::cell::Cell::get)
}

/// Run `f` on the hints and pens of `text`, a row measured whole, in `font`
/// at `size`, shaped once and kept (see the module header).
pub(super) fn with_short_run<R>(
    font: &Font,
    size: f64,
    text: &str,
    f: impl FnOnce(&ShortRun) -> R,
) -> R {
    let interval = crate::font_settings::current_interval();
    let key = (
        font.shape_id(),
        size.to_bits(),
        font.tabular_digits(),
        interval.to_bits(),
    );
    let found = SHORT_RUNS.with(|c| {
        c.borrow()
            .rows
            .get(&key)
            .and_then(|rows| rows.get(text))
            .cloned()
    });
    if let Some(found) = found {
        return f(&found);
    }
    #[cfg(test)]
    SHORT_SHAPINGS.with(|c| c.set(c.get() + 1));
    let hints = TextShapeHints::of_text(text);
    let mut run = PenRun::default();
    with_pen_shaper(font, size, |s| s.pen_positions_with(text, &hints, &mut run));
    let made = Rc::new(ShortRun { hints, run });
    if text.len() <= CACHED_BYTES {
        SHORT_RUNS.with(|c| {
            let mut c = c.borrow_mut();
            if c.bytes + text.len() > CACHED_BYTES {
                *c = RunCache::default();
            }
            c.bytes += text.len();
            c.rows
                .entry(key)
                .or_default()
                .insert(text.into(), Rc::clone(&made));
        });
    }
    f(&made)
}

impl TextArea {
    /// The x of the caret before the byte `seg` ends at, from `line`'s
    /// start: `seg` is the row's source from its start to that byte, its
    /// text up to it or on into the trailing whitespace its text leaves
    /// out. Where the row is painted (see the module header).
    pub(super) fn row_caret_x(&self, line: &RowRef<'_>, seg: &str) -> f64 {
        let (text, col) = (line.text, seg.len());
        if col > text.len() || !text.is_char_boundary(col) {
            return self.row_prefix_x(line, seg);
        }
        match long_pens(line) {
            Some(pens) => {
                // A `seg` that is not the row's text about the boundary (a
                // row older than the text, asked before the next layout) is
                // measured as the text it is.
                let near = col.saturating_sub(SHAPE_CONTEXT)..col;
                if seg.as_bytes().get(near.clone()) != text.as_bytes().get(near) {
                    return self.row_prefix_x(line, seg);
                }
                with_pen_shaper(&self.font, self.font_size, |s| {
                    pens.with(|p| p.pen_x(text, col, s))
                })
            }
            None if text.as_bytes().get(..col) != Some(seg.as_bytes()) => {
                self.row_prefix_x(line, seg)
            }
            None => with_short_run(&self.font, self.font_size, text, |r| {
                boundary_pen(text, &r.run, col)
            }),
        }
    }

    /// The char boundary of `line`'s text (a byte offset into it) whose x
    /// ([`row_caret_x`](Self::row_caret_x)) is nearest `rel_x` from the
    /// row's start; the first of equals. A click (`byte_offset_at`) and a
    /// vertical caret move (`move_lines`) place the caret with it.
    pub(super) fn row_nearest_boundary(&self, line: &RowRef<'_>, rel_x: f64) -> usize {
        let text = line.text;
        if let Some(pens) = long_pens(line) {
            return with_pen_shaper(&self.font, self.font_size, |s| {
                pens.with(|p| p.nearest_boundary(text, rel_x, s))
            });
        }
        with_short_run(&self.font, self.font_size, text, |r| {
            nearest_in(text, &r.run, (0, text.len()), 0.0, rel_x).0
        })
    }
}
