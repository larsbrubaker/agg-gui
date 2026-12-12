//! Tests of what steady frames of a [`TextArea`] shape (`row_x.rs`,
//! `row_pens.rs`): once a frame has placed the caret, the selection and the
//! input-method area on a row, the next frames shape nothing more of it.

use std::sync::Arc;

use super::*;
use crate::event::Event;
use crate::tests::paint_recorder::PaintRecorder;
use crate::text::record_pen_hints;
use crate::widget::Widget;

fn liberation() -> Arc<Font> {
    Arc::new(
        Font::from_slice(include_bytes!(
            "../../../../demo/assets/LiberationSans-Regular.ttf"
        ))
        .expect("font"),
    )
}

/// A right-to-left led line of Hebrew, Latin and digits, `bytes` long or so.
fn hebrew_line(bytes: usize) -> String {
    let piece = "\u{5E9}\u{5DC}\u{5D5}\u{5DD} name 42 ";
    let mut text = String::with_capacity(bytes + piece.len());
    while text.len() < bytes {
        text.push_str(piece);
    }
    text.push('x');
    text
}

/// An unwrapped 400 x 120 area on `text`, focused, with the selection
/// `anchor..caret`, laid out and painted once.
fn selected(text: &str, anchor: usize, caret: usize) -> TextArea {
    let mut ta = TextArea::new(liberation())
        .with_font_size(14.0)
        .with_word_wrap(false)
        .with_text(text);
    ta.layout(Size::new(400.0, 120.0));
    ta.on_event(&Event::FocusGained);
    ta.set_anchor_and_caret(anchor, caret);
    ta.ensure_cursor_visible();
    ta.layout(Size::new(400.0, 120.0));
    ta.paint(&mut PaintRecorder::new());
    ta
}

/// `n` frames of `ta`: a layout, a paint, the caret overlay and the
/// input-method area, and the x of both selection edges (as the selection
/// paint asks them whenever the content is painted again); the seconds they
/// took.
fn frames(ta: &mut TextArea, n: usize) -> f64 {
    let t = std::time::Instant::now();
    for _ in 0..n {
        ta.layout(Size::new(400.0, 120.0));
        let mut rec = PaintRecorder::new();
        ta.paint(&mut rec);
        ta.paint_overlay(&mut rec);
        ta.ime_cursor_area();
        let (anchor, caret) = (ta.edit.borrow().anchor, ta.cursor());
        ta.pos_for_cursor(anchor);
        ta.pos_for_cursor(caret);
    }
    t.elapsed().as_secs_f64()
}

/// Whole rows shaped for their pens on this thread so far.
fn shapings() -> u64 {
    super::row_x::short_shapings()
}

/// A selection on an unwrapped right-to-left line over a megabyte (measured
/// and painted whole, `long_row.rs`) shapes the line once, and steady frames
/// do not shape it again.
#[test]
fn steady_frames_on_a_megabyte_right_to_left_line_shape_nothing() {
    let text = hebrew_line(1_100_000);
    let before = shapings();
    let mut ta = selected(&text, 10, 500);
    frames(&mut ta, 1);
    assert_eq!(shapings() - before, 1, "the line is shaped once");
    let before = shapings();
    frames(&mut ta, 3);
    assert_eq!(shapings() - before, 0, "steady frames shape nothing");
}

/// A selection across two long right-to-left lines keeps both lines' pens:
/// asking about one does not drop the other.
#[test]
fn a_selection_across_two_long_right_to_left_lines_shapes_each_once() {
    let one = hebrew_line(600_000);
    let two = format!("{one}\n{one}y");
    let before = shapings();
    let mut ta = selected(&two, one.len() / 2, one.len() + 20);
    frames(&mut ta, 1);
    assert_eq!(shapings() - before, 2, "each line is shaped once");
    let before = shapings();
    frames(&mut ta, 3);
    assert_eq!(shapings() - before, 0, "steady frames shape nothing");
}

/// A long left-to-right line measured through its checkpoints, with the
/// selection's start off screen: steady frames place the caret, both
/// selection edges and the paint from the windows kept, shaping none.
#[test]
fn steady_frames_with_an_off_screen_selection_start_shape_no_window() {
    let latin: String = "let total = a_b(42) -> AV To; ".repeat(256 * 1024 / 30);
    let mut ta = selected(&latin, 10, latin.len() / 2);
    frames(&mut ta, 1);
    let (_, shaped) = record_pen_hints(|| frames(&mut ta, 3));
    let bytes: usize = shaped.iter().map(|(t, _)| t.len()).sum();
    assert!(
        shaped.is_empty(),
        "{} windows ({bytes} bytes) shaped",
        shaped.len()
    );
}

/// The same line scrolled sideways away from both selection edges, with a
/// checkpoint in view near either edge of it (so the paint meets the windows
/// on both sides of it): steady frames shape no window.
#[test]
fn steady_frames_scrolled_away_from_the_selection_shape_no_window() {
    let latin: String = "let total = a_b(42) -> AV To; ".repeat(256 * 1024 / 30);
    let mut ta = selected(&latin, 10, latin.len() / 2);
    let x_of = |ta: &TextArea, b: usize| ta.pos_for_cursor(b).x + ta.h_offset;
    // Checkpoints are every 2 KB of the row (`row_pens.rs`).
    let mark = 20 * 2048;
    for left in [5.0, 50.0, 200.0, 350.0, 395.0] {
        ta.h_offset = x_of(&ta, mark) - left;
        frames(&mut ta, 1);
        let (_, shaped) = record_pen_hints(|| frames(&mut ta, 2));
        assert!(
            shaped.is_empty(),
            "checkpoint {left} px into the view: {} windows shaped",
            shaped.len()
        );
        assert!(
            (ta.pos_for_cursor(mark).x - left).abs() < 1.0,
            "the view stays scrolled"
        );
    }
}
