//! Pen checkpoints along a long row of a [`TextArea`](super::TextArea), so
//! placing the caret, a selection edge or a click inside an unwrapped
//! megabyte line (minified JSON, a log line) measures a couple of kilobytes
//! of it instead of everything before that point.
//!
//! The checkpoints chain prefix measures, the advance of `text[..b]`
//! ([`measure_advance`](crate::text::measure_advance)).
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
//! The pen of a boundary (where a drawing of the whole row puts the glyph
//! after it, `row_x.rs`) is the mark's origin plus the boundary's pen in one
//! shaping of the window from the last mark before it: the caret, a
//! selection edge and a highlighted row's colour segments are placed there
//! ([`RowPens::pen_x`], [`RowPens::pens_at`]), and a click and a vertical
//! caret move pick the boundary whose pen is nearest an x from the mark
//! about that x and a window or two ([`RowPens::nearest_boundary`]). The
//! paint of an unwrapped long row (`long_row.rs`) finds the first and last
//! bytes in view from the marks and draws only those.
//!
//! Marks are made lazily, as far into the row as something asked, and live
//! with the row ([`WrappedLine::pens`](super::wrap::WrappedLine)): a row whose
//! text changes is a new row with none, a row that only moves keeps them.
//!
//! Every window is shaped under the script and direction of the whole row
//! ([`TextShapeHints::of_text`], worked out once per row and kept with its
//! marks), so a window starting in another script than the row (Greek,
//! Cyrillic, CJK, or no letter at all, in a Latin row) is shaped as it is in
//! a drawing of the whole row; the painted cuts take the same hints
//! (`long_row.rs`).
//! An edit of an unwrapped line carries the marks over ([`RowPens::follow_edit`],
//! from `wrap_cache.rs`): those before the edit stand, those well after it
//! move by the edit's length and width change, and the few between are made
//! again. Rows shorter than [`LONG_ROW`] are measured whole, as before, and
//! so are rows of right-to-left or complex-script text ([`shapes_by_window`]):
//! a window of them is shaped unlike the whole row. Marks that no longer fit
//! the text they are asked with (an edit in the trailing whitespace a row's
//! text leaves out, a row older than the text) are dropped and made again,
//! and a prefix that is not the row's text about its mark is measured whole.

use std::cell::RefCell;

use super::row_x::{boundary_pen, nearest_in};
use super::wrap_resume::{ceil_char_boundary, SHAPE_CONTEXT};
use crate::text::{PenRun, PenShaper, TextShapeHints};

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
}

/// Pen checkpoints of one long row; see the module header.
#[derive(Clone, Debug, Default)]
pub(super) struct RowPens {
    marks: Vec<Mark>,
    /// The advance of the whole row text, once asked.
    width: Option<f64>,
    /// Whether the row's text shapes the same a window at a time
    /// ([`shapes_by_window`]), once asked.
    by_window: Option<bool>,
    /// The row's shaping hints ([`TextShapeHints::of_text`]) and the byte of
    /// the character that decided them, once asked: every window is shaped
    /// with them. Marks are made only after them.
    hints: Option<DecidedHints>,
    /// The windows shaped last ([`RowPens::pens_near`]), newest last: the
    /// caret, the selection's other edge and the paint of a row in view
    /// ask about the same few again and again ([`KEPT_WINDOWS`]).
    windows: Vec<NearWindow>,
}

/// One shaped window of a row: its bytes, from `start`, and their pens.
#[derive(Clone, Debug, Default)]
struct NearWindow {
    start: usize,
    text: Box<str>,
    x: Vec<f64>,
    cluster_start: Vec<bool>,
}

/// Windows a [`RowPens`] keeps: enough that a steady frame shapes none.
/// A frame asks about the caret's window, the selection anchor's, and the
/// one or two the paint of the view meets (a view is far narrower than a
/// window, but its cut reaches back past the mark it starts after), so it
/// meets four at most when all of them are apart.
const KEPT_WINDOWS: usize = 4;

/// A text's shaping hints and the byte of the character that decided them
/// ([`TextShapeHints::of_text_decided`]), `None` when it has none.
pub(super) type DecidedHints = (TextShapeHints, Option<usize>);

/// The hints of `text` after an edit (old bytes `edit.0..edit.1` became
/// `edit.0..edit.2` of `text`) from `old`, those before it: they stand when
/// the character that decided them is before the edit, or when there was
/// none and the edit put none in, so the text is not read for them again;
/// otherwise they are worked out again.
pub(super) fn hints_after_edit(
    old: DecidedHints,
    text: &str,
    edit: (usize, usize, usize),
) -> DecidedHints {
    let (start, _, new_end) = edit;
    let inserted = text.get(start.min(text.len())..new_end.min(text.len()));
    match old {
        (h, Some(at)) if at < start => (h, Some(at)),
        (h, None) if inserted.is_some_and(|t| TextShapeHints::of_text_decided(t).1.is_none()) => {
            (h, None)
        }
        _ => TextShapeHints::of_text_decided(text),
    }
}

/// Whether shaping windows of `text` gives what one shaping of all of it
/// gives, so its rows may be measured through checkpoints, painted a cut at a
/// time and re-wrapped from an edit. rustybuzz takes the script and the
/// direction of a shaping from the first character of a script other than
/// Common and Inherited in the text it is given, so a window starting inside
/// right-to-left text (Hebrew, Arabic and the other scripts written that
/// way) is shaped right to left and drawn reversed where the whole is shaped
/// left to right, and a script whose shaping reorders, joins or stacks
/// characters (the Indic scripts, Thai, Tibetan, Myanmar, Khmer, Mongolian,
/// Hangul and their kin) takes other forms under another script's shaper.
/// Text holding any such character, or a directional formatting
/// character, is measured and painted whole, as all text was before the
/// checkpoints; the rest (Latin, Greek, Cyrillic, CJK, symbols, emoji) is
/// left to right under one shaper whatever its script, and shapes locally.
///
/// A window of the rest that starts in another script than the row (or in
/// no letter) would take that script's shaper and language system; every
/// window and drawn cut is shaped under the row's script and direction
/// instead ([`RowPens::hints`]), as the whole row is.
pub(super) fn shapes_by_window(text: &str) -> bool {
    #[cfg(test)]
    WINDOW_CHECKED.with(|c| c.set(c.get() + text.len() as u64));
    text.is_ascii() || !text.chars().any(shapes_in_context)
}

#[cfg(test)]
thread_local! {
    /// Bytes [`shapes_by_window`] read on this thread (tests: a keystroke in
    /// a long line reads what it inserted, not the line).
    static WINDOW_CHECKED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Bytes [`shapes_by_window`] read on this thread (tests only).
#[cfg(test)]
pub(super) fn window_checked_bytes() -> u64 {
    WINDOW_CHECKED.with(std::cell::Cell::get)
}

/// A right-to-left or complex-script character, or a directional
/// formatting one (see [`shapes_by_window`]).
fn shapes_in_context(c: char) -> bool {
    matches!(c as u32,
        // Hebrew, Arabic, Syriac, Thaana, NKo, Samaritan, Mandaic, the
        // Arabic supplements and extensions.
        0x0590..=0x08FF
        // Devanagari through Sinhala; Thai, Lao, Tibetan; Myanmar.
        | 0x0900..=0x0DFF | 0x0E00..=0x0FFF | 0x1000..=0x109F
        // Hangul: jamo, compatibility jamo, syllables, halfwidth forms
        // (rustybuzz's Hangul shaper turns `calt` off, so a window starting
        // in Korean loses the ligatures the whole row draws).
        | 0x1100..=0x11FF | 0x3130..=0x318F | 0xA960..=0xA97F | 0xAC00..=0xD7AF
        | 0xD7B0..=0xD7FF | 0xFFA0..=0xFFDC
        // Tagalog through Mongolian, Limbu through Ol Chiki, Vedic.
        | 0x1700..=0x18AF | 0x1900..=0x1AFF | 0x1B00..=0x1C7F | 0x1CD0..=0x1CFF
        // Directional marks, embeddings, overrides and isolates.
        | 0x200E..=0x200F | 0x202A..=0x202E | 0x2066..=0x2069
        // Syloti Nagri through Meetei Mayek.
        | 0xA800..=0xA95F | 0xA980..=0xAAFF | 0xABC0..=0xABFF
        // Hebrew and Arabic presentation forms.
        | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFE
        // Historic right-to-left and Brahmic scripts, Adlam and the like.
        | 0x10800..=0x10FFF | 0x11000..=0x11FFF | 0x1E800..=0x1EFFF
    )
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

/// A char boundary of `text` at or before `at`.
fn floor(text: &str, at: usize) -> usize {
    crate::widgets::text_field_core::floor_char_boundary(text, at)
}

impl RowPens {
    /// [`shapes_by_window`] of `text`, the row's text, worked out once.
    pub(super) fn by_window(&mut self, text: &str) -> bool {
        *self.by_window.get_or_insert_with(|| shapes_by_window(text))
    }

    /// The row's shaping hints ([`TextShapeHints::of_text`] of `text`, the
    /// row's text), worked out once.
    pub(super) fn hints(&mut self, text: &str) -> TextShapeHints {
        self.hints
            .get_or_insert_with(|| TextShapeHints::of_text_decided(text))
            .0
    }

    /// The first mark (the row's start).
    fn start_mark(shaper: &mut PenShaper, hints: &TextShapeHints) -> Mark {
        let x = shaper.advance_with("", hints);
        Mark {
            byte: 0,
            window: 0,
            x,
            origin: 0.0,
        }
    }

    /// The mark at `byte` (a char boundary after `from`), measured from
    /// `from` with windows shaped under `hints`.
    fn mark_after(
        text: &str,
        from: &Mark,
        byte: usize,
        (shaper, hints): (&mut PenShaper, &TextShapeHints),
    ) -> Mark {
        let x = from.origin + shaper.advance_with(&text[from.window..byte], hints);
        let window = floor(text, byte.saturating_sub(SHAPE_CONTEXT));
        let origin = x - shaper.advance_with(&text[window..byte], hints);
        Mark {
            byte,
            window,
            x,
            origin,
        }
    }

    /// Drop the marks that do not fit `text`: past its end or off its char
    /// boundaries. An edit in a row's trailing whitespace shortens its text
    /// (which leaves that whitespace out) below marks made before it, and a
    /// caller may ask with a row the text has moved past since the last
    /// layout; the marks that remain are made again as asked.
    ///
    /// Every mark is checked, not the last alone: text set over a row whose
    /// characters fall elsewhere can leave a middle mark inside a character
    /// while the last one still lands on a boundary.
    fn fit(&mut self, text: &str) {
        let fits = |m: &Mark| {
            m.byte <= text.len() && text.is_char_boundary(m.byte) && text.is_char_boundary(m.window)
        };
        if let Some(bad) = self.marks.iter().position(|m| !fits(m)) {
            self.marks.truncate(bad);
            self.width = None;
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
        self.fit(text);
        let hints = self.hints(text);
        if self.marks.is_empty() {
            self.marks.push(Self::start_mark(shaper, &hints));
        }
        while let Some(&last) = self.marks.last() {
            if last.byte >= text.len() || !more(&last) {
                break;
            }
            let next = floor(text, last.byte + STEP).max(ceil_char_boundary(text, last.byte + 1));
            let mark = Self::mark_after(text, &last, next, (shaper, &hints));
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
        let hints = self.hints(text);
        // A `seg` that is not the row's text about the mark (a row older
        // than the text, asked before the next layout re-wraps it) is
        // measured whole rather than sliced where the marks say.
        let near = mark.window..col.min(text.len());
        if seg.as_bytes().get(near.clone()) != text.as_bytes().get(near) {
            return shaper.advance_with(seg, &hints);
        }
        if mark.byte == col {
            return mark.x;
        }
        match seg.get(mark.window..col) {
            Some(window) => mark.origin + shaper.advance_with(window, &hints),
            None => shaper.advance_with(seg, &hints),
        }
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

    /// The pen of char boundary `b` of `text` (where a drawing of the whole
    /// row puts the glyph after it, `row_x.rs`), from the last mark at or
    /// before it and one shaping of the window from there.
    pub(super) fn pen_x(&mut self, text: &str, b: usize, shaper: &mut PenShaper) -> f64 {
        self.pens_at(text, &[b], shaper)
            .first()
            .copied()
            .unwrap_or_default()
    }

    /// [`pen_x`](Self::pen_x) of `seg.len()`, for `seg` the row's text up
    /// to it; `None` when `seg` is not the row's `text` from the start of the
    /// window that pen is shaped from (a row older than the text, asked
    /// before the next layout re-wraps it), which is then measured as the
    /// text it is.
    pub(super) fn pen_x_of(
        &mut self,
        text: &str,
        seg: &str,
        shaper: &mut PenShaper,
    ) -> Option<f64> {
        let col = seg.len();
        if col > text.len() {
            return None;
        }
        // The mark `pens_at` shapes `col`'s window from.
        self.extend_while(text, shaper, |m| m.byte <= col);
        let k = self
            .marks
            .partition_point(|m| m.byte <= col)
            .saturating_sub(1);
        let near = self.marks.get(k).map_or(0, |m| m.window)..col;
        if seg.as_bytes().get(near.clone()) != text.as_bytes().get(near) {
            return None;
        }
        Some(self.pen_x(text, col, shaper))
    }

    /// [`pen_x`](Self::pen_x) of each of `bytes` (char boundaries of
    /// `text`, ascending), shaping the window of each mark they fall after
    /// once.
    pub(super) fn pens_at(
        &mut self,
        text: &str,
        bytes: &[usize],
        shaper: &mut PenShaper,
    ) -> Vec<f64> {
        let Some(&last) = bytes.last() else {
            return Vec::new();
        };
        let last = last.min(text.len());
        self.extend_while(text, shaper, |m| m.byte <= last);
        let mut run = PenRun::default();
        let mut shaped: Option<(usize, usize)> = None;
        let mut out = Vec::with_capacity(bytes.len());
        for &b in bytes {
            let b = b.min(text.len());
            let k = self
                .marks
                .partition_point(|m| m.byte <= b)
                .saturating_sub(1);
            let start = match shaped {
                Some((at, start)) if at == k => start,
                _ => {
                    let start = self.pens_near(k, text, shaper, &mut run);
                    shaped = Some((k, start));
                    start
                }
            };
            let window = text.get(start..start + run.x.len() - 1).unwrap_or("");
            out.push(self.marks[k].origin + boundary_pen(window, &run, b - start));
        }
        out
    }

    /// The char boundary of `text` whose pen ([`pen_x`](Self::pen_x)) is
    /// nearest `x`, the first of equals: found in the window of the last
    /// mark whose measure is not past `x`, or of the marks before or after
    /// it when the pens cross `x` there.
    pub(super) fn nearest_boundary(&mut self, text: &str, x: f64, shaper: &mut PenShaper) -> usize {
        self.extend_while(text, shaper, |m| m.x <= x);
        let mut k = self.marks.partition_point(|m| m.x <= x).saturating_sub(1);
        let mut run = PenRun::default();
        // Which way the search has moved, so it never turns back.
        let mut moved = 0i8;
        loop {
            let mark = self.marks[k];
            let start = self.pens_near(k, text, shaper, &mut run);
            let next = self.marks.get(k + 1).map_or(text.len(), |m| m.byte);
            let window = text.get(start..start + run.x.len() - 1).unwrap_or("");
            let pen = |b: usize| mark.origin + boundary_pen(window, &run, b - start);
            // A boundary of the same pen before the mark comes first.
            if k > 0 && moved <= 0 && pen(mark.byte) >= x {
                (k, moved) = (k - 1, -1);
                continue;
            }
            if next < text.len() && moved >= 0 && pen(next) < x {
                (k, moved) = (k + 1, 1);
                continue;
            }
            let lo = mark.byte - start;
            return start + nearest_in(window, &run, (lo, next - start), mark.origin, x).0;
        }
    }

    /// Pen positions around mark `k`: one shaping of `text` from the mark's
    /// window to [`SHAPE_CONTEXT`] past the next mark (or the row's end),
    /// under the row's hints, into `run` (from the windows kept, when it is
    /// one of them). Returns the window's start; the
    /// pen at a cluster start `b` between the two marks is
    /// `origin + run.x[b - start]`.
    fn pens_near(
        &mut self,
        k: usize,
        text: &str,
        shaper: &mut PenShaper,
        run: &mut PenRun,
    ) -> usize {
        // The mark after `k` bounds the window: made if need be, so a
        // window never reaches to the end of the row.
        let at = self.marks[k].byte;
        self.extend_while(text, shaper, |m| m.byte <= at);
        let hints = self.hints(text);
        let mark = self.marks[k];
        let next = self.marks.get(k + 1).map_or(text.len(), |m| m.byte);
        let end = ceil_char_boundary(text, next + SHAPE_CONTEXT);
        let window = text.get(mark.window..end).unwrap_or("");
        let kept = self
            .windows
            .iter()
            .position(|w| w.start == mark.window && *w.text == *window);
        match kept {
            Some(i) => {
                let w = self.windows.remove(i);
                run.x.clone_from(&w.x);
                run.cluster_start.clone_from(&w.cluster_start);
                self.windows.push(w);
            }
            None => {
                shaper.pen_positions_with(window, &hints, run);
                if self.windows.len() >= KEPT_WINDOWS {
                    self.windows.remove(0);
                }
                self.windows.push(NearWindow {
                    start: mark.window,
                    text: window.into(),
                    x: run.x.clone(),
                    cluster_start: run.cluster_start.clone(),
                });
            }
        }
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

    /// The last cluster start of `text` at or before byte `b`, with its pen
    /// (where a drawing of the whole row puts it); the row's start when none
    /// is.
    pub(super) fn cluster_at_or_before_byte(
        &mut self,
        text: &str,
        b: usize,
        shaper: &mut PenShaper,
    ) -> (usize, f64) {
        let b = b.min(text.len());
        self.extend_while(text, shaper, |m| m.byte + STEP <= b);
        let mut run = PenRun::default();
        let mut k = self
            .marks
            .partition_point(|m| m.byte <= b)
            .saturating_sub(1);
        loop {
            let mark = self.marks[k];
            let start = self.pens_near(k, text, shaper, &mut run);
            let found = (mark.byte..=b)
                .rev()
                .find(|&i| run.cluster_start.get(i - start).copied().unwrap_or(false));
            match found {
                Some(i) => return (i, mark.origin + run.x[i - start]),
                None if k == 0 => return (0, mark.x),
                None => k -= 1,
            }
        }
    }

    /// The first cluster start of `text` at or after byte `b`; the row's end
    /// when none is.
    pub(super) fn cluster_at_or_after_byte(
        &mut self,
        text: &str,
        b: usize,
        shaper: &mut PenShaper,
    ) -> usize {
        let b = b.min(text.len());
        self.extend_while(text, shaper, |m| m.byte + STEP <= b);
        let k = self
            .marks
            .partition_point(|m| m.byte <= b)
            .saturating_sub(1);
        let mut run = PenRun::default();
        let next = self.marks.get(k + 1).map_or(text.len(), |m| m.byte);
        let start = self.pens_near(k, text, shaper, &mut run);
        (b..=next)
            .find(|&i| run.cluster_start.get(i - start).copied().unwrap_or(false))
            .unwrap_or(next)
    }

    /// The pens of the row after an edit of it: old bytes `edit.0..edit.1`
    /// became `edit.0..edit.2` of `text`, the new row text. Marks before the
    /// edit stand; the first mark at least [`SHAPE_CONTEXT`] past it is
    /// measured again from them, and the marks from there on move by its
    /// change. See the module header. The row's hints stand when the edit is
    /// past the character that decided them (or, with none, put none in);
    /// otherwise they are worked out again, and the marks, made under the
    /// old ones, are dropped if they changed.
    pub(super) fn follow_edit(
        &self,
        text: &str,
        edit: (usize, usize, usize),
        shaper: &mut PenShaper,
    ) -> RowPens {
        let (start, old_end, new_end) = edit;
        // Text that shaped by windows still does when what the edit put in
        // does; otherwise it is looked at again when asked.
        let by_window = (self.by_window == Some(true)
            && text
                .get(start.min(text.len())..new_end.min(text.len()))
                .is_some_and(shapes_by_window))
        .then_some(true);
        let hints = self.hints.map(|old| hints_after_edit(old, text, edit));
        if let (Some((old, _)), Some((new, _))) = (self.hints, hints) {
            if old != new {
                return RowPens {
                    by_window,
                    hints,
                    ..RowPens::default()
                };
            }
        }
        // Marks before the edit stand, as far as the new text reaches: an
        // edit in the trailing whitespace a row's text leaves out can end
        // the text before them.
        let kept = self.marks.partition_point(|m| m.byte <= start);
        let fits = self.marks[..kept].partition_point(|m| m.byte <= text.len());
        let mut marks: Vec<Mark> = self.marks[..fits].to_vec();
        if fits < kept {
            return RowPens {
                marks,
                width: None,
                by_window,
                hints,
                windows: Vec::new(),
            };
        }
        let Some(anchor) = self.marks[kept..]
            .iter()
            .position(|m| m.byte >= old_end + SHAPE_CONTEXT)
            .map(|i| kept + i)
        else {
            return RowPens {
                marks,
                width: None,
                by_window,
                hints,
                windows: Vec::new(),
            };
        };
        let Some(&from) = marks.last() else {
            return RowPens {
                by_window,
                hints,
                ..RowPens::default()
            };
        };
        let delta = new_end as isize - old_end as isize;
        let moved = |b: usize| (b as isize + delta) as usize;
        let old = self.marks[anchor];
        let target = moved(old.byte);
        if target > text.len() || !text.is_char_boundary(target) {
            return RowPens {
                marks,
                width: None,
                by_window,
                hints,
                windows: Vec::new(),
            };
        }
        let mut last = from;
        let row_hints = hints.map(|h| h.0).unwrap_or_default();
        while last.byte < target {
            let next = floor(text, last.byte + STEP).max(ceil_char_boundary(text, last.byte + 1));
            let at = next.min(target);
            let mark = Self::mark_after(text, &last, at, (shaper, &row_hints));
            marks.push(mark);
            last = mark;
        }
        let dx = last.x - old.x;
        marks.extend(self.marks[anchor + 1..].iter().map(|m| Mark {
            byte: moved(m.byte),
            window: moved(m.window),
            x: m.x + dx,
            origin: m.origin + dx,
        }));
        RowPens {
            marks,
            width: self.width.map(|w| w + dx),
            by_window,
            hints,
            windows: Vec::new(),
        }
    }
}
