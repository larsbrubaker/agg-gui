//! Tests for the scroll half of the shared [`TextAreaHistory`] handle
//! (`history.rs`): an area rebuilt on a handle returns to the same place in
//! the text (the first visible row's source position and the fraction of
//! that row scrolled past), across a font-size change and a wrap-width
//! change, restores once at its first layout with a real size, and clamps
//! both the vertical and the sideways offset to the text now there.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use super::*;
use crate::widget::Widget;

const FONT_BYTES: &[u8] = include_bytes!("../../../../demo/assets/CascadiaCode.ttf");

fn font() -> Arc<Font> {
    Arc::new(Font::from_slice(FONT_BYTES).expect("font"))
}

fn state(text: &str) -> Rc<RefCell<TextEditState>> {
    Rc::new(RefCell::new(TextEditState {
        text: text.to_string(),
        cursor: 0,
        anchor: 0,
        epoch: 0,
    }))
}

const SIZE: Size = Size::new(400.0, 200.0);

fn area_on(history: &TextAreaHistory, font_size: f64, size: Size) -> TextArea {
    let mut ta = TextArea::new(font())
        .with_font_size(font_size)
        .with_history(history.clone());
    ta.layout(size);
    ta
}

fn numbered_lines() -> String {
    (0..200).map(|i| format!("line {i}\n")).collect()
}

/// Long paragraphs that wrap at any width the tests use.
fn paragraphs() -> String {
    (0..60)
        .map(|i| format!("paragraph {i} {}\n", "word ".repeat(30)))
        .collect()
}

/// The source byte where the first visible row starts, and the fraction of
/// that row scrolled past.
fn top(ta: &TextArea) -> (usize, f64) {
    let rows = ta.scroll_offset() / ta.cached_line_h;
    let row = (rows.floor() as usize).min(ta.cached_lines().len() - 1);
    (ta.cached_lines()[row].start, rows - row as f64)
}

fn assert_same_top(a: (usize, f64), b: (usize, f64)) {
    assert_eq!(a.0, b.0, "the same source position is at the top");
    assert!(
        (a.1 - b.1).abs() < 1e-6,
        "the same fraction: {a:?} vs {b:?}"
    );
}

#[test]
fn scroll_is_restored_after_the_first_layout() {
    let history = TextAreaHistory::new(state(&numbered_lines()));
    let mut first = area_on(&history, 13.0, SIZE);
    first.set_scroll_offset(300.0);
    let saved = top(&first);
    drop(first);

    let mut second = TextArea::new(font())
        .with_font_size(13.0)
        .with_history(history.clone());
    assert_eq!(
        second.scroll_offset(),
        0.0,
        "nothing to clamp against before layout"
    );
    second.layout(SIZE);
    assert!((second.scroll_offset() - 300.0).abs() < 1e-6);
    assert_same_top(top(&second), saved);
    // The restore happens once: scrolling afterwards is the user's.
    second.set_scroll_offset(10.0);
    second.layout(SIZE);
    assert_eq!(second.scroll_offset(), 10.0);
}

#[test]
fn the_same_line_is_on_top_after_a_font_size_change() {
    let text = numbered_lines();
    let history = TextAreaHistory::new(state(&text));
    let mut first = area_on(&history, 13.0, SIZE);
    first.set_scroll_offset(first.cached_line_h * 50.25);
    let saved = top(&first);
    assert_eq!(saved.0, text.find("line 50\n").expect("line 50"));
    drop(first);

    let second = area_on(&history, 26.0, SIZE);
    assert_same_top(top(&second), saved);
}

#[test]
fn the_same_text_is_on_top_after_a_wrap_width_change() {
    let history = TextAreaHistory::new(state(&paragraphs()));
    let mut first = area_on(&history, 13.0, SIZE);
    first.set_scroll_offset(first.cached_line_h * 40.5);
    let (byte, fraction) = top(&first);
    drop(first);

    let narrow = area_on(&history, 13.0, Size::new(250.0, 200.0));
    let (row_start, row_fraction) = top(&narrow);
    let row = narrow
        .cached_lines()
        .iter()
        .position(|l| l.start == row_start)
        .expect("a row");
    let next = narrow
        .cached_lines()
        .get(row + 1)
        .map_or(usize::MAX, |l| l.start);
    assert!(
        row_start <= byte && byte < next,
        "the row holding byte {byte} is on top (rows {row_start}..{next})"
    );
    assert!((row_fraction - fraction).abs() < 1e-6);
}

#[test]
fn a_restored_scroll_is_clamped_to_the_text_now_there() {
    let edit = state(&numbered_lines());
    let history = TextAreaHistory::new(Rc::clone(&edit));
    let mut first = area_on(&history, 13.0, SIZE);
    first.set_scroll_offset(1.0e9);
    drop(first);
    {
        let mut st = edit.borrow_mut();
        st.text = "short".to_string();
        st.note_text_change();
    }
    let second = area_on(&history, 13.0, SIZE);
    assert_eq!(second.scroll_offset(), 0.0);
}

#[test]
fn a_restored_sideways_scroll_is_clamped_to_the_widest_line() {
    let long = format!("{}\n", "x".repeat(400));
    let edit = state(&long);
    let history = TextAreaHistory::new(Rc::clone(&edit));
    let mut first = TextArea::new(font())
        .with_word_wrap(false)
        .with_history(history.clone());
    first.layout(SIZE);
    first.set_cursor_to_end();
    first.on_event(&Event::KeyDown {
        key: Key::ArrowLeft,
        modifiers: Modifiers::default(),
    });
    first.layout(SIZE);
    assert!(first.h_offset > 100.0, "the long line scrolled sideways");
    drop(first);
    {
        let mut st = edit.borrow_mut();
        st.text = format!("{}\n", "x".repeat(60));
        st.cursor = 0;
        st.anchor = 0;
        st.note_text_change();
    }
    let mut second = TextArea::new(font())
        .with_word_wrap(false)
        .with_history(history.clone());
    second.layout(SIZE);
    let widest = measure_advance(&second.font, &"x".repeat(60), second.font_size);
    let most = (widest - second.inner_width()).max(0.0);
    assert!(
        second.h_offset <= most + 1e-9,
        "{} scrolls past the widest line ({most})",
        second.h_offset
    );
}

#[test]
fn a_zero_size_first_layout_waits_for_a_real_size() {
    let history = TextAreaHistory::new(state(&numbered_lines()));
    let mut first = area_on(&history, 13.0, SIZE);
    first.set_scroll_offset(300.0);
    drop(first);

    let mut second = TextArea::new(font())
        .with_font_size(13.0)
        .with_history(history.clone());
    second.layout(Size::new(0.0, 0.0));
    second.layout(SIZE);
    assert!((second.scroll_offset() - 300.0).abs() < 1e-6);
}

#[test]
fn a_saved_place_inside_a_multi_byte_character_restores_safely() {
    let edit = state(&numbered_lines());
    let history = TextAreaHistory::new(Rc::clone(&edit));
    let mut first = area_on(&history, 13.0, SIZE);
    first.set_scroll_offset(first.cached_line_h * 51.0);
    let (byte, _) = top(&first);
    drop(first);
    // Lines of a two-byte character, shifted so the saved byte falls on the
    // second byte of one.
    let pad = (byte + 2) % 3;
    let text = format!("{}{}", "x".repeat(pad), "é\n".repeat(400));
    assert!(!text.is_char_boundary(byte));
    {
        let mut st = edit.borrow_mut();
        st.text = text;
        st.cursor = 0;
        st.anchor = 0;
        st.note_text_change();
    }
    let second = area_on(&history, 13.0, SIZE);
    let offset = second.scroll_offset();
    assert!(offset.is_finite() && offset >= 0.0 && offset <= second.max_scroll_y());
    let (row_start, _) = top(&second);
    assert!(second.text().is_char_boundary(row_start));
}
