//! Tests of [`TextArea::paint_highlighted_line`](super::TextArea) (`highlight.rs`):
//! where each colour segment is drawn, and that a long unwrapped highlighted
//! line costs what is on screen rather than its length.
//!
//! Each segment must start where the text before it ends, `x0` plus the
//! advance of `text[..s]` (`measure_advance`), which is where the caret and
//! the selection (`geometry.rs`, `widget_impl.rs`) put that byte; the
//! position tests hold the paint to that for a code font with ligatures
//! (Cascadia Code), a proportional UI font and text of multi-byte clusters.
//! The cost test paints a long highlighted line in an unwrapped area and
//! counts the segments drawn and the texts shaped: measuring every segment's
//! prefix from the start of the line makes the paint quadratic in the line's
//! length (seconds for a 2 KB line; a minified JSON file never paints).

use std::sync::Arc;

use super::*;
use crate::color::Color;
use crate::tests::paint_recorder::PaintRecorder;
use crate::text::shaping_count;

const CASCADIA: &[u8] = include_bytes!("../../../../demo/assets/CascadiaCode.ttf");
const BASE: Color = Color::rgb(0.9, 0.9, 0.9);
const KEYWORD: Color = Color::rgb(0.8, 0.2, 0.2);
const NUMBER: Color = Color::rgb(0.2, 0.8, 0.2);

fn cascadia() -> Arc<Font> {
    Arc::new(Font::from_slice(CASCADIA).expect("Cascadia Code parses"))
}

/// A toy highlighter: words of letters in one colour, digits in another,
/// everything else (spaces, punctuation, operators) left to the base colour.
fn spans_of(text: &str) -> Vec<(usize, usize, Color)> {
    let mut spans = Vec::new();
    let mut run: Option<(usize, bool)> = None;
    for (i, c) in text
        .char_indices()
        .chain(std::iter::once((text.len(), ' ')))
    {
        let kind = if c.is_alphabetic() || c == '_' {
            Some(false)
        } else if c.is_ascii_digit() {
            Some(true)
        } else {
            None
        };
        match (run, kind) {
            (Some((_, a)), Some(b)) if a == b => {}
            (Some((s, digits)), _) => {
                spans.push((s, i, if digits { NUMBER } else { KEYWORD }));
                run = kind.map(|k| (i, k));
            }
            (None, _) => run = kind.map(|k| (i, k)),
        }
    }
    spans
}

/// Paint `text` with [`spans_of`] through the production path, unclipped,
/// and check every segment against the advance of the text before it.
fn assert_segments_at_prefix_advances(font: Arc<Font>, size: f64, text: &str) {
    let ta = TextArea::new(Arc::clone(&font)).with_font_size(size);
    let mut rec = PaintRecorder::new();
    let x0 = 7.25;
    let spans = spans_of(text);
    ta.paint_highlighted_line(
        &mut rec,
        text,
        &spans,
        x0,
        20.0,
        BASE,
        (f64::NEG_INFINITY, f64::INFINITY),
    );
    let segments = super::highlight::segment_highlight(text, &spans, BASE);
    assert_eq!(rec.texts.len(), segments.len(), "every segment is drawn");
    for ((drawn, x, _), (s, e, _)) in rec.texts.iter().zip(&segments) {
        assert_eq!(drawn, &text[*s..*e]);
        let want = x0 + measure_advance(&font, &text[..*s], size);
        assert!(
            (x - want).abs() < 1e-6,
            "segment {:?} at byte {s} drawn at {x}, its prefix ends at {want}",
            &text[*s..*e]
        );
    }
}

#[test]
fn code_font_segments_start_where_the_text_before_them_ends() {
    // Cascadia Code's contextual alternates join `->`, `==`, `!=`, `::`.
    let text = "fn main() -> Result<(), Error> { let x_1 = a::b(42) != 7 && y == 0x1F; }";
    assert_segments_at_prefix_advances(cascadia(), 14.0, text);
}

#[test]
fn proportional_font_segments_start_where_the_text_before_them_ends() {
    // Pairs a proportional face kerns, split and not split by colour.
    let text = "AVATAR Tow 1To LT 7AV, WAVE yo; Ty.T, \"Vowel\" 11 AW";
    assert_segments_at_prefix_advances(Arc::new(crate::fonts::standard_ui_font()), 17.0, text);
}

#[test]
fn multi_byte_clusters_keep_their_segment_positions() {
    // Accents, a combining mark, CJK and an emoji around coloured words.
    let text = "café naïve e\u{301}t 漢字 x1 🙂 ok2 Ωmega 3";
    assert_segments_at_prefix_advances(Arc::new(crate::fonts::standard_ui_font()), 15.0, text);
}

/// An unwrapped 300 x 100 area holding one highlighted line of `words`
/// numbered words, painted once into a recorder.
fn paint_long_line(words: usize, caret_at_end: bool) -> (PaintRecorder, u64) {
    let line: String = (0..words).map(|i| format!("w{i} ")).collect();
    let mut ta = TextArea::new(cascadia())
        .with_font_size(14.0)
        .with_word_wrap(false)
        .with_text(&line)
        .with_highlighter(spans_of);
    ta.set_bounds(Rect::new(0.0, 0.0, 300.0, 100.0));
    ta.layout(Size::new(300.0, 100.0));
    if caret_at_end {
        ta.set_cursor_to_end();
        ta.ensure_cursor_visible();
        ta.layout(Size::new(300.0, 100.0));
    }
    let mut rec = PaintRecorder::new();
    let before = shaping_count();
    ta.paint(&mut rec);
    (rec, shaping_count() - before)
}

#[test]
fn a_long_unwrapped_highlighted_line_draws_only_what_is_in_view() {
    // About 9 KB and 2000 coloured words, of which a 300 px view shows a few
    // dozen glyphs: the paint draws and shapes about that many segments.
    let (rec, shaped) = paint_long_line(2000, false);
    assert!(
        !rec.texts.is_empty() && rec.texts.len() < 80,
        "{} segments drawn for a 300 px view",
        rec.texts.len()
    );
    assert!(
        shaped < 200,
        "{shaped} texts shaped to paint the start of a long line"
    );
    assert!(
        rec.texts.iter().any(|(t, _, _)| t == "0"),
        "the first word is in view"
    );
}

#[test]
fn a_long_line_scrolled_to_its_end_draws_only_the_end() {
    let (rec, _) = paint_long_line(2000, true);
    assert!(
        !rec.texts.is_empty() && rec.texts.len() < 80,
        "{} segments drawn for a 300 px view",
        rec.texts.len()
    );
    // The last word is in view, the first is not (the highlighter colours
    // a word's letter and its digits apart: `w0` is drawn as `w` and `0`).
    assert!(rec.texts.iter().any(|(t, _, _)| t == "1999"));
    assert!(!rec.texts.iter().any(|(t, _, _)| t == "0"));
}
