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
//!
//! Every window is shaped under the script and direction of the whole row
//! ([`TextShapeHints::of_text`], worked out once per row and kept with its
//! marks), so a window starting in another script than the row (Greek,
//! Cyrillic, CJK, or no letter at all, in a Latin row) is shaped as it is in
//! a drawing of the whole row; the painted cuts take the same hints
//! (`long_row.rs`). The per-character advances a click sums are each
//! character's own, measured alone as the character walk of a short row
//! measures them.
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
use std::collections::HashMap;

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
    /// The per-character advances of `text[..byte]` summed in order.
    char_sum: f64,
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
    hints: Option<(TextShapeHints, Option<usize>)>,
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
            char_sum: 0.0_f64,
        }
    }

    /// The mark at `byte` (a char boundary after `from`), measured from
    /// `from` with windows shaped under `hints`, with `chars` the
    /// per-character memo of this pass.
    fn mark_after(
        text: &str,
        from: &Mark,
        byte: usize,
        (shaper, hints): (&mut PenShaper, &TextShapeHints),
        chars: &mut CharAdvances,
    ) -> Mark {
        let x = from.origin + shaper.advance_with(&text[from.window..byte], hints);
        let window = floor(text, byte.saturating_sub(SHAPE_CONTEXT));
        let origin = x - shaper.advance_with(&text[window..byte], hints);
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
        let mut chars = CharAdvances::new();
        while let Some(&last) = self.marks.last() {
            if last.byte >= text.len() || !more(&last) {
                break;
            }
            let next = floor(text, last.byte + STEP).max(ceil_char_boundary(text, last.byte + 1));
            let mark = Self::mark_after(text, &last, next, (shaper, &hints), &mut chars);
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
        for (i, ch) in text.get(mark.byte..).unwrap_or("").char_indices() {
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
            for (i, ch) in text.get(..mark.byte).unwrap_or("").char_indices().rev() {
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
    /// under the row's hints, into `run`. Returns the window's start; the
    /// pen at a cluster start `b` between the two marks is
    /// `origin + run.x[b - start]`.
    fn pens_near(
        &mut self,
        k: usize,
        text: &str,
        shaper: &mut PenShaper,
        run: &mut PenRun,
    ) -> usize {
        let hints = self.hints(text);
        let mark = self.marks[k];
        let next = self.marks.get(k + 1).map_or(text.len(), |m| m.byte);
        let end = ceil_char_boundary(text, next + SHAPE_CONTEXT);
        shaper.pen_positions_with(text.get(mark.window..end).unwrap_or(""), &hints, run);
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
        let inserted = text.get(start.min(text.len())..new_end.min(text.len()));
        let hints = match self.hints {
            None => None,
            Some((h, Some(at))) if at < start => Some((h, Some(at))),
            Some((h, None))
                if inserted.is_some_and(|t| TextShapeHints::of_text_decided(t).1.is_none()) =>
            {
                Some((h, None))
            }
            Some(_) => Some(TextShapeHints::of_text_decided(text)),
        };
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
            };
        }
        let mut chars = CharAdvances::new();
        let mut last = from;
        let row_hints = hints.map(|h| h.0).unwrap_or_default();
        while last.byte < target {
            let next = floor(text, last.byte + STEP).max(ceil_char_boundary(text, last.byte + 1));
            let at = next.min(target);
            let mark = Self::mark_after(text, &last, at, (shaper, &row_hints), &mut chars);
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
            by_window,
            hints,
        }
    }
}
