//! Unit tests for the C#-shaped caret API in `caret_api.rs` (the ported
//! `TextEditTests.MultiLineTests` in agg-gui-automation drives it through
//! real input; these pin the pieces it cannot see directly), and for where
//! the caret is read right after a layout of a text wrapped only where it
//! is seen (`lazy_wrap.rs`): the layout wraps the caret's lines for real, so
//! `insert_bar_position` and the input-method area are those of a whole wrap.

use std::sync::Arc;

use super::*;
use crate::widget::Widget;

const FONT_BYTES: &[u8] = include_bytes!("../../../../demo/assets/CascadiaCode.ttf");

fn area(text: &str) -> TextArea {
    let font = Arc::new(Font::from_slice(FONT_BYTES).expect("font"));
    let mut ta = TextArea::new(font)
        .with_font_size(16.0)
        .with_padding(0.0)
        .with_line_spacing(1.0)
        .with_text(text);
    ta.layout(Size::new(400.0, 400.0));
    ta
}

#[test]
fn line_spacing_sets_the_line_advance() {
    let ta = area("a\nb\nc");
    assert_eq!(ta.content_height(), 48.0);
}

#[test]
fn index_setters_clamp_out_of_range_values() {
    let mut ta = area("tést");
    ta.set_char_index_to_insert_before(-3);
    ta.set_selection_index_to_start_before(99);
    assert_eq!(ta.char_index_to_insert_before(), 0);
    assert_eq!(ta.selection_index_to_start_before(), 4);
    assert_eq!(ta.selected_text(), "tést");
    ta.set_char_index_to_insert_before(2);
    assert_eq!(ta.selected_text(), "st");
}

#[test]
fn insert_bar_position_counts_lines_down_from_zero() {
    let mut ta = area("ab\ncd");
    ta.set_char_index_to_insert_before(4);
    ta.set_selection_index_to_start_before(4);
    let at = ta.insert_bar_position();
    assert_eq!(at.y, -16.0);
    assert!(at.x > 0.0);
}

/// Sixty short lines (one row each, estimated or not) and a last one of wide
/// letters that wraps into rows an estimate misjudges.
fn caret_at_far_wrapped_line() -> String {
    let mut text: Vec<String> = (0..60).map(|i| format!("line {i}")).collect();
    text.push("WMWM MWWM ".repeat(14));
    text.join("\n")
}

/// An area of the proportional UI font over `text` (the caret at its end,
/// as `with_text` puts it), laid out at `width`, and the same wrapped whole.
fn lazy_and_whole(text: &str, widths: &[f64]) -> (TextArea, TextArea) {
    let make = || {
        TextArea::new(Arc::new(crate::fonts::standard_ui_font()))
            .with_font_size(14.0)
            .with_text(text)
    };
    let (mut lazy, mut whole) = (make(), make());
    for &w in widths {
        lazy.layout(Size::new(w, 200.0));
        whole.layout(Size::new(w, 200.0));
    }
    whole.wrap_everything();
    let last = widths.last().copied().unwrap_or(300.0);
    whole.layout(Size::new(last, 200.0));
    (lazy, whole)
}

fn assert_caret_as_whole(lazy: &TextArea, whole: &TextArea, what: &str) {
    assert_eq!(
        lazy.scroll_offset(),
        0.0,
        "{what}: the view stays at the top"
    );
    assert_eq!(
        whole.scroll_offset(),
        0.0,
        "{what}: the view stays at the top"
    );
    assert_eq!(
        lazy.edit.borrow().cursor,
        lazy.text().len(),
        "{what}: caret at the end"
    );
    assert_eq!(
        lazy.insert_bar_position(),
        whole.insert_bar_position(),
        "{what}: insert bar"
    );
    assert_eq!(
        lazy.ime_cursor_area(),
        whole.ime_cursor_area(),
        "{what}: IME area"
    );
}

/// `with_text` puts the caret at the end of a text whose last line is far
/// below the view: one layout wraps the caret's line for real.
#[test]
fn the_caret_after_one_layout_is_where_a_whole_wrap_puts_it() {
    let (lazy, whole) = lazy_and_whole(&caret_at_far_wrapped_line(), &[300.0]);
    assert_caret_as_whole(&lazy, &whole, "first layout");
}

/// A width change wraps every line again, estimating those out of view: the
/// layout at the new width wraps the caret's line for real.
#[test]
fn the_caret_after_a_width_change_is_where_a_whole_wrap_puts_it() {
    let (lazy, whole) = lazy_and_whole(&caret_at_far_wrapped_line(), &[300.0, 230.0]);
    assert_caret_as_whole(&lazy, &whole, "after a width change");
}
