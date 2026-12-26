//! [`break_paragraph`]: lines of a paragraph that each fit a width, where a
//! word too wide for a line of its own is broken between two characters
//! instead of running past the edge.
//!
//! For text that has to be readable in full in a narrow box: a command, a
//! path, an address. A line still breaks at whitespace whenever the next word
//! fits a line of its own. It is behind `with_break_long_words` of
//! [`Label`](crate::widgets::Label::with_break_long_words) and
//! [`MarkdownView`](crate::widgets::MarkdownView::with_break_long_words), which
//! call it through a cache ([`broken_lines`](super::broken_lines)).
//!
//! The paragraph is shaped once and its lines are first cut from the pens of
//! that one shaping ([`PenShaper::pen_positions_with`]), so the cost grows with the
//! length of the text, not with its square. A line is drawn on its own,
//! though, and can come out a little wider than its stretch of the paragraph
//! (kerning with the character after the break is gone), so each line is then
//! measured as it is drawn and gives characters back until it fits.
//!
//! What reads as one character (a letter and its marks, an emoji sequence)
//! stays on one line as long as a line has room for it. One that is wider than
//! a line by itself is broken too, between its characters ([`break_cluster`]):
//! any number of marks and joiners can follow a letter, and text held together
//! by them would otherwise run past the edge like a long word.

use std::ops::Range;

use super::elide::{cluster_bounds, extends_cluster};
use super::{PenRun, PenShaper, TextShapeHints};

/// What a stretch of pens may exceed the width by and still be tried: the
/// pens are running sums, whose differences carry rounding noise. The line's
/// own measure decides.
const PEN_NOISE: f64 = 1e-6;

/// One line of a broken text.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BrokenLine {
    /// The bytes of the text it holds.
    pub(crate) range: Range<usize>,
    /// Its advance, the number [`measure_advance_with`](super::measure_advance_with)
    /// gives for it.
    pub(crate) width: f64,
}

/// Which lines of a text to break off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum BreakOff {
    /// All of them.
    EveryLine,
    /// The first one only, for a caller that has more room for the rest. So a
    /// cluster wider than this line stays whole, wider than it.
    FirstLine,
}

/// Break `para` (text without a newline) into lines no wider than
/// `max_width`, in order.
///
/// Whitespace at a break, and at the end of `para`, is in no range; every
/// other character is in exactly one. A break falls inside a grapheme cluster,
/// or inside what the font shapes as one thing (a ligature), only where that
/// alone is wider than `max_width` ([`BreakOff::EveryLine`]). So the one line that can be wider is a
/// single character's, with what follows it at no width of its own (an
/// accent). There is always at least one line, empty for blank text.
///
/// `hints_of` gives the hints a line, or all of `para`, is drawn with.
pub(crate) fn break_paragraph(
    para: &str,
    max_width: f64,
    break_off: BreakOff,
    shaper: &mut PenShaper,
    hints_of: impl Fn(&str) -> TextShapeHints,
) -> Vec<BrokenLine> {
    let para = para.trim_end();
    let hints = hints_of(para);
    let whole = |width| {
        vec![BrokenLine {
            range: 0..para.len(),
            width,
        }]
    };
    if shaper.surely_fits(para, max_width) {
        return whole(shaper.advance_with(para, &hints));
    }
    let room = max_width + PEN_NOISE;
    let mut pens = PenRun::default();
    shaper.pen_positions_with(para, &hints, &mut pens);
    if pens.x[para.len()] <= room {
        let width = shaper.advance_with(para, &hints);
        if width <= max_width {
            return whole(width);
        }
    }
    let stops: Vec<usize> = stops_of(para)
        .into_iter()
        .filter(|&b| b == 0 || pens.cluster_start[b])
        .collect();
    let last = stops.len() - 1;
    // Whether cluster `i` (from `stops[i]` to the next stop) is whitespace.
    let blank = |i: usize| i < last && para[stops[i]..stops[i + 1]].trim().is_empty();
    let width = |from: usize, to: usize| pens.x[stops[to]] - pens.x[stops[from]];

    let mut lines = Vec::new();
    let mut at = 0;
    while at < last && !(break_off == BreakOff::FirstLine && lines.len() == 1) {
        let mut fit = at + 1;
        while fit < last && width(at, fit + 1) <= room {
            fit += 1;
        }
        // Only a paragraph's first line starts with whitespace, its
        // indentation. A first word that has to be broken anyway starts on
        // that line; one that fits a line of its own moves to the next whole.
        let word = (at..last).find(|&i| !blank(i)).unwrap_or(last);
        let word_end = || (word..last).find(|&i| blank(i)).unwrap_or(last);
        let first_break = if word > at && width(word, word_end()) > room {
            word + 1
        } else {
            at + 1
        };
        // Where a line breaks when the clusters up to `fit` have room: at a
        // word's end if there is one, else right there.
        let break_for = |fit: usize| {
            if fit == last || blank(fit) {
                return fit;
            }
            (first_break..=fit)
                .rev()
                .find(|&i| blank(i - 1))
                .unwrap_or(fit)
        };
        // The line measured last, mostly the one that is taken.
        let mut measured = (at, 0.0);
        let mut width_up_to = |end: usize| {
            if measured.0 != end {
                let line = para[stops[at]..stops[end]].trim_end();
                measured = (end, shaper.advance_with(line, &hints_of(line)));
            }
            measured.1
        };
        let mut fits = |end: usize| width_up_to(end) <= max_width;
        let mut end = break_for(fit);
        if end > at + 1 && !fits(end) {
            // The most clusters whose line fits. The line is mostly too wide
            // by a hair, so the search starts next to `fit`.
            end = break_for(search_near(at + 1, fit, fit - 1, |n| fits(break_for(n))));
        }
        let (from, to) = (stops[at], stops[end]);
        let breakable = break_off == BreakOff::EveryLine && end == at + 1;
        if breakable && para[from..to].chars().nth(1).is_some() && !fits(end) {
            for piece in break_cluster(&para[from..to], max_width, shaper, &hints_of) {
                let range = from + piece.start..from + piece.end;
                let line = &para[range.clone()];
                let width = shaper.advance_with(line, &hints_of(line));
                lines.push(BrokenLine { range, width });
            }
        } else {
            let line = para[from..to].trim_end();
            // Nothing is left of an indentation whose word moved on.
            if !line.is_empty() {
                lines.push(BrokenLine {
                    range: from..from + line.len(),
                    width: width_up_to(end),
                });
            }
        }
        at = (end..last).find(|&i| !blank(i)).unwrap_or(last);
    }
    lines
}

/// Break `cluster`, which is wider than a line by itself, between its
/// characters: each piece as long as fits `max_width`, or no wider than its
/// first character where that alone does not fit.
fn break_cluster(
    cluster: &str,
    max_width: f64,
    shaper: &mut PenShaper,
    hints_of: impl Fn(&str) -> TextShapeHints,
) -> Vec<Range<usize>> {
    let ends = cluster.char_indices().map(|(i, _)| i).skip(1);
    let bounds: Vec<usize> = std::iter::once(0)
        .chain(ends)
        .chain([cluster.len()])
        .collect();
    let mut width = |piece: &str| {
        let piece = piece.trim_end();
        shaper.advance_with(piece, &hints_of(piece))
    };
    let mut pieces = Vec::new();
    let (mut at, mut taken) = (0, 1);
    while at + 1 < bounds.len() {
        let left = bounds.len() - 1 - at;
        let piece = |n: usize| &cluster[bounds[at]..bounds[at + n]];
        let room = max_width.max(width(piece(1)));
        // Pieces of one cluster are mostly about as long as each other.
        taken = search_near(1, left + 1, taken, |n| width(piece(n)) <= room);
        let text = piece(taken).trim_end();
        if !text.is_empty() {
            pieces.push(bounds[at]..bounds[at] + text.len());
        }
        at += taken;
    }
    pieces
}

/// The largest count from `good` to below `bad` that `fits`, where `good`
/// needs no check and `bad` is known not to: looks at `guess`, then ever
/// further from it, and halves what is left once it has a count on each side.
fn search_near(
    mut good: usize,
    mut bad: usize,
    guess: usize,
    mut fits: impl FnMut(usize) -> bool,
) -> usize {
    let (least, most) = (good, bad);
    let (mut next, mut step) = (guess, 1);
    while bad - good > 1 {
        let n = next.clamp(good + 1, bad - 1);
        if fits(n) {
            good = n;
        } else {
            bad = n;
        }
        next = if good == least {
            bad.saturating_sub(step)
        } else if bad == most {
            good + step
        } else {
            good + (bad - good) / 2
        };
        step *= 2;
    }
    good
}

/// Where a line of `text` may break without splitting what reads as one
/// character: the [`cluster_bounds`], and after a zero-width joiner that does
/// not join two pictographs. The joiner makes one picture of those; between
/// other characters it changes at most their shapes, and text with one after
/// every letter still has to break.
fn stops_of(text: &str) -> Vec<usize> {
    const JOINER: char = '\u{200D}';
    let mut stops = cluster_bounds(text);
    let clusters = stops.len();
    let (mut base, mut prev) = (None, None);
    for (i, c) in text.char_indices() {
        if !extends_cluster(c) {
            let joined = is_pictograph(c) && base.is_some_and(is_pictograph);
            if prev == Some(JOINER) && !joined {
                stops.push(i);
            }
            base = Some(c);
        }
        prev = Some(c);
    }
    if stops.len() > clusters {
        stops.sort_unstable();
    }
    stops
}

/// Whether `c` is in a block of pictographs, whose emoji a zero-width joiner
/// makes one picture of.
fn is_pictograph(c: char) -> bool {
    matches!(c as u32,
        0x2190..=0x21FF // arrows
        | 0x2300..=0x23FF // technical
        | 0x25A0..=0x27BF // shapes, symbols, dingbats
        | 0x2900..=0x297F | 0x2B00..=0x2BFF // more arrows
        | 0x1F000..=0x1FAFF)
}
