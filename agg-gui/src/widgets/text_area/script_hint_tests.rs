//! Tests that a long row of a [`TextArea`] is measured and painted a piece at
//! a time under the script and direction of the whole row
//! ([`TextShapeHints`], `row_pens.rs`, `long_row.rs`), and a long paragraph
//! re-wrapped from an edit under the paragraph's (`wrap_resume.rs`): every
//! window measured and every cut painted takes them, and positions measured
//! by window equal those of the whole row, for rows that start in Latin and
//! go on in Cyrillic, Greek, CJK, Hangul or right-to-left text.
//!
//! Pacifico shapes text after a Hangul character unlike the Latin shaper does
//! (rustybuzz's Hangul shaper leaves contextual alternates off), so a window
//! of a Latin row starting in Korean measures otherwise unless it is shaped
//! under the row's script.

use std::sync::Arc;

use super::row_pens::{RowPens, LONG_ROW};
use super::wrap::{wrap_text_indexed, WrappedLine};
use super::wrap_harness::TestWrap;
use super::wrap_resume::LONG_PARAGRAPH;
use super::*;
use crate::color::Color;
use crate::tests::paint_recorder::PaintRecorder;
use crate::text::{
    record_pen_hints, with_pen_shaper, PenRun, TextDirection, TextScript, TextShapeHints,
};
use crate::widget::Widget;
use crate::widgets::text_field_core::floor_char_boundary;

/// Pieces of a row that starts in Latin and goes on in other scripts, with
/// the code ligatures, kerning pairs and Latin ligatures their shaping can
/// change.
const MIXED: &[&str] = &[
    "\u{3A9}\u{3BC}\u{3AD}\u{3B3}\u{3B1} ",
    "\u{416}\u{443}\u{43A} ",
    "\u{65E5}\u{672C}\u{8A9E}",
    "\u{3072}\u{3089}\u{30AB}\u{30BF}",
    "->",
    "=>",
    "!=",
    "fi",
    "AV",
    "To",
    " ",
    "word ",
    "0x1F, ",
];

/// Korean before a code ligature and a Latin ligature: a window starting
/// in it is shaped by the Hangul shaper unless it takes the row's script.
const HANGUL: &str = "\u{D55C}\u{AE00} -> fi ";

/// Hebrew.
const HEBREW: &[&str] = &[
    "\u{5E9}\u{5DC}\u{5D5}\u{5DD} ",
    "\u{5E2}\u{5D5}\u{5DC}\u{5DD}",
];

/// A deterministic generator (64-bit LCG), so failures replay.
struct Lcg(u64);

impl Lcg {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) % n.max(1) as u64) as usize
    }
}

/// `lead` and then pieces of `pieces` at random, at least `bytes` long.
fn row_text(lead: &str, pieces: &[&str], bytes: usize, seed: u64) -> String {
    let mut rng = Lcg(seed);
    let mut text = lead.to_owned();
    while text.len() < bytes {
        text.push_str(pieces[rng.below(pieces.len())]);
    }
    text
}

fn font(bytes: &'static [u8]) -> Arc<Font> {
    Arc::new(Font::from_slice(bytes).expect("font"))
}

fn pacifico() -> Arc<Font> {
    font(include_bytes!("../../../../demo/assets/Pacifico.ttf"))
}

fn fonts() -> Vec<(&'static str, Arc<Font>)> {
    vec![
        (
            "cascadia",
            font(include_bytes!("../../../../demo/assets/CascadiaCode.ttf")),
        ),
        (
            "liberation",
            font(include_bytes!(
                "../../../../demo/assets/LiberationSans-Regular.ttf"
            )),
        ),
        ("pacifico", pacifico()),
        ("ui", Arc::new(crate::fonts::standard_ui_font())),
    ]
}

fn row(text: &str) -> WrappedLine {
    WrappedLine {
        start: 0,
        end: text.len(),
        text: text.to_owned(),
        hard_break: false,
        pens: Default::default(),
    }
}

/// Char boundaries spread over `text`, its ends included.
fn boundaries(text: &str, n: usize, seed: u64) -> Vec<usize> {
    let mut rng = Lcg(seed);
    let mut out: Vec<usize> = (0..n)
        .map(|_| floor_char_boundary(text, rng.below(text.len() + 1)))
        .collect();
    out.extend([0, text.len()]);
    out
}

fn assert_close(got: f64, want: f64, what: &str) {
    assert!((got - want).abs() < 1e-6, "{what}: {got} against {want}");
}

/// Every position the checkpoints of `text` give (a caret's x, a cut's pen)
/// is where the whole row puts it: the measure of the whole prefix, and
/// the pen of one shaping of the whole row.
fn check_row_by_window(name: &str, font: &Font, text: &str) {
    let size = 14.0;
    let mut pens = RowPens::default();
    for col in boundaries(text, 40, 7) {
        let want = measure_advance(font, &text[..col], size);
        let got = with_pen_shaper(font, size, |s| pens.prefix_x(text, &text[..col], s));
        assert_close(got, want, &format!("{name} caret at byte {col}"));
    }
    let mut run = PenRun::default();
    with_pen_shaper(font, size, |s| s.pen_positions(text, &mut run));
    let last = run.x[text.len()];
    for x in [0.5, 900.0, 5000.0, last * 0.6, last - 3.0] {
        let (b, pen) = with_pen_shaper(font, size, |s| pens.cluster_at_or_before(text, x, s));
        assert!(run.cluster_start[b], "{name}: {b} starts a cluster");
        assert_close(pen, run.x[b], &format!("{name} pen at byte {b}"));
    }
}

#[test]
fn windows_of_a_long_row_measure_as_the_whole_row_in_every_script() {
    for (name, font) in fonts() {
        let ta = TextArea::new(Arc::clone(&font)).with_font_size(14.0);
        let text = row_text("let total -> ", MIXED, 3 * LONG_ROW, 11);
        let line = row(&text);
        assert!(
            super::long_row::is_long(&line.as_row()),
            "{name}: by window"
        );
        for col in boundaries(&text, 40, 3) {
            let want = measure_advance(&font, &text[..col], 14.0);
            let got = ta.row_prefix_x(&line.as_row(), &text[..col]);
            assert_close(got, want, &format!("{name} at byte {col}"));
        }
        let want = measure_advance(&font, &text, 14.0);
        assert_close(ta.row_width(&line.as_row()), want, &format!("{name} width"));
        check_row_by_window(name, &font, &text);
    }
}

/// A Latin row going on in Korean: a window starting in Korean is shaped by
/// the Hangul shaper unless it takes the row's script, and Pacifico measures
/// it otherwise then.
#[test]
fn windows_of_a_latin_row_starting_in_korean_measure_as_the_whole_row() {
    let font = pacifico();
    let lone = HANGUL.trim_end();
    assert_ne!(
        measure_advance(&font, lone, 14.0),
        measure_advance(&font, &format!("a{lone}"), 14.0) - measure_advance(&font, "a", 14.0),
        "setup: the Hangul shaper measures it otherwise"
    );
    // Most windows start before the row's next Korean letter.
    let text = row_text("fit -> ", &[HANGUL], 3 * LONG_ROW, 5);
    check_row_by_window("pacifico", &font, &text);
}

/// A right-to-left row, and a Latin row holding right-to-left text: measured
/// by window under the row's script and direction, every caret position and
/// pen is the whole row's.
#[test]
fn an_rtl_long_row_keeps_its_caret_positions_by_window() {
    let pieces: Vec<&str> = HEBREW.iter().chain([&" ", &"12", &"ab"]).copied().collect();
    for (name, font) in fonts() {
        let hebrew = row_text("\u{5E9}", &pieces, 3 * LONG_ROW, 9);
        assert_eq!(
            TextShapeHints::of_text(&hebrew).direction,
            Some(TextDirection::RightToLeft)
        );
        check_row_by_window(name, &font, &hebrew);
        let latin_first = row_text("abc ", &pieces, 3 * LONG_ROW, 4);
        check_row_by_window(name, &font, &latin_first);
    }
}

/// Digits in one colour, the rest uncoloured.
struct Digits;

impl StatefulHighlighter for Digits {
    type State = ();
    fn highlight_line(&self, line: &str, _: &()) -> (Vec<HighlightSpan>, ()) {
        let spans = line
            .char_indices()
            .filter(|(_, c)| c.is_ascii_digit())
            .map(|(i, _)| (i, i + 1, Color::rgb(0.2, 0.8, 0.2)))
            .collect();
        (spans, ())
    }
}

/// Every piece of `text` shaped by a pen shaper (more than one character:
/// a single character is measured on its own, as the character walk of a
/// click measures it; not the whole row, which takes its own) took `hints`;
/// some did.
fn assert_pieces_hinted(
    what: &str,
    text: &str,
    shaped: &[(String, TextShapeHints)],
    hints: TextShapeHints,
) {
    let pieces: Vec<_> = shaped
        .iter()
        .filter(|(t, _)| t.chars().nth(1).is_some() && t != text && text.contains(t.as_str()))
        .collect();
    assert!(!pieces.is_empty(), "{what}: windows were measured");
    for (t, h) in pieces {
        assert_eq!(*h, hints, "{what}: window {:?}..", &t[..t.len().min(12)]);
    }
}

#[test]
fn windows_and_painted_cuts_of_a_long_row_take_the_rows_script_and_direction() {
    let font = pacifico();
    let text = row_text("fit -> ", MIXED, 40 * LONG_ROW, 2);
    let hints = TextShapeHints::of_text(&text);
    assert_eq!(
        hints,
        TextShapeHints::new(Some(TextScript::LATIN), Some(TextDirection::LeftToRight))
    );
    for highlight in [false, true] {
        let at = floor_char_boundary(&text, text.len() / 2);
        let (mut ta, shaped) = record_pen_hints(|| {
            let ta = TextArea::new(Arc::clone(&font))
                .with_font_size(14.0)
                .with_word_wrap(false)
                .with_text(&text);
            let mut ta = if highlight {
                ta.with_stateful_highlighter(Digits)
            } else {
                ta
            };
            ta.layout(Size::new(400.0, 120.0));
            ta.set_anchor_and_caret(at, at);
            ta.ensure_cursor_visible();
            ta.layout(Size::new(400.0, 120.0));
            ta
        });
        assert!(ta.h_offset > 1000.0, "scrolled sideways");
        assert_pieces_hinted(&format!("layout {highlight}"), &text, &shaped, hints);
        let mut rec = PaintRecorder::new();
        let ((), shaped) = record_pen_hints(|| ta.paint(&mut rec));
        assert_pieces_hinted(&format!("paint {highlight}"), &text, &shaped, hints);
        // Every text drawn is a cut of the row, drawn with its hints.
        assert!(!rec.texts.is_empty(), "drawn");
        assert_eq!(
            rec.texts.len(),
            rec.text_hints.len(),
            "{highlight}: all hinted"
        );
        for (t, h) in &rec.text_hints {
            assert!(text.contains(t.as_str()), "a cut of the row");
            assert_eq!(*h, hints, "{highlight}: cut {t:?}");
        }
    }
}

/// A keystroke in a long paragraph re-wraps from the edit shaping windows of
/// the paragraph, each under the paragraph's script and direction, and makes
/// the rows a whole wrap makes.
#[test]
fn a_paragraph_rewrapped_from_its_edit_shapes_its_windows_under_its_script() {
    for (name, font) in fonts() {
        let mut text = row_text("fit -> ", MIXED, LONG_PARAGRAPH + 6000, 8);
        let hints = TextShapeHints::of_text(&text);
        let mut cache = TestWrap::default();
        cache.update(&font, &text, 14.0, 300.0);
        // Read the rows, wrapping the line as a view over it would.
        assert!(cache.rows().len() > 10, "{name}: setup, the line wraps");
        let at = floor_char_boundary(&text, text.len() / 2);
        text.insert_str(at, "\u{416}=>");
        let before = cache.rows_resumed;
        let (_, shaped) = record_pen_hints(|| cache.update(&font, &text, 14.0, 300.0));
        assert!(
            cache.rows_resumed > before,
            "{name}: re-wrapped from the edit"
        );
        assert_pieces_hinted(name, &text, &shaped, hints);
        let rows = |lines: &[WrappedLine]| -> Vec<(usize, usize)> {
            lines.iter().map(|l| (l.start, l.end)).collect()
        };
        assert_eq!(
            rows(&cache.rows()),
            rows(&wrap_text_indexed(&font, &text, 14.0, 300.0)),
            "{name}"
        );
    }
}

/// An edit before the character that decided a row's hints changes them:
/// the checkpoints carried over the edit are those of the new script, and
/// an edit after it keeps them.
#[test]
fn checkpoints_carried_over_an_edit_follow_the_rows_new_script() {
    let font = pacifico();
    let size = 14.0;
    let mut text = row_text("12 -> ", &[HANGUL], 3 * LONG_ROW, 3);
    let mut pens = RowPens::default();
    with_pen_shaper(&font, size, |s| pens.width(&text, s));
    assert_eq!(pens.hints(&text).script, Some(TextScript::HANGUL));
    // (edit start, old end, text put in)
    for (a, b, piece) in [(0, 0, "fi"), (40, 44, "x"), (0, 2, "")] {
        let old_len = text.len();
        let b = floor_char_boundary(&text, b);
        let a = floor_char_boundary(&text, a);
        text.replace_range(a..b, piece);
        let edit = (a, b, b + text.len() - old_len);
        pens = with_pen_shaper(&font, size, |s| pens.follow_edit(&text, edit, s));
        assert_eq!(
            pens.hints(&text),
            TextShapeHints::of_text(&text),
            "{piece:?}"
        );
        for col in boundaries(&text, 12, 1) {
            let want = measure_advance(&font, &text[..col], size);
            let got = with_pen_shaper(&font, size, |s| pens.prefix_x(&text, &text[..col], s));
            assert_close(got, want, &format!("after {piece:?} at byte {col}"));
        }
    }
}
