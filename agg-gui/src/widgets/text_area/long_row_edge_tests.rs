//! Edge cases of long rows (`long_row.rs`, `row_pens.rs`): checkpoints of a
//! row whose text an edit made shorter than them, a caret asked for on a row
//! the text has moved past since the last layout, and a long row holding
//! right-to-left text, which must paint and measure as a drawing of the
//! whole row does.

use std::sync::Arc;

use super::row_pens::LONG_ROW;
use super::*;
use crate::event::{Event, Key, Modifiers};
use crate::tests::paint_recorder::PaintRecorder;
use crate::widget::Widget;

fn cascadia() -> Arc<Font> {
    Arc::new(
        Font::from_slice(include_bytes!("../../../../demo/assets/CascadiaCode.ttf")).expect("font"),
    )
}

/// The UI font, which carries Hebrew and Arabic.
fn ui() -> Arc<Font> {
    Arc::new(crate::fonts::standard_ui_font())
}

const SIZE: Size = Size::new(400.0, 120.0);

fn press(ta: &mut TextArea, key: Key) {
    ta.on_event(&Event::KeyDown {
        key,
        modifiers: Modifiers::default(),
    });
    ta.layout(SIZE);
}

/// Backspace in the trailing whitespace of a long unwrapped line leaves its
/// checkpoints past the end of the (trimmed) row text; moving through the
/// line and clicking right of its text must still work.
#[test]
fn backspace_in_the_trailing_spaces_of_a_long_line_keeps_the_caret_working() {
    let l1 = "b".repeat(10_000);
    let l2 = format!("{}{}z", "a".repeat(6000), " ".repeat(200));
    let text = format!("{l1}\n{l2}");
    let mut ta = TextArea::new(cascadia())
        .with_font_size(14.0)
        .with_word_wrap(false)
        .with_text(&text);
    ta.layout(SIZE);
    ta.on_event(&Event::FocusGained);
    let end = text.len();
    ta.set_anchor_and_caret(end, end);
    ta.ensure_cursor_visible();
    ta.layout(SIZE);
    // Measure the row to its end, so it has checkpoints all along.
    press(&mut ta, Key::End);
    press(&mut ta, Key::Backspace);
    press(&mut ta, Key::ArrowUp);
    press(&mut ta, Key::End);
    press(&mut ta, Key::ArrowDown);
    let now = ta.edit.borrow().text.clone();
    assert_eq!(now.len(), text.len() - 1);
    // A click right of the text while scrolled sideways.
    assert!(ta.h_offset > 0.0, "scrolled sideways");
    let y = ta.line_baseline_y(1);
    let at = ta.byte_offset_at(Point::new(390.0, y));
    assert!(at <= now.len());
    let mut rec = PaintRecorder::new();
    ta.paint(&mut rec);
}

/// The caret position asked for after the text was replaced, before the
/// next layout re-wraps it: the rows (and their checkpoints) are those of
/// the old text.
#[test]
fn the_caret_position_before_a_layout_after_new_text_does_not_panic() {
    let mut ta = TextArea::new(cascadia())
        .with_font_size(14.0)
        .with_word_wrap(false)
        .with_text(format!("a{}", "é".repeat(5000)));
    ta.layout(SIZE);
    ta.set_anchor_and_caret(10_001, 10_001);
    let _ = ta.insert_bar_position();
    ta.set_text_as_undo_baseline(&format!("{}a", "é".repeat(5000)), 2500);
    let p = ta.insert_bar_position();
    assert!(p.x.is_finite());
    ta.layout(SIZE);
    let want = measure_advance(&ta.font, &"é".repeat(2500), 14.0);
    assert!((ta.insert_bar_position().x - want).abs() < 1e-6);
}

/// A long row with Hebrew in it, scrolled so the view's left edge is inside
/// the Hebrew, paints what a drawing of the whole row shows: the same glyph
/// runs at the same places. The cut drawn must not be shaped right-to-left
/// as a whole because it starts with Hebrew.
#[test]
fn a_long_row_with_right_to_left_text_paints_as_the_whole_row_does() {
    let font = ui();
    let text = format!("{} שלום עולם {}", "a".repeat(4000), "b".repeat(1000));
    assert!(text.len() >= LONG_ROW);
    let hebrew = text.find('ש').expect("hebrew");
    let mut ta = TextArea::new(Arc::clone(&font))
        .with_font_size(14.0)
        .with_word_wrap(false)
        .with_text(&text);
    ta.layout(SIZE);
    ta.set_anchor_and_caret(hebrew + 4, hebrew + 4);
    ta.ensure_cursor_visible();
    ta.layout(SIZE);
    // Put the view's left edge inside the Hebrew.
    let pen = measure_advance(&font, &text[..hebrew + 4], 14.0);
    ta.h_offset = pen - 2.0;
    ta.layout(SIZE);
    let mut rec = PaintRecorder::new();
    ta.paint(&mut rec);
    // Every drawn piece is drawn left to right as the whole row draws it:
    // its text is a run of the row, and the Hebrew is drawn in the same
    // direction as in the whole row's drawing, which a piece starting with
    // Hebrew and drawn alone would reverse.
    let mut drew_hebrew = false;
    for (t, _, _) in &rec.texts {
        if t.contains('ש') || t.contains('ע') {
            drew_hebrew = true;
            let first_letter = t.chars().find(|c| c.is_alphabetic());
            assert!(
                first_letter.is_some_and(|c| c.is_ascii_alphabetic()),
                "a piece starting in the Hebrew is shaped right to left: {t:?}"
            );
        }
    }
    assert!(drew_hebrew, "the Hebrew is in view");
    // The caret in the Hebrew sits where measuring the whole prefix puts it.
    let x0 = ta.line_x_start(&ta.cached_lines()[0].clone().as_row());
    let at = hebrew + 6;
    let want = x0 + measure_advance(&font, &text[..at], 14.0);
    assert!((ta.pos_for_cursor(at).x - want).abs() < 1e-6);
}

/// The drawn cut of a long row reaches 64 bytes past the view on either
/// side, so contextual forms at the view's edges keep their context.
#[test]
fn the_cut_of_a_long_row_reaches_past_the_view() {
    use crate::text::{with_pen_shaper, PenRun};
    let font = cascadia();
    let text: String = (0..2000).map(|i| format!("v{i}->w ")).collect();
    assert!(text.len() > 2 * LONG_ROW);
    let mut ta = TextArea::new(Arc::clone(&font))
        .with_font_size(14.0)
        .with_word_wrap(false)
        .with_text(&text);
    ta.layout(SIZE);
    let at = text.len() / 2;
    ta.set_anchor_and_caret(at, at);
    ta.ensure_cursor_visible();
    ta.layout(SIZE);
    assert!(ta.h_offset > 1000.0, "scrolled sideways");
    let mut rec = PaintRecorder::new();
    ta.paint(&mut rec);
    assert_eq!(rec.texts.len(), 1, "one plain cut");
    let (cut, x, _) = &rec.texts[0];
    let mut run = PenRun::default();
    with_pen_shaper(&font, 14.0, |s| s.pen_positions(&text, &mut run));
    let x0 = ta.line_x_start(&ta.cached_lines()[0].clone().as_row());
    let start = (0..text.len())
        .find(|&b| (x0 + run.x[b] - x).abs() < 1e-6 && text[b..].starts_with(cut.as_str()))
        .expect("the cut is the row's");
    let end = start + cut.len();
    // The bytes whose glyphs are in view, by the whole row's pens.
    let left = ta.padding - x0;
    let right = SIZE.width - ta.padding - x0;
    let first_in_view = run.x.partition_point(|&p| p < left);
    let last_in_view = run.x.partition_point(|&p| p <= right);
    assert!(start + 64 <= first_in_view, "{start} vs {first_in_view}");
    assert!(end >= last_in_view + 64, "{end} vs {last_in_view}");
}

/// Checkpoints made along a row, then text set whose characters fall
/// elsewhere (here the last checkpoint still fits, a middle one does not):
/// a click, a vertical move and a paint before the next layout must not
/// slice the text off a character boundary.
#[test]
fn checkpoints_off_the_new_texts_boundaries_are_dropped_before_use() {
    let text = format!("a{}{}", "é".repeat(3000), "b".repeat(6000));
    let mut ta = TextArea::new(cascadia())
        .with_font_size(14.0)
        .with_word_wrap(false)
        .with_text(&text);
    ta.layout(SIZE);
    ta.on_event(&Event::FocusGained);
    // The caret at the end measures the row to its end: checkpoints all
    // along it, the middle ones on the odd bytes of the é run.
    let end = text.len();
    ta.set_anchor_and_caret(end, end);
    ta.ensure_cursor_visible();
    ta.layout(SIZE);
    let mut rec = PaintRecorder::new();
    ta.paint(&mut rec);
    let new = format!("{}{}", "é".repeat(3000), "b".repeat(6001));
    assert_eq!(new.len(), text.len());
    ta.set_text_as_undo_baseline(&new, 0);
    // No layout: the rows and their checkpoints are the old text's. The
    // view inside the é run, past the first checkpoint after the start.
    ta.h_offset = 15_000.0;
    let y = ta.line_baseline_y(0);
    for x in [20.0, 150.0, 390.0] {
        let at = ta.byte_offset_at(Point::new(x, y));
        assert!(new.is_char_boundary(at.min(new.len())));
    }
    ta.on_event(&Event::KeyDown {
        key: Key::ArrowDown,
        modifiers: Modifiers::default(),
    });
    ta.on_event(&Event::KeyDown {
        key: Key::ArrowUp,
        modifiers: Modifiers::default(),
    });
    let mut rec = PaintRecorder::new();
    ta.paint(&mut rec);
}

/// Hangul is shaped by rustybuzz's Hangul shaper, which turns `calt` off: a
/// window or cut of a long row starting in a Korean comment would draw `->`
/// without the ligature the whole row draws (Cascadia Code ligates it under
/// every other script). Text holding Hangul is measured and painted whole.
#[test]
fn hangul_is_not_shaped_by_windows() {
    use super::row_pens::shapes_by_window;
    for text in [
        "// 주석 -> 값",
        "\u{3131}->",
        "\u{FFA1}->",
        "\u{1100}->",
        "a->b",
    ] {
        assert_eq!(shapes_by_window(text), text == "a->b", "{text:?}");
    }
}

/// A caret asked for on a long row older than the text, whose text differs
/// from the row's well before the caret but within the window the caret's
/// pen is shaped from (the bytes from the checkpoint's window start): the
/// caret is measured as the text it is, not placed by the row's pens.
#[test]
fn a_stale_long_row_differing_inside_the_carets_window_is_measured_as_the_text() {
    let font = ui();
    let text = "AV To Wa fi word ".repeat(3 * LONG_ROW / 17);
    let line = super::wrap::WrappedLine {
        start: 0,
        end: text.len(),
        text: text.clone(),
        hard_break: false,
        pens: Default::default(),
    };
    let ta = TextArea::new(Arc::clone(&font)).with_font_size(14.0);
    // Checkpoints sit every 2 KB, each shaped from 256 bytes before it
    // (`row_pens.rs`): byte 6000 is in the window of the one before 7144,
    // and more than 256 bytes before it.
    let (col, changed) = (7144, 6000);
    let mut now = text.clone().into_bytes();
    now[changed] = if now[changed] == b'W' { b'i' } else { b'W' };
    let now = String::from_utf8(now).expect("ascii");
    let seg = &now[..col];
    let want = measure_advance(&font, seg, 14.0);
    assert!(
        (want - measure_advance(&font, &text[..col], 14.0)).abs() > 0.5,
        "setup: the change moves the caret"
    );
    let got = ta.row_caret_x(&line.as_row(), seg);
    assert!((got - want).abs() < 1e-6, "{got} against {want}");
}
