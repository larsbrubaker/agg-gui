//! A suggestion's caret offset ([`TextSuggestion::with_caret_offset`]): accepting the row
//! leaves the caret inside the inserted text rather than after it, in a [`TextArea`] and in a
//! [`TextField`] alike, as one undo step whose redo puts the caret back there. The offset is
//! moved back to a character boundary, carried through the line-end normalisation (and the
//! field's char filter) and kept inside the insert. The production editors are driven through
//! their `on_event`; the rest of the list's behaviour is `controller_tests.rs` (field) and
//! `text_area/suggestions_tests.rs` (area).

use std::sync::Arc;

use super::{TextSuggestion, TextSuggestionController, TextSuggestionList};
use crate::event::{Event, Key, Modifiers};
use crate::geometry::{Rect, Size};
use crate::text::Font;
use crate::widget::Widget;
use crate::widgets::{TextArea, TextField};

const FONT_BYTES: &[u8] = include_bytes!("../../../../demo/assets/CascadiaCode.ttf");

fn font() -> Arc<Font> {
    Arc::new(Font::from_slice(FONT_BYTES).expect("font"))
}

/// Offers one row for the ASCII letters before the caret, inserting `insert` with the caret
/// `offset` bytes into it.
fn controller(insert: &'static str, offset: Option<usize>) -> TextSuggestionController {
    TextSuggestionController::new(move |text: &str, caret: usize| {
        let bytes = text.as_bytes();
        let mut start = caret;
        while start > 0 && bytes[start - 1].is_ascii_alphabetic() {
            start -= 1;
        }
        if start == caret {
            return TextSuggestionList::empty();
        }
        let mut row = TextSuggestion::new(insert).with_label("row");
        if let Some(offset) = offset {
            row = row.with_caret_offset(offset);
        }
        TextSuggestionList::new(start, caret - start, vec![row])
    })
}

fn ctrl() -> Modifiers {
    Modifiers {
        ctrl: true,
        ..Modifiers::default()
    }
}

fn key_down(widget: &mut dyn Widget, key: Key, modifiers: Modifiers) {
    widget.on_event(&Event::KeyDown { key, modifiers });
    widget.layout(Size::new(300.0, 100.0));
}

fn type_str(widget: &mut dyn Widget, s: &str) {
    for c in s.chars() {
        key_down(widget, Key::Char(c), Modifiers::default());
    }
}

/// A focused, laid-out area holding `text` (caret at its end) with `c` attached.
fn area(text: &str, c: &TextSuggestionController) -> TextArea {
    crate::widget::set_current_viewport(Size::new(800.0, 600.0));
    let mut ta = TextArea::new(font())
        .with_text(text)
        .with_text_suggestions(c.clone());
    ta.set_bounds(Rect::new(0.0, 0.0, 300.0, 100.0));
    ta.layout(Size::new(300.0, 100.0));
    ta.on_event(&Event::FocusGained);
    ta
}

/// A focused, laid-out field holding `text` (caret at its end) with `c` attached.
fn field(text: &str, c: &TextSuggestionController) -> TextField {
    crate::widget::set_current_viewport(Size::new(800.0, 600.0));
    let mut tf = TextField::new(font())
        .with_text(text)
        .with_text_suggestions(c.clone());
    tf.set_bounds(Rect::new(0.0, 0.0, 300.0, 30.0));
    tf.layout(Size::new(300.0, 30.0));
    tf.on_event(&Event::FocusGained);
    tf
}

#[test]
fn a_row_without_an_offset_leaves_the_caret_after_the_insert() {
    let row = TextSuggestion::new("[]");
    assert_eq!(row.caret_offset, None);
    let c = controller("[]", None);
    let mut ta = area("x ", &c);
    type_str(&mut ta, "ab");
    key_down(&mut ta, Key::Tab, Modifiers::default());
    assert_eq!(ta.text(), "x []");
    assert_eq!(ta.cursor(), 4);
}

#[test]
fn the_area_puts_the_caret_at_the_offset_in_one_undo_step() {
    let c = controller("[]", Some(1));
    let mut ta = area("x  y", &c);
    ta.set_cursor_to_start();
    key_down(&mut ta, Key::ArrowRight, Modifiers::default());
    key_down(&mut ta, Key::ArrowRight, Modifiers::default());
    type_str(&mut ta, "ab");
    assert!(c.is_open());
    key_down(&mut ta, Key::Tab, Modifiers::default());
    assert_eq!(ta.text(), "x [] y");
    assert_eq!(ta.cursor(), 3, "between the brackets");
    assert_eq!(ta.selection(), None);
    assert!(!c.is_open());

    key_down(&mut ta, Key::Char('z'), ctrl());
    assert_eq!(ta.text(), "x ab y", "one undo step takes the accept back");
    assert_eq!(ta.cursor(), 4);
    key_down(&mut ta, Key::Char('y'), ctrl());
    assert_eq!(ta.text(), "x [] y");
    assert_eq!(ta.cursor(), 3, "redo puts the caret back inside");
}

#[test]
fn the_area_carries_the_offset_through_line_end_normalisation() {
    // Byte 5 of the raw insert is inside the second CRLF, after its '\r'.
    let c = controller("a\r\nb\r\nc", Some(5));
    let mut ta = area("", &c);
    type_str(&mut ta, "ab");
    key_down(&mut ta, Key::Tab, Modifiers::default());
    assert_eq!(ta.text(), "a\nb\nc");
    assert_eq!(
        ta.cursor(),
        "a\nb\n".len(),
        "at the start of the third line"
    );
}

#[test]
fn the_area_clamps_the_offset_into_the_insert_on_a_character_boundary() {
    let c = controller("é!", Some(1));
    let mut ta = area("", &c);
    type_str(&mut ta, "ab");
    key_down(&mut ta, Key::Tab, Modifiers::default());
    assert_eq!(ta.text(), "é!");
    assert_eq!(ta.cursor(), 0, "inside é moves back to its start");

    let c = controller("[]", Some(99));
    let mut ta = area("q ", &c);
    type_str(&mut ta, "ab");
    key_down(&mut ta, Key::Tab, Modifiers::default());
    assert_eq!(ta.text(), "q []");
    assert_eq!(
        ta.cursor(),
        4,
        "past the end stays at the end of the insert"
    );
}

#[test]
fn the_area_moves_the_caret_when_the_insert_is_already_there() {
    let c = controller("ab", Some(1));
    let mut ta = area("", &c);
    type_str(&mut ta, "ab");
    key_down(&mut ta, Key::Tab, Modifiers::default());
    assert_eq!(ta.text(), "ab");
    assert_eq!(ta.cursor(), 1);
}

#[test]
fn the_field_puts_the_caret_at_the_offset_in_one_undo_step() {
    let c = controller("f()", Some(2));
    let mut tf = field("= ", &c);
    type_str(&mut tf, "ab");
    assert!(c.is_open());
    key_down(&mut tf, Key::Tab, Modifiers::default());
    assert_eq!(tf.text(), "= f()");
    assert_eq!(tf.cursor_pos(), 4, "between the parentheses");

    key_down(&mut tf, Key::Char('z'), ctrl());
    assert_eq!(tf.text(), "= ab");
    key_down(&mut tf, Key::Char('y'), ctrl());
    assert_eq!(tf.text(), "= f()");
    assert_eq!(tf.cursor_pos(), 4, "redo puts the caret back inside");
}

#[test]
fn the_field_carries_the_offset_through_its_char_filter() {
    // The filter drops the spaces before the offset, so the caret moves left with them.
    let c = controller("a b(c)", Some(5));
    let mut tf = field("", &c).with_char_filter(|ch| ch != ' ');
    type_str(&mut tf, "xy");
    key_down(&mut tf, Key::Tab, Modifiers::default());
    assert_eq!(tf.text(), "ab(c)");
    assert_eq!(tf.cursor_pos(), 4, "before the closing parenthesis");
}
