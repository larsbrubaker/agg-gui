//! Double-click word / triple-click line selection tests for [`TextField`].
//!
//! Exercises the real `MouseDown` event path (so the shared multi-click counter
//! and the word/line selection wiring are covered end to end) against the
//! production widget — no logic copies.

use std::sync::Arc;

use super::*;
use crate::event::{Event, Key, Modifiers, MouseButton};
use crate::geometry::Point;
use crate::widget::Widget;

const FONT_BYTES: &[u8] = include_bytes!("../../../../demo/assets/CascadiaCode.ttf");

fn font() -> Arc<Font> {
    Arc::new(Font::from_slice(FONT_BYTES).expect("font"))
}

fn laid_out(text: &str) -> TextField {
    let mut f = TextField::new(font()).with_text(text);
    f.layout(Size::new(400.0, 32.0));
    f.on_event(&Event::FocusGained);
    f
}

/// Widget-local x for the left edge of byte `off` (scroll_x is 0 fresh).
fn x_for_offset(f: &TextField, text: &str, off: usize) -> f64 {
    f.padding + measure_advance(&f.active_font(), &text[..off], f.font_size)
}

fn press(f: &mut TextField, x: f64) {
    f.on_event(&Event::MouseDown {
        pos: Point::new(x, 16.0),
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    });
    f.on_event(&Event::MouseUp {
        pos: Point::new(x, 16.0),
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    });
}

#[test]
fn double_click_selects_word() {
    let text = "hello world";
    let mut f = laid_out(text);
    let x = x_for_offset(&f, text, 8); // inside "world"
    press(&mut f, x);
    press(&mut f, x);
    assert_eq!(f.selection(), "world");
}

#[test]
fn double_click_stops_at_punctuation() {
    let text = "foo.bar";
    let mut f = laid_out(text);
    let x_foo = x_for_offset(&f, text, 1);
    press(&mut f, x_foo);
    press(&mut f, x_foo);
    assert_eq!(f.selection(), "foo");

    let mut f = laid_out(text);
    let x_bar = x_for_offset(&f, text, 5);
    press(&mut f, x_bar);
    press(&mut f, x_bar);
    assert_eq!(f.selection(), "bar");
}

#[test]
fn triple_click_selects_whole_field() {
    let text = "select all of this";
    let mut f = laid_out(text);
    let x = x_for_offset(&f, text, 4);
    press(&mut f, x);
    press(&mut f, x);
    press(&mut f, x);
    assert_eq!(f.selection(), text);
}

/// Typing a space at the end of the field must move the caret right by one
/// space-advance. TextField is single-line and never trims, so this is a
/// regression guard against a future measurement change re-introducing the
/// trailing-whitespace caret bug that affected the wrapped editors.
#[test]
fn trailing_space_advances_caret() {
    let mut f = laid_out("word");
    // Caret at end of "word".
    f.on_event(&Event::KeyDown {
        key: Key::End,
        modifiers: Modifiers::default(),
    });
    let x0 = f.caret_x();

    let type_space = |f: &mut TextField| {
        f.on_event(&Event::KeyDown {
            key: Key::Char(' '),
            modifiers: Modifiers::default(),
        });
    };

    type_space(&mut f);
    let x1 = f.caret_x();
    assert!(
        x1 > x0 + 1.0,
        "caret must advance past the trailing space: x0={x0} x1={x1}"
    );

    type_space(&mut f);
    let x2 = f.caret_x();
    assert!(
        (x2 - x1) > 1.0 && ((x2 - x1) - (x1 - x0)).abs() < 0.5,
        "each trailing space adds one uniform advance: x0={x0} x1={x1} x2={x2}"
    );
}

/// A double-click landing on the last glyph of a word (near its right edge)
/// still selects the whole word, not the following whitespace.
#[test]
fn double_click_near_word_edge() {
    let text = "cat dog";
    let mut f = laid_out(text);
    // A couple of pixels into the last glyph of "cat" ('t' starts at byte 2).
    let x = x_for_offset(&f, text, 2) + 2.0;
    press(&mut f, x);
    press(&mut f, x);
    assert_eq!(f.selection(), "cat");
}

/// `set_text` with new text puts the caret at the start (C#'s `Text`
/// setter); `set_cursor_position` places it by character index, clamped,
/// collapsing any selection (C#'s `SetCursorPosition`), which is how an
/// editor seeds its text with the caret at the end
/// (`SetTextAsUndoBaseline(text, text.Length)`).
#[test]
fn set_text_starts_the_caret_at_zero_and_set_cursor_position_moves_it() {
    let mut f = laid_out("abc");
    f.set_text("héllo");
    assert_eq!(f.cursor_pos(), 0);
    f.set_cursor_position(5);
    assert_eq!(f.cursor_pos(), "héllo".len());
    assert_eq!(f.selection(), "");
    f.set_cursor_position(99);
    assert_eq!(f.cursor_pos(), "héllo".len());
    f.set_cursor_position(2);
    assert_eq!(f.cursor_pos(), "hé".len());
    // the same text again leaves the caret where it is
    f.set_text("héllo");
    assert_eq!(f.cursor_pos(), "hé".len());
}

fn key(f: &mut TextField, key: Key, ctrl: bool) {
    let modifiers = Modifiers {
        ctrl,
        ..Modifiers::default()
    };
    f.on_event(&Event::KeyDown { key, modifiers });
}

/// The word a double-click selected can be gone while the button is still
/// down. The drag goes on from what is left of it, and typing over the
/// selection does not panic.
#[test]
fn a_word_drag_goes_on_in_a_text_that_changed() {
    use crate::platform::{override_platform_for_thread, Platform};
    let _windows = override_platform_for_thread(Platform::Windows);
    type Change = fn(&mut TextField);
    let by_keys: Change = |f| (0..5).for_each(|_| key(f, Key::Backspace, false));
    let by_undo: Change = |f| key(f, Key::Char('z'), true);
    // The word was at 4..7; what typing "x" leaves after a drag to the left
    // end of the changed text, and to its right end.
    let cases: [(Change, &str, &str); 4] = [
        (by_keys, "x", " thrx"),
        (by_undo, "x", "x"),
        (|f| f.set_text("ab"), "x", "abx"),
        // 7 is inside a character.
        (|f| f.set_text("ééééé"), "xéé", "ééx"),
    ];
    for (i, (change, left, right)) in cases.into_iter().enumerate() {
        for (x, expected) in [(0.0, left), (390.0, right)] {
            let text = "one two three";
            let mut f = laid_out("");
            text.chars().for_each(|c| key(&mut f, Key::Char(c), false));
            let pos = Point::new(x_for_offset(&f, text, 5), 16.0);
            press(&mut f, pos.x);
            f.on_event(&Event::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            });
            assert_eq!(f.selection(), "two");
            change(&mut f);
            f.on_event(&Event::MouseMove {
                pos: Point::new(x, 16.0),
            });
            key(&mut f, Key::Char('x'), false);
            assert_eq!(f.text(), expected, "case {i}, to {x}");
        }
    }
}
