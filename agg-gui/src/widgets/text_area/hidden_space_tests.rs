//! The caret in the spaces a wrap hides: it is on the row they follow
//! (`rows.rs`), wherever in the text that row is, and the view stays there.

use std::sync::Arc;

use super::*;
use crate::event::{Event, Key, Modifiers};
use crate::widget::Widget;

const FONT_BYTES: &[u8] = include_bytes!("../../../../demo/assets/CascadiaCode.ttf");
const SIZE: Size = Size {
    width: 200.0,
    height: 80.0,
};

/// A focused area of `text`, the caret at `caret`.
fn area(text: &str, caret: usize) -> TextArea {
    let font = Arc::new(Font::from_slice(FONT_BYTES).expect("font"));
    let mut ta = TextArea::new(font).with_text(text);
    ta.layout(SIZE);
    ta.on_event(&Event::FocusGained);
    ta.move_cursor_to(caret, false);
    ta.layout(SIZE);
    ta
}

fn key(ta: &mut TextArea, key: Key) {
    ta.on_event(&Event::KeyDown {
        key,
        modifiers: Modifiers::default(),
    });
    ta.layout(SIZE);
}

/// How many letters fill a row.
fn fills_a_row() -> usize {
    area(&"x".repeat(100), 0).rows().get(0).expect("a row").end
}

#[test]
fn a_caret_among_spaces_hidden_at_a_wrap_is_on_the_row_before_them() {
    let row = "x".repeat(fills_a_row());
    let text = format!("{row}     more\n{}", "below\n".repeat(30));
    let mut ta = area(&text, row.len());
    let rows = ta.rows();
    assert_eq!(rows.get(1).expect("a row").start, row.len() + 5);
    drop(rows);
    let end = ta.pos_for_cursor(row.len());
    for into in 1..5 {
        key(&mut ta, Key::ArrowRight);
        assert_eq!(ta.cursor(), row.len() + into);
        assert_eq!(ta.line_for_cursor(ta.cursor()), 0, "{into} spaces in");
        assert_eq!(ta.pos_for_cursor(ta.cursor()), end);
        assert_eq!(ta.scroll_offset(), 0.0);
    }
    key(&mut ta, Key::ArrowDown);
    assert_eq!(ta.line_for_cursor(ta.cursor()), 1);
}

#[test]
fn spaces_typed_after_a_full_row_leave_the_view_there() {
    let row = "x".repeat(fills_a_row());
    let text = format!("{row}\n{}", "below\n".repeat(30));
    let mut ta = area(&text, row.len());
    for spaces in 1..4 {
        key(&mut ta, Key::Char(' '));
        assert_eq!(ta.cursor(), row.len() + spaces);
        assert_eq!(ta.line_for_cursor(ta.cursor()), 0, "{spaces} spaces");
        assert_eq!(ta.scroll_offset(), 0.0, "{spaces} spaces");
    }
}
