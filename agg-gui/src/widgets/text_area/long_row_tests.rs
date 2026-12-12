//! Tests for measuring and painting long rows (`long_row.rs`, `row_pens.rs`):
//! every position the checkpoints give (the caret, a selection edge, the
//! width an alignment uses, the pen a cut paint starts at) is where measuring
//! the whole prefix puts it, to 1e-6, for a code font with ligatures, a
//! kerned proportional font and the UI font, over ASCII, multi-byte text,
//! combining accents, emoji and tabs, before and after edits; the caret is
//! drawn, and a colour segment painted, at the pen a drawing of the whole
//! row puts the boundary's glyph at, and a click picks the boundary whose
//! pen is nearest (`row_x.rs`); and an unwrapped megabyte-long line paints
//! only what is in view.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use super::click_pen_tests::painted_pen;
use super::row_pens::LONG_ROW;
use super::wrap::WrappedLine;
use super::*;
use crate::color::Color;
use crate::event::{Event, Key, Modifiers};
use crate::tests::paint_recorder::PaintRecorder;
use crate::text::{with_pen_shaper, PenRun};
use crate::widget::Widget;
use crate::widgets::text_field_core::floor_char_boundary;

fn emoji() -> Arc<Font> {
    Arc::new(
        Font::from_slice(include_bytes!(
            "../../../../demo/assets/NotoEmoji-Regular.ttf"
        ))
        .expect("emoji font"),
    )
}

fn fonts() -> Vec<(&'static str, Arc<Font>)> {
    let with_emoji = |bytes: &'static [u8]| {
        Arc::new(
            Font::from_slice(bytes)
                .expect("font")
                .with_fallback(emoji()),
        )
    };
    vec![
        (
            "cascadia",
            with_emoji(include_bytes!("../../../../demo/assets/CascadiaCode.ttf")),
        ),
        (
            "liberation",
            with_emoji(include_bytes!(
                "../../../../demo/assets/LiberationSans-Regular.ttf"
            )),
        ),
        ("ui", Arc::new(crate::fonts::standard_ui_font())),
    ]
}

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

const PIECES: &[&str] = &[
    "{\"id\":1,\"v\":[2.5,true]},",
    "->",
    "!=",
    "AV",
    "To",
    "Wa",
    " ",
    "word ",
    "\t",
    "é",
    "日本語",
    "e\u{301}",
    "\u{1F469}\u{200D}\u{1F4BB}",
    "fi",
];

fn long_text(seed: u64, bytes: usize) -> String {
    let mut rng = Lcg(seed);
    let mut text = String::new();
    while text.len() < bytes {
        text.push_str(PIECES[rng.below(PIECES.len())]);
    }
    text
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

/// Char boundaries of `text` spread over it, the ends included.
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

#[test]
fn long_row_positions_are_the_whole_prefix_measure() {
    for (name, font) in fonts() {
        let size = 14.0;
        let ta = TextArea::new(Arc::clone(&font)).with_font_size(size);
        let text = long_text(9, 3 * LONG_ROW);
        let line = row(&text);
        for col in boundaries(&text, 40, 2) {
            let want = measure_advance(&font, &text[..col], size);
            let got = ta.row_prefix_x(&line.as_row(), &text[..col]);
            assert_close(got, want, &format!("{name} at byte {col}"));
        }
        let want = measure_advance(&font, &text, size);
        assert_close(ta.row_width(&line.as_row()), want, &format!("{name} width"));
        // Past the row's text, into whitespace its text leaves out.
        let longer = format!("{text}   ");
        let want = measure_advance(&font, &longer, size);
        assert_close(ta.row_prefix_x(&line.as_row(), &longer), want, name);
    }
}

#[test]
fn checkpoints_carried_over_an_edit_keep_the_whole_prefix_measure() {
    for (name, font) in fonts() {
        let size = 13.0;
        let mut text = long_text(4, 4 * LONG_ROW);
        let mut rng = Lcg(77);
        let mut pens = super::row_pens::RowPens::default();
        with_pen_shaper(&font, size, |s| pens.width(&text, s));
        for step in 0..12 {
            let a = floor_char_boundary(&text, rng.below(text.len()));
            let b = floor_char_boundary(&text, a + rng.below(9)).max(a);
            let piece = PIECES[rng.below(PIECES.len())];
            let old_len = text.len();
            text.replace_range(a..b, piece);
            let edit = (a, b, b + text.len() - old_len);
            pens = with_pen_shaper(&font, size, |s| pens.follow_edit(&text, edit, s));
            for col in boundaries(&text, 12, step) {
                let want = measure_advance(&font, &text[..col], size);
                let got = with_pen_shaper(&font, size, |s| pens.prefix_x(&text, &text[..col], s));
                assert_close(got, want, &format!("{name} step {step} at {col}"));
            }
            let want = measure_advance(&font, &text, size);
            let got = with_pen_shaper(&font, size, |s| pens.width(&text, s));
            assert_close(got, want, &format!("{name} step {step} width"));
        }
    }
}

/// The pens of one drawing of all of `text` (`fill_text` shapes a row so).
fn whole_row(font: &Font, size: f64, text: &str) -> PenRun {
    let mut run = PenRun::default();
    with_pen_shaper(font, size, |s| s.pen_positions(text, &mut run));
    run
}

/// Check boundary `b` of `text`, placed at `got` (from the row's start),
/// against a drawing of the whole row: a cluster start at its pen, a
/// boundary inside a cluster at its even share of the cluster
/// ([`painted_pen`]).
fn assert_at_painted(text: &str, run: &PenRun, b: usize, got: f64, what: &str) {
    assert_close(got, painted_pen(text, run, b), what);
}

/// Check that a click at `x` that picked boundary `got`, whose caret is at
/// `got_x`, picked one no farther from `x` than any boundary of the painted
/// row (inside clusters too), and that its caret is where the row paints it.
fn assert_nearest(text: &str, run: &PenRun, x: f64, got: usize, got_x: f64, what: &str) {
    assert_at_painted(text, run, got, got_x, what);
    let best = text
        .char_indices()
        .map(|(b, _)| b)
        .chain(std::iter::once(text.len()))
        .map(|b| (painted_pen(text, run, b) - x).abs())
        .fold(f64::INFINITY, f64::min);
    assert!(
        (got_x - x).abs() <= best + 1e-6,
        "{what}: picked {got} at {got_x}, a boundary is {best} from {x}"
    );
}

#[test]
fn a_click_on_a_long_row_picks_the_boundary_painted_nearest() {
    for (name, font) in fonts() {
        let size = 14.0;
        let ta = TextArea::new(Arc::clone(&font)).with_font_size(size);
        let text = long_text(21, 2 * LONG_ROW);
        let line = row(&text);
        let run = whole_row(&font, size, &text);
        let width = run.x[text.len()];
        let mut rng = Lcg(5);
        let mut xs: Vec<f64> = (0..30)
            .map(|_| rng.below(1_000_000) as f64 / 1e6 * (width + 40.0) - 20.0)
            .collect();
        xs.extend([0.0, width, width + 100.0]);
        for x in xs {
            let got = ta.row_nearest_boundary(&line.as_row(), x);
            let got_x = ta.row_caret_x(&line.as_row(), &text[..got]);
            assert_nearest(&text, &run, x, got, got_x, &format!("{name} at x {x}"));
        }
    }
}

#[test]
fn the_cut_paint_starts_at_the_pen_of_a_whole_row_drawing() {
    for (name, font) in fonts() {
        let size = 14.0;
        let text = long_text(13, 3 * LONG_ROW);
        let mut run = PenRun::default();
        with_pen_shaper(&font, size, |s| s.pen_positions(&text, &mut run));
        let mut pens = super::row_pens::RowPens::default();
        for x in [0.5, 900.0, 5000.0, 17_000.0, run.x[text.len()] - 3.0] {
            let (b, pen) = with_pen_shaper(&font, size, |s| pens.cluster_at_or_before(&text, x, s));
            assert!(run.cluster_start[b], "{name}: {b} starts a cluster");
            assert_close(pen, run.x[b], &format!("{name} pen at {b}"));
            assert!(pen <= x, "{name}");
            let next = (b + 1..=text.len()).find(|&i| run.cluster_start[i]);
            assert!(
                next.is_none_or(|n| run.x[n] > x || n == text.len()),
                "{name}: last at or before {x}"
            );
            let end = with_pen_shaper(&font, size, |s| pens.cluster_at_or_after(&text, x, s));
            assert!(
                run.cluster_start[end] && run.x[end] >= x - 1e-6,
                "{name}: {end}"
            );
        }
    }
}

/// Letters in one colour, digits in another, the rest uncoloured; carried
/// between lines as nothing.
struct Words;

const KEYWORD: Color = Color::rgb(0.8, 0.2, 0.2);
const NUMBER: Color = Color::rgb(0.2, 0.8, 0.2);

impl StatefulHighlighter for Words {
    type State = ();
    fn highlight_line(&self, line: &str, _: &()) -> (Vec<HighlightSpan>, ()) {
        let mut spans = Vec::new();
        let mut run: Option<(usize, bool)> = None;
        for (i, c) in line
            .char_indices()
            .chain(std::iter::once((line.len(), ' ')))
        {
            let kind = if c.is_alphabetic() {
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
        (spans, ())
    }
}

/// An unwrapped 400 x 120 area on `text`, laid out with the caret at `at`.
fn unwrapped(font: Arc<Font>, text: &str, at: usize, highlight: bool) -> TextArea {
    let ta = TextArea::new(font)
        .with_font_size(14.0)
        .with_word_wrap(false)
        .with_text(text);
    let mut ta = if highlight {
        ta.with_stateful_highlighter(Words)
    } else {
        ta
    };
    ta.layout(Size::new(400.0, 120.0));
    ta.set_anchor_and_caret(at, at);
    ta.ensure_cursor_visible();
    ta.layout(Size::new(400.0, 120.0));
    ta
}

#[test]
fn a_long_unwrapped_line_scrolled_sideways_paints_what_is_in_view_where_it_was() {
    for (name, font) in fonts() {
        let text = format!("{}\nshort", long_text(3, 40 * LONG_ROW));
        let at = floor_char_boundary(&text, text.len() / 2);
        for highlight in [false, true] {
            let mut ta = unwrapped(Arc::clone(&font), &text, at, highlight);
            assert!(ta.h_offset > 1000.0, "{name}: scrolled sideways");
            let mut rec = PaintRecorder::new();
            ta.paint(&mut rec);
            let line = &ta.cached_lines()[0];
            let x0 = ta.line_x_start(&line.as_row());
            let drawn: Vec<_> = rec.texts.iter().filter(|(t, _, _)| t != "short").collect();
            assert!(
                !drawn.is_empty() && drawn.len() < 200,
                "{name}: {} texts",
                drawn.len()
            );
            let bytes: usize = drawn.iter().map(|(t, _, _)| t.len()).sum();
            assert!(bytes < 2000, "{name}: {bytes} bytes drawn");
            // Each text is drawn where a drawing of the whole line has its
            // first byte.
            let mut run = PenRun::default();
            with_pen_shaper(&font, 14.0, |s| s.pen_positions(&line.text, &mut run));
            // The first text is found by its pen, the others follow it.
            let first_pen = drawn[0].1 - x0;
            let near = run.x.partition_point(|&p| p < first_pen - 1.0);
            let mut from = (near..run.x.len())
                .find(|&b| run.cluster_start[b] && line.text[b..].starts_with(drawn[0].0.as_str()))
                .expect("the first drawn text is the line's");
            for (i, (t, x, _)) in drawn.iter().enumerate() {
                assert!(
                    line.text[from..].starts_with(t.as_str()),
                    "{name}: contiguous"
                );
                let s = from;
                assert_at_painted(
                    &line.text,
                    &run,
                    s,
                    x - x0,
                    &format!("{name} {highlight}: {i}th text {t:?} at byte {s}"),
                );
                assert!(*x < 400.0 + 14.0, "{name}: drawn past the view");
                from = s + t.len();
            }
            // The drawn texts reach across the view.
            let (first_x, last) = (drawn[0].1, drawn[drawn.len() - 1]);
            let last_end = last.1 + measure_advance(&font, &last.0, 14.0);
            assert!(
                first_x <= ta.padding && last_end >= 400.0 - ta.padding,
                "{name}"
            );
        }
    }
}

#[test]
fn caret_and_click_on_a_long_unwrapped_line_after_typing() {
    for (name, font) in fonts() {
        // Trailing whitespace, which the row's text leaves out.
        let text = format!("{}  \t ", long_text(8, 10 * LONG_ROW));
        let at = floor_char_boundary(&text, text.len() * 3 / 4);
        let mut ta = unwrapped(Arc::clone(&font), &text, at, true);
        ta.on_event(&Event::FocusGained);
        for c in ['x', 'é', ' ', '7'] {
            ta.on_event(&Event::KeyDown {
                key: Key::Char(c),
                modifiers: Modifiers::default(),
            });
            ta.layout(Size::new(400.0, 120.0));
        }
        let now = ta.edit.borrow().text.clone();
        let cursor = ta.edit.borrow().cursor;
        let line = ta.cached_lines()[0].clone();
        let x0 = ta.line_x_start(&line.as_row());
        let run = whole_row(&font, 14.0, &line.text);
        assert!(line.text.len() < now.len(), "{name}: setup");
        let trailing = line.text.len()..=now.len();
        let checked = boundaries(&now, 10, 3).into_iter().chain([cursor]);
        for b in checked.chain(trailing) {
            let got = ta.pos_for_cursor(b).x - x0;
            let what = format!("{name} caret at {b}");
            if b <= line.text.len() {
                assert_at_painted(&line.text, &run, b, got, &what);
            } else {
                // Past the row's text, in the whitespace it leaves out and
                // does not paint: at the measure of the text through it
                // (`row_prefix_x`).
                assert_close(got, measure_advance(&font, &now[..b], 14.0), &what);
            }
        }
        // A click picks the boundary painted nearest it.
        let y = ta.line_baseline_y(0);
        for x in [5.0, 150.0, 333.0] {
            let got = ta.byte_offset_at(Point::new(x, y));
            let got_x = ta.pos_for_cursor(got).x - x0;
            let what = format!("{name} click at {x}");
            assert_nearest(&line.text, &run, x - x0, got, got_x, &what);
        }
    }
}

/// A muted part of a long row splits its drawing where the whole row's
/// segmentation (highlighting with the muted part over it) does.
#[test]
fn a_muted_part_of_a_long_row_paints_in_the_muted_colour() {
    let font = fonts().remove(0).1;
    let text = long_text(2, 3 * LONG_ROW);
    let range = Rc::new(Cell::new(Some((5, 25))));
    let mut ta = TextArea::new(font)
        .with_font_size(14.0)
        .with_word_wrap(false)
        .with_text(&text)
        .with_stateful_highlighter(Words)
        .with_muted_range(Rc::clone(&range));
    ta.layout(Size::new(400.0, 120.0));
    let line = ta.cached_lines()[0].clone();
    let base = Color::rgb(0.1, 0.1, 0.1);
    let muted = Color::rgb(0.5, 0.5, 0.5);
    let whole = super::highlight::segment_highlight(
        &line.text,
        &ta.line_spans(&line.as_row(), muted).expect("highlighted"),
        base,
    );
    let mut rec = PaintRecorder::new();
    ta.paint_long_row(
        &mut rec,
        &line.as_row(),
        8.0,
        20.0,
        base,
        muted,
        (8.0, 392.0),
    );
    // Each drawn text is a piece of one whole-row segment.
    let mut from = 0;
    for (t, _, _) in &rec.texts {
        let s = from + line.text[from..].find(t.as_str()).expect("the row's text");
        let seg = whole
            .iter()
            .find(|seg| seg.0 <= s && s < seg.1)
            .expect("a segment");
        assert!(s + t.len() <= seg.1, "{t:?} crosses a colour boundary");
        from = s + t.len();
    }
}

/// The spans of each wrapped row of a long highlighted line, found by binary
/// search when the line's spans are in order, are those cutting every span
/// of the line to the row finds.
#[test]
fn row_spans_of_a_long_line_are_found_by_binary_search() {
    let font = fonts().remove(0).1;
    let text = long_text(6, 3 * LONG_ROW);
    let mut ta = TextArea::new(font)
        .with_font_size(14.0)
        .with_text(&text)
        .with_stateful_highlighter(Words);
    ta.layout(Size::new(300.0, 30_000.0));
    let spans = Words.highlight_line(&text, &()).0;
    assert!(ta.cached_lines().len() > 50, "setup: the line wraps");
    for row in &ta.cached_lines() {
        let (off, end) = (row.start, row.start + row.text.len());
        let want: Vec<HighlightSpan> = spans
            .iter()
            .filter_map(|&(s, e, c)| {
                let (s, e) = (s.max(off), e.min(end));
                (s < e).then(|| (s - off, e - off, c))
            })
            .collect();
        assert_eq!(ta.row_spans(&row.as_row()), Some(want), "row at {off}");
    }
}
