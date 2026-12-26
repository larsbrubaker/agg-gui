//! The one line of text a single-line editor tells a screen reader of
//! ([`AccessText`](crate::AccessText)), measured once and kept: for
//! [`TextField`](super::TextField) (`text_field/access.rs`) and the inline edit
//! of [`DragValue`](super::DragValue) (`drag_value/access.rs`).
//!
//! A client asks after every painted frame, caret blinks included, so
//! [`AccessLine`] measures again only when what it was measured from changed.
//! Its lines start at (0, 0), the bottom left of the text; where that is in the
//! widget, and how far it is scrolled, goes in the text's `offset`.
//!
//! - A text pasted into a field can hold line breaks, which are drawn as part
//!   of the one line. A client's line ends at a break, so they are told as
//!   lines side by side.
//! - Of a text longer than [`ACCESS_TEXT_LIMIT`] the part around the caret is
//!   told. Its ends stay while the caret moves within a page of it, so typing
//!   does not make it another text.
//! - Each boundary of a short text is measured as the caret's x is, by the
//!   advance of the text before it, to the last bit. That is a shaping for
//!   every character (1.7 ms for 256 in a proportional font), so a longer text
//!   ([`EXACT_CHARACTERS`]) is shaped once (5.5 ms for 100 KB), which differs from the caret only by the kerning over a boundary and
//!   within a ligature.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use super::text_field_core::floor_char_boundary;
use crate::access::{access_word_starts, AccessTextLine, ACCESS_TEXT_LIMIT};
use crate::font_settings::current_thread_typography_epoch;
use crate::geometry::Rect;
use crate::text::{with_pen_shaper, Font, PenRun};

/// The longest text measured boundary by boundary.
const EXACT_CHARACTERS: usize = 256;

/// The lines last made, and what they were made from.
#[derive(Default)]
pub(super) struct AccessLine(RefCell<Option<Kept>>);

struct Kept {
    key: Key,
    lines: Rc<[AccessTextLine]>,
}

/// What the lines depend on. The text is the one shown: a masked password's is
/// bullets, but the characters of one that was revealed are kept until its
/// field is described again.
#[derive(PartialEq)]
struct Key {
    text: String,
    masked: bool,
    part: Range<usize>,
    font: u64,
    size: u64,
    height: u64,
    /// Letter spacing and the like.
    typography: u64,
}

impl AccessLine {
    /// The lines of `text` as it is shown, and whether they are only a part of
    /// it. A `masked` one is bullets already, and has no words.
    pub(super) fn lines(
        &self,
        text: String,
        masked: bool,
        caret: usize,
        font: &Font,
        size: f64,
    ) -> (Rc<[AccessTextLine]>, bool) {
        let part = part_around(&text, caret);
        let partial = part.len() < text.len();
        let height = font.ascender_px(size) + font.descender_px(size);
        let key = Key {
            text,
            masked,
            part,
            font: font.id(),
            size: size.to_bits(),
            height: height.to_bits(),
            typography: current_thread_typography_epoch(),
        };
        let mut kept = self.0.borrow_mut();
        let lines = match kept.take() {
            Some(old) if old.key == key => old.lines,
            _ => measure(&key, font, size, height),
        };
        let told = Rc::clone(&lines);
        *kept = Some(Kept { key, lines });
        (told, partial)
    }
}

/// What of `text` is told: all of it, or the page the caret is in and half a
/// page on either side.
fn part_around(text: &str, caret: usize) -> Range<usize> {
    if text.len() <= ACCESS_TEXT_LIMIT {
        return 0..text.len();
    }
    let page = ACCESS_TEXT_LIMIT / 2;
    let start = (caret / page * page).saturating_sub(page / 2);
    floor_char_boundary(text, start)..floor_char_boundary(text, start + ACCESS_TEXT_LIMIT)
}

fn measure(key: &Key, font: &Font, size: f64, height: f64) -> Rc<[AccessTextLine]> {
    let Key { text, part, .. } = key;
    let words = match key.masked {
        true => Vec::new(),
        false => access_word_starts(text, part.clone()),
    };
    let ends = (text[part.clone()].char_indices()).map(|(at, c)| part.start + at + c.len_utf8());
    let stops: Vec<usize> = std::iter::once(part.start).chain(ends).collect();
    let xs: Vec<f64> = with_pen_shaper(font, size, |shaper| {
        if text.chars().nth(EXACT_CHARACTERS).is_none() {
            return stops.iter().map(|&b| shaper.advance(&text[..b])).collect();
        }
        let mut run = PenRun::default();
        shaper.pen_positions(text, &mut run);
        stops.iter().map(|&b| run.x[b]).collect()
    });
    let mut lines = Vec::new();
    let mut first = 0;
    for (last, &end) in stops.iter().enumerate().skip(1) {
        if text.as_bytes()[end - 1] == b'\n' {
            lines.push((first, last));
            first = last;
        }
    }
    // What follows the last break, though it is nothing: the caret can be
    // there. A part that ends before its text does goes on instead.
    if first + 1 < stops.len() || part.end == text.len() {
        lines.push((first, stops.len() - 1));
    }
    let line = |(first, last): (usize, usize)| {
        let left = xs[first];
        let bounds = Rect::new(left, 0.0, (xs[last] - left).max(0.0), height);
        let boundaries = xs[first..=last].iter().map(|x| x - left).collect();
        AccessTextLine::new(text, stops[first]..stops[last], bounds, boundaries, &words)
    };
    lines.into_iter().map(line).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FONT_BYTES: &[u8] = include_bytes!("../../../demo/assets/CascadiaCode.ttf");

    thread_local! {
        static FONT: Font = Font::from_slice(FONT_BYTES).expect("font");
    }

    fn told(line: &AccessLine, text: &str, caret: usize) -> (Rc<[AccessTextLine]>, bool) {
        FONT.with(|font| line.lines(text.to_owned(), false, caret, font, 14.0))
    }

    #[test]
    fn line_breaks_end_lines_that_stand_side_by_side() {
        for (text, lines) in [
            ("", &[""][..]),
            ("a\nbc", &["a\n", "bc"]),
            ("a\n\n", &["a\n", "\n", ""]),
        ] {
            let (got, partial) = told(&AccessLine::default(), text, 0);
            let texts: Vec<_> = got.iter().map(AccessTextLine::text).collect();
            assert_eq!((texts.as_slice(), partial), (lines, false));
            for pair in got.windows(2) {
                let (a, b) = (pair[0].bounds(), pair[1].bounds());
                assert_eq!((a.x + a.width, a.y), (b.x, b.y));
            }
        }
    }

    #[test]
    fn a_huge_text_is_told_around_the_caret_and_its_ends_stay() {
        let text = "é1".repeat(ACCESS_TEXT_LIMIT);
        let line = AccessLine::default();
        for caret in [0, 120_000, 290_000, text.len()] {
            let (lines, partial) = told(&line, &text, caret);
            let range = lines[0].range();
            assert!(partial && range.contains(&caret) || range.end == caret);
            assert!(range.len() <= ACCESS_TEXT_LIMIT + 4);
            // At the very end of this text a page has just begun.
            if caret < text.len() {
                let moved = told(&line, &text, caret + 300).0;
                assert!(Rc::ptr_eq(&moved, &lines));
            }
        }
        // The text goes on after a part that ends in a line break.
        let mut broken = "a".repeat(ACCESS_TEXT_LIMIT - 1);
        broken.push_str("\nmore");
        let (lines, partial) = told(&line, &broken, 0);
        assert!(partial && lines.len() == 1);
    }
}
