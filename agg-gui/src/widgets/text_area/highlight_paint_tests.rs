//! Tests of [`TextArea::paint_highlighted_line`](super::TextArea) (`highlight.rs`):
//! where each colour segment is drawn, and that a long unwrapped highlighted
//! line costs what is on screen rather than its length.
//!
//! Each segment must start where a drawing of the whole line puts its first
//! byte, `x0` plus that byte's pen in one shaping of the line (`row_x.rs`),
//! which is where the caret and the selection (`geometry.rs`,
//! `widget_impl.rs`) put that byte, and be shaped under the line's script
//! and direction; the position tests hold the paint to that for a code font
//! with ligatures (Cascadia Code), a proportional UI font, a script font
//! whose shaping a segment starting in another script changes (Pacifico)
//! and text of multi-byte clusters. A paint shapes the line once, and a
//! second paint of it not at all.
//! The cost test paints a long highlighted line in an unwrapped area and
//! counts the segments drawn and the texts shaped: measuring every segment's
//! prefix from the start of the line makes the paint quadratic in the line's
//! length (seconds for a 2 KB line; a minified JSON file never paints).

use std::sync::Arc;

use super::*;
use crate::color::Color;
use crate::tests::paint_recorder::PaintRecorder;
use crate::text::{shaping_count, with_pen_shaper, PenRun, TextShapeHints};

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
/// and check every segment against a drawing of the whole line: drawn at
/// the pen of its first byte (between the pens of the ends of a cluster it
/// starts inside), under the line's hints.
fn assert_segments_at_row_pens(font: Arc<Font>, size: f64, text: &str) {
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
    let mut run = PenRun::default();
    with_pen_shaper(&font, size, |s| s.pen_positions(text, &mut run));
    for ((drawn, x, _), (s, e, _)) in rec.texts.iter().zip(&segments) {
        assert_eq!(drawn, &text[*s..*e]);
        let s = *s;
        let (lo, hi) = if run.cluster_start[s] {
            (run.x[s], run.x[s])
        } else {
            let c = (0..s).rev().find(|&c| run.cluster_start[c]).unwrap_or(0);
            (run.x[c], run.x[run.next_cluster(s)])
        };
        assert!(
            *x >= x0 + lo - 1e-6 && *x <= x0 + hi + 1e-6,
            "segment {drawn:?} at byte {s} drawn at {x}, painted at {}..{}",
            x0 + lo,
            x0 + hi
        );
    }
    let hints = TextShapeHints::of_text(text);
    assert_eq!(rec.text_hints.len(), segments.len(), "every segment hinted");
    for (drawn, h) in &rec.text_hints {
        assert_eq!(*h, hints, "segment {drawn:?} under the line's hints");
    }
}

#[test]
fn code_font_segments_start_where_the_text_before_them_ends() {
    // Cascadia Code's contextual alternates join `->`, `==`, `!=`, `::`.
    let text = "fn main() -> Result<(), Error> { let x_1 = a::b(42) != 7 && y == 0x1F; }";
    assert_segments_at_row_pens(cascadia(), 14.0, text);
}

#[test]
fn proportional_font_segments_start_where_the_text_before_them_ends() {
    // Pairs a proportional face kerns, split and not split by colour.
    let text = "AVATAR Tow 1To LT 7AV, WAVE yo; Ty.T, \"Vowel\" 11 AW";
    assert_segments_at_row_pens(Arc::new(crate::fonts::standard_ui_font()), 17.0, text);
}

#[test]
fn multi_byte_clusters_keep_their_segment_positions() {
    // Accents, a combining mark, CJK and an emoji around coloured words.
    let text = "café naïve e\u{301}t 漢字 x1 🙂 ok2 Ωmega 3";
    assert_segments_at_row_pens(Arc::new(crate::fonts::standard_ui_font()), 15.0, text);
}

/// A Latin line going on in Korean, Greek and Cyrillic, in a script font
/// whose contextual forms the Hangul shaper leaves off: a segment starting
/// in another script is shaped, and placed, as the whole line shapes it.
#[test]
fn script_font_segments_take_the_lines_script() {
    let pacifico = Arc::new(
        Font::from_slice(include_bytes!("../../../../demo/assets/Pacifico.ttf"))
            .expect("Pacifico parses"),
    );
    let text = "fit -> \u{D55C}\u{AE00} -> fi 12 \u{3A9}\u{3BC}\u{3AD}\u{3B3}\u{3B1} 7 \u{416}\u{443}\u{43A} To AV";
    assert_segments_at_row_pens(pacifico, 16.0, text);
}

/// A highlighted line led by right-to-left text. Until there is a bidi pass,
/// its Latin and digit segments are drawn left to right, each shaped as it
/// is on its own rather than mirrored under the line's right-to-left hints
/// ("name" drawn as "eman", "42" as "24"), and every segment starts at the
/// x the caret and a click use for its first byte on that line.
#[test]
fn latin_and_digit_segments_of_a_right_to_left_line_read_left_to_right() {
    let font = Arc::new(crate::fonts::standard_ui_font());
    let size = 15.0;
    let text = "\u{5E9}\u{5DC}\u{5D5}\u{5DD} name 42 \u{5E2}\u{5D5}\u{5DC}\u{5DD} AV 7";
    let ta = TextArea::new(Arc::clone(&font)).with_font_size(size);
    let mut rec = PaintRecorder::new();
    let (x0, spans) = (7.25, spans_of(text));
    let all = (f64::NEG_INFINITY, f64::INFINITY);
    ta.paint_highlighted_line(&mut rec, text, &spans, x0, 20.0, BASE, all);
    let ids = |t: &str, h: &TextShapeHints| -> Vec<u16> {
        crate::text::shape_glyphs_with(&font, t, size, h)
            .iter()
            .map(|g| g.glyph_id)
            .collect()
    };
    let rtl = TextShapeHints::of_text(text);
    assert_ne!(
        ids("name", &rtl),
        ids("name", &TextShapeHints::default()),
        "setup: the line's hints mirror Latin"
    );
    let mut checked = 0;
    for (drawn, hints) in &rec.text_hints {
        if drawn.is_ascii() && drawn.chars().any(|c| c.is_ascii_alphanumeric()) {
            let alone = ids(drawn, &TextShapeHints::default());
            assert_eq!(ids(drawn, hints), alone, "{drawn:?} drawn mirrored");
            checked += 1;
        }
    }
    assert_eq!(checked, 4, "name, 42, AV and 7 are drawn");
    let line = super::wrap::WrappedLine {
        start: 0,
        end: text.len(),
        text: text.to_owned(),
        hard_break: false,
        pens: Default::default(),
    };
    let segments = super::highlight::segment_highlight(text, &spans, BASE);
    assert_eq!(rec.texts.len(), segments.len(), "every segment is drawn");
    for ((drawn, x, _), (s, _, _)) in rec.texts.iter().zip(&segments) {
        let caret = x0 + ta.row_caret_x(&line.as_row(), &text[..*s]);
        assert!((x - caret).abs() < 1e-6, "{drawn:?} at {x}, caret {caret}");
        let click = ta.row_nearest_boundary(&line.as_row(), caret - x0);
        assert_eq!(click, *s, "a click at {drawn:?}'s start");
    }
}

/// A highlighted line is shaped once for its pens, and painting it again
/// shapes it no more.
#[test]
fn a_highlighted_line_is_shaped_once_across_paints() {
    let font = Arc::new(crate::fonts::standard_ui_font());
    let ta = TextArea::new(font).with_font_size(13.0);
    let text = "let shaped_once = 1 + 2; // AV To Wa";
    let spans = spans_of(text);
    let paint = || {
        let mut rec = PaintRecorder::new();
        let all = (f64::NEG_INFINITY, f64::INFINITY);
        ta.paint_highlighted_line(&mut rec, text, &spans, 3.0, 20.0, BASE, all);
    };
    let before = super::row_x::short_shapings();
    paint();
    assert_eq!(super::row_x::short_shapings() - before, 1, "shaped once");
    paint();
    assert_eq!(super::row_x::short_shapings() - before, 1, "kept");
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
