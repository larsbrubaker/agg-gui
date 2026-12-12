//! Pen checkpoints along a long row of a [`TextArea`](super::TextArea), so
//! placing the caret, a selection edge or a click inside an unwrapped
//! megabyte line (minified JSON, a log line) measures a couple of kilobytes
//! of it instead of everything before that point.
//!
//! Positions in a row are prefix measures: the caret before byte `b` sits at
//! the advance of `text[..b]` ([`measure_advance`](crate::text::measure_advance)).
//! A [`RowPens`] keeps, every [`STEP`] bytes, a mark holding that advance and
//! the *origin* of a window of [`SHAPE_CONTEXT`] bytes before it: the advance
//! of `text[..b]` less that of `text[w..b]` for the window start `w`. The
//! advance of `text[..col]` for `col` past a mark is then the mark's origin
//! plus the advance of `text[w..col]`: the glyphs of the window's first
//! bytes, shaped without what precedes them, count in both and cancel, and
//! every glyph after them is shaped with its context. That is the advance of
//! the whole prefix for any shaping effect that reaches back less than
//! [`SHAPE_CONTEXT`] bytes (kerning, ligatures, contextual forms, clusters);
//! the marks chain the same way from the row's start, so a mark costs one
//! measure of a window and a step.
//!
//! A mark also keeps the sum of the row's per-character advances up to it:
//! a click and a vertical caret move pick the
//! character boundary nearest an x by summing per-character advances
//! (`geometry.rs`, `edit_ops.rs`), and resuming that sum at a mark picks the
//! same boundary. The paint of an unwrapped long row
//! (`long_row.rs`) finds the first and last bytes in view from the marks
//! and draws only those.
//!
//! Marks are made lazily, as far into the row as something asked, and live
//! with the row ([`WrappedLine::pens`](super::wrap::WrappedLine)): a row whose
//! text changes is a new row with none, a row that only moves keeps them.
//! An edit of an unwrapped line carries the marks over ([`RowPens::follow_edit`],
//! from `wrap_cache.rs`): those before the edit stand, those well after it
//! move by the edit's length and width change, and the few between are made
//! again. Rows shorter than [`LONG_ROW`] are measured whole, as before.

use std::cell::RefCell;
use std::collections::HashMap;

use super::wrap_resume::{ceil_char_boundary, SHAPE_CONTEXT};
use crate::text::{PenRun, PenShaper};

/// Rows at least this many bytes long are measured through marks.
pub(super) const LONG_ROW: usize = 4096;

/// Bytes between marks.
const STEP: usize = 2048;

/// One checkpoint; see the module header.
#[derive(Clone, Copy, Debug)]
struct Mark {
    /// A char boundary of the row.
    byte: usize,
    /// Start of the measuring window, `SHAPE_CONTEXT` bytes before `byte`.
    window: usize,
    /// The advance of `text[..byte]`.
    x: f64,
    /// `x` less the advance of `text[window..byte]`.
    origin: f64,
    /// The per-character advances of `text[..byte]` summed in order.
    char_sum: f64,
}

/// Pen checkpoints of one long row; see the module header.
#[derive(Clone, Debug, Default)]
pub(super) struct RowPens {
    marks: Vec<Mark>,
    /// The advance of the whole row text, once asked.
    width: Option<f64>,
}

/// The [`RowPens`] slot of a row, filled when first asked.
#[derive(Clone, Debug, Default)]
pub(super) struct PensSlot(RefCell<Option<Box<RowPens>>>);

impl PensSlot {
    /// Run `f` on the row's pens, making the slot's first.
    pub(super) fn with<R>(&self, f: impl FnOnce(&mut RowPens) -> R) -> R {
        let mut slot = self.0.borrow_mut();
        f(slot.get_or_insert_with(Box::default))
    }

    /// Take the pens out, leaving the slot empty.
    pub(super) fn take(&self) -> Option<Box<RowPens>> {
        self.0.borrow_mut().take()
    }

    /// Put `pens` in the slot.
    pub(super) fn put(&self, pens: Box<RowPens>) {
        *self.0.borrow_mut() = Some(pens);
    }
}

/// Per-character advances, measured once per character for one pass: ASCII
/// in a table (most of a long row), the rest in a map.
struct CharAdvances {
    ascii: [Option<f64>; 128],
    other: HashMap<char, f64>,
}

impl CharAdvances {
    fn new() -> Self {
        Self {
            ascii: [None; 128],
            other: HashMap::new(),
        }
    }

    /// The advance of `ch` alone, as `measure_advance` gives it.
    fn of(&mut self, ch: char, shaper: &mut PenShaper) -> f64 {
        let measure = |shaper: &mut PenShaper| {
            let mut buf = [0u8; 4];
            shaper.advance(ch.encode_utf8(&mut buf))
        };
        match self.ascii.get_mut(ch as usize) {
            Some(slot) => *slot.get_or_insert_with(|| measure(shaper)),
            None => *self.other.entry(ch).or_insert_with(|| measure(shaper)),
        }
    }
}

/// A char boundary of `text` at or before `at`.
fn floor(text: &str, at: usize) -> usize {
    crate::widgets::text_field_core::floor_char_boundary(text, at)
}

impl RowPens {
    /// The first mark (the row's start).
    fn start_mark(shaper: &mut PenShaper) -> Mark {
        let x = shaper.advance("");
        Mark {
            byte: 0,
            window: 0,
            x,
            origin: 0.0,
            char_sum: 0.0_f64,
        }
    }

    /// The mark at `byte` (a char boundary after `from`), measured from
    /// `from`, with `chars` the per-character memo of this pass.
    fn mark_after(
        text: &str,
        from: &Mark,
        byte: usize,
        shaper: &mut PenShaper,
        chars: &mut CharAdvances,
    ) -> Mark {
        let x = from.origin + shaper.advance(&text[from.window..byte]);
        let window = floor(text, byte.saturating_sub(SHAPE_CONTEXT));
        let origin = x - shaper.advance(&text[window..byte]);
        let mut char_sum = from.char_sum;
        for ch in text[from.byte..byte].chars() {
            char_sum += chars.of(ch, shaper);
        }
        Mark {
            byte,
            window,
            x,
            origin,
            char_sum,
        }
    }

    /// Make marks while `more` says the last one is not far enough, until
    /// the row ends.
    fn extend_while(
        &mut self,
        text: &str,
        shaper: &mut PenShaper,
        mut more: impl FnMut(&Mark) -> bool,
    ) {
        if self.marks.is_empty() {
            self.marks.push(Self::start_mark(shaper));
        }
        let mut chars = CharAdvances::new();
        while let Some(&last) = self.marks.last() {
            if last.byte >= text.len() || !more(&last) {
                break;
            }
            let next = floor(text, last.byte + STEP).max(ceil_char_boundary(text, last.byte + 1));
            let mark = Self::mark_after(text, &last, next, shaper, &mut chars);
            self.marks.push(mark);
        }
    }

    /// The last mark at or before byte `col`, made if need be.
    fn mark_before(&mut self, text: &str, col: usize, shaper: &mut PenShaper) -> Mark {
        self.extend_while(text, shaper, |m| m.byte + STEP <= col);
        let k = self
            .marks
            .partition_point(|m| m.byte <= col)
            .saturating_sub(1);
        self.marks[k]
    }

    /// The advance of `seg`, a prefix of the row whose first bytes are the
    /// row's `text` up to `seg.len()` (or all of `text` and then more, the
    /// trailing whitespace a row's text leaves out).
    pub(super) fn prefix_x(&mut self, text: &str, seg: &str, shaper: &mut PenShaper) -> f64 {
        let col = seg.len();
        let mark = self.mark_before(text, col.min(text.len()), shaper);
        if mark.byte == col {
            return mark.x;
        }
        mark.origin + shaper.advance(&seg[mark.window..col])
    }

    /// The advance of the whole row text, kept once measured.
    pub(super) fn width(&mut self, text: &str, shaper: &mut PenShaper) -> f64 {
        if let Some(w) = self.width {
            return w;
        }
        let w = self.prefix_x(text, text, shaper);
        self.width = Some(w);
        w
    }

    /// The character boundary of `text` whose summed per-character advance
    /// is nearest `x`, the first of equals: what walking the row's
    /// characters from its start finds (`geometry.rs`), resumed at the last
    /// mark whose sum is not past `x`.
    pub(super) fn nearest_by_char_sums(
        &mut self,
        text: &str,
        x: f64,
        shaper: &mut PenShaper,
    ) -> usize {
        self.extend_while(text, shaper, |m| m.char_sum <= x);
        let k = self
            .marks
            .partition_point(|m| m.char_sum <= x)
            .saturating_sub(1);
        let mark = self.marks[k];
        let mut chars = CharAdvances::new();
        let mut best = mark.byte;
        let mut best_d = (mark.char_sum - x).abs();
        let mut acc = mark.char_sum;
        for (i, ch) in text[mark.byte..].char_indices() {
            acc += chars.of(ch, shaper);
            let d = (acc - x).abs();
            if d < best_d {
                best_d = d;
                best = mark.byte + i + ch.len_utf8();
            }
            if acc > x {
                break;
            }
        }
        // Boundaries before the mark are no nearer; one at the same sum (past
        // zero-width characters) comes first, as the walk from the start
        // keeps it.
        if best == mark.byte {
            for (i, ch) in text[..mark.byte].char_indices().rev() {
                if chars.of(ch, shaper) != 0.0 {
                    break;
                }
                best = i;
            }
        }
        best
    }

    /// Pen positions around mark `k`: one shaping of `text` from the mark's
    /// window to [`SHAPE_CONTEXT`] past the next mark (or the row's end),
    /// into `run`. Returns the window's start; the pen at a cluster start
    /// `b` between the two marks is `origin + run.x[b - start]`.
    fn pens_near(&self, k: usize, text: &str, shaper: &mut PenShaper, run: &mut PenRun) -> usize {
        let mark = self.marks[k];
        let next = self.marks.get(k + 1).map_or(text.len(), |m| m.byte);
        let end = ceil_char_boundary(text, next + SHAPE_CONTEXT);
        shaper.pen_positions(&text[mark.window..end], run);
        mark.window
    }

    /// The last cluster start of `text` whose pen (where a drawing of the
    /// whole row puts that glyph) is at or before `x`, with that pen; the
    /// row's start when none is.
    pub(super) fn cluster_at_or_before(
        &mut self,
        text: &str,
        x: f64,
        shaper: &mut PenShaper,
    ) -> (usize, f64) {
        self.extend_while(text, shaper, |m| m.x <= x);
        let mut run = PenRun::default();
        let mut k = self.marks.partition_point(|m| m.x <= x).saturating_sub(1);
        loop {
            let mark = self.marks[k];
            let next = self.marks.get(k + 1).map_or(text.len(), |m| m.byte);
            let start = self.pens_near(k, text, shaper, &mut run);
            let found = (mark.byte..=next)
                .rev()
                .filter(|&b| run.cluster_start.get(b - start).copied().unwrap_or(false))
                .map(|b| (b, mark.origin + run.x[b - start]))
                .find(|&(_, pen)| pen <= x);
            match found {
                Some(hit) => return hit,
                None if k == 0 => return (0, mark.x),
                None => k -= 1,
            }
        }
    }

    /// The first cluster start of `text` whose pen is at or past `x`; the
    /// row's end when none is.
    pub(super) fn cluster_at_or_after(
        &mut self,
        text: &str,
        x: f64,
        shaper: &mut PenShaper,
    ) -> usize {
        self.extend_while(text, shaper, |m| m.x < x);
        let k = self.marks.partition_point(|m| m.x < x).saturating_sub(1);
        let mut run = PenRun::default();
        let mark = self.marks[k];
        let next = self.marks.get(k + 1).map_or(text.len(), |m| m.byte);
        let start = self.pens_near(k, text, shaper, &mut run);
        (mark.byte..=next)
            .filter(|&b| run.cluster_start.get(b - start).copied().unwrap_or(false))
            .find(|&b| mark.origin + run.x[b - start] >= x)
            .unwrap_or(next)
    }

    /// The pens of the row after an edit of it: old bytes `edit.0..edit.1`
    /// became `edit.0..edit.2` of `text`, the new row text. Marks before the
    /// edit stand; the first mark at least [`SHAPE_CONTEXT`] past it is
    /// measured again from them, and the marks from there on move by its
    /// change. See the module header.
    pub(super) fn follow_edit(
        &self,
        text: &str,
        edit: (usize, usize, usize),
        shaper: &mut PenShaper,
    ) -> RowPens {
        let (start, old_end, new_end) = edit;
        let kept = self.marks.partition_point(|m| m.byte <= start);
        let mut marks: Vec<Mark> = self.marks[..kept].to_vec();
        let Some(anchor) = self.marks[kept..]
            .iter()
            .position(|m| m.byte >= old_end + SHAPE_CONTEXT)
            .map(|i| kept + i)
        else {
            return RowPens { marks, width: None };
        };
        let Some(&from) = marks.last() else {
            return RowPens::default();
        };
        let delta = new_end as isize - old_end as isize;
        let moved = |b: usize| (b as isize + delta) as usize;
        let old = self.marks[anchor];
        let target = moved(old.byte);
        let mut chars = CharAdvances::new();
        let mut last = from;
        while last.byte < target {
            let next = floor(text, last.byte + STEP).max(ceil_char_boundary(text, last.byte + 1));
            let mark = Self::mark_after(text, &last, next.min(target), shaper, &mut chars);
            marks.push(mark);
            last = mark;
        }
        let (dx, dsum) = (last.x - old.x, last.char_sum - old.char_sum);
        marks.extend(self.marks[anchor + 1..].iter().map(|m| Mark {
            byte: moved(m.byte),
            window: moved(m.window),
            x: m.x + dx,
            origin: m.origin + dx,
            char_sum: m.char_sum + dsum,
        }));
        RowPens {
            marks,
            width: self.width.map(|w| w + dx),
        }
    }
}
