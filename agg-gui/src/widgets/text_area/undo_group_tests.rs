//! Tests for how [`TextArea`] groups edits into undo steps (`undo_group.rs`,
//! `undo_stack.rs`): typed runs, word boundaries, Backspace / Delete runs,
//! and every boundary that ends a run (caret moves, clicks, a pause, paste,
//! Enter, an input-method commit, an outside change, undo). Driven through
//! real `KeyDown` / mouse events on the virtual UI clock.

use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::clock;
use crate::event::{Event, MouseButton};
use crate::geometry::Point;
use crate::widget::Widget;

const FONT_BYTES: &[u8] = include_bytes!("../../../../demo/assets/CascadiaCode.ttf");

fn area(text: &str) -> TextArea {
    let font = Arc::new(Font::from_slice(FONT_BYTES).expect("font"));
    let mut ta = TextArea::new(font).with_text(text);
    ta.layout(Size::new(400.0, 200.0));
    ta.set_cursor_to_end();
    ta
}

fn key(ta: &mut TextArea, key: Key) {
    ta.on_event(&Event::KeyDown {
        key,
        modifiers: Modifiers::default(),
    });
}

fn type_str(ta: &mut TextArea, s: &str) {
    for c in s.chars() {
        key(ta, Key::Char(c));
    }
}

fn ctrl_key(ta: &mut TextArea, c: char) {
    ta.on_event(&Event::KeyDown {
        key: Key::Char(c),
        modifiers: Modifiers {
            ctrl: true,
            ..Modifiers::default()
        },
    });
}

/// Undo once per call, collecting the text after each, until nothing is left.
fn undo_trail(ta: &mut TextArea) -> Vec<String> {
    let mut trail = Vec::new();
    while ta.can_undo() {
        ctrl_key(ta, 'z');
        trail.push(ta.text());
    }
    trail
}

#[test]
fn a_typed_word_is_one_step() {
    let _clock = clock::scoped_virtual(None);
    let mut ta = area("");
    type_str(&mut ta, "this");
    ctrl_key(&mut ta, 'z');
    assert_eq!(ta.text(), "");
    assert!(!ta.can_undo());
}

/// The VS Code rule: a space typed after a word starts a new step, and the
/// word typed right after that one space joins it.
#[test]
fn a_space_after_a_word_starts_a_step_that_the_next_word_joins() {
    let _clock = clock::scoped_virtual(None);
    let mut ta = area("");
    type_str(&mut ta, "this is");
    assert_eq!(undo_trail(&mut ta), ["this", ""]);
}

#[test]
fn punctuation_after_a_word_starts_a_step() {
    let _clock = clock::scoped_virtual(None);
    let mut ta = area("");
    type_str(&mut ta, "foo.bar");
    assert_eq!(undo_trail(&mut ta), ["foo", ""]);
}

#[test]
fn a_word_after_two_separators_starts_a_step() {
    let _clock = clock::scoped_virtual(None);
    let mut ta = area("");
    type_str(&mut ta, "a, b");
    assert_eq!(undo_trail(&mut ta), ["a, ", "a", ""]);
}

#[test]
fn an_apostrophe_stays_inside_the_word() {
    let _clock = clock::scoped_virtual(None);
    let mut ta = area("");
    type_str(&mut ta, "don't");
    assert_eq!(undo_trail(&mut ta), [""]);
}

#[test]
fn a_caret_move_between_typing_splits_the_step() {
    let _clock = clock::scoped_virtual(None);
    let mut ta = area("");
    type_str(&mut ta, "ab");
    key(&mut ta, Key::ArrowLeft);
    key(&mut ta, Key::ArrowRight);
    type_str(&mut ta, "cd");
    assert_eq!(ta.text(), "abcd");
    assert_eq!(undo_trail(&mut ta), ["ab", ""]);
}

#[test]
fn a_click_between_typing_splits_the_step() {
    let _clock = clock::scoped_virtual(None);
    let mut ta = area("");
    type_str(&mut ta, "ab");
    // Click past the end of the text: the caret stays at the end.
    let pos = Point::new(300.0, 190.0);
    ta.on_event(&Event::MouseDown {
        button: MouseButton::Left,
        pos,
        modifiers: Modifiers::default(),
    });
    ta.on_event(&Event::MouseUp {
        button: MouseButton::Left,
        pos,
        modifiers: Modifiers::default(),
    });
    assert_eq!(ta.cursor(), 2);
    type_str(&mut ta, "cd");
    assert_eq!(undo_trail(&mut ta), ["ab", ""]);
}

#[test]
fn a_selection_change_splits_the_step() {
    let _clock = clock::scoped_virtual(None);
    let mut ta = area("");
    type_str(&mut ta, "ab");
    ta.on_event(&Event::KeyDown {
        key: Key::ArrowLeft,
        modifiers: Modifiers {
            shift: true,
            ..Modifiers::default()
        },
    });
    type_str(&mut ta, "xy");
    assert_eq!(ta.text(), "axy");
    assert_eq!(undo_trail(&mut ta), ["ab", ""]);
}

#[test]
fn backspace_runs_merge_and_typing_after_them_is_a_new_step() {
    let _clock = clock::scoped_virtual(None);
    let mut ta = area("");
    type_str(&mut ta, "hello");
    for _ in 0..3 {
        key(&mut ta, Key::Backspace);
    }
    type_str(&mut ta, "y");
    assert_eq!(ta.text(), "hey");
    assert_eq!(undo_trail(&mut ta), ["he", "hello", ""]);
}

#[test]
fn delete_runs_merge_but_not_with_backspace() {
    let _clock = clock::scoped_virtual(None);
    let mut ta = area("abcdef");
    for _ in 0..3 {
        key(&mut ta, Key::ArrowLeft);
    }
    key(&mut ta, Key::Delete);
    key(&mut ta, Key::Delete);
    key(&mut ta, Key::Backspace);
    key(&mut ta, Key::Backspace);
    assert_eq!(ta.text(), "af");
    assert_eq!(undo_trail(&mut ta), ["abcf", "abcdef"]);
}

#[test]
fn a_pause_splits_the_step() {
    let _clock = clock::scoped_virtual(None);
    let mut ta = area("");
    type_str(&mut ta, "ab");
    clock::advance(Duration::from_millis(1000));
    type_str(&mut ta, "cd");
    assert_eq!(undo_trail(&mut ta), ["ab", ""]);
}

#[test]
fn a_short_pause_keeps_the_step() {
    let _clock = clock::scoped_virtual(None);
    let mut ta = area("");
    for c in "abcd".chars() {
        clock::advance(Duration::from_millis(900));
        key(&mut ta, Key::Char(c));
    }
    assert_eq!(undo_trail(&mut ta), [""]);
}

#[test]
fn paste_is_its_own_step() {
    let _clock = clock::scoped_virtual(None);
    let _clip = crate::clipboard::simulate();
    crate::clipboard::set_text("PASTE");
    let mut ta = area("");
    type_str(&mut ta, "ab");
    ctrl_key(&mut ta, 'v');
    type_str(&mut ta, "cd");
    assert_eq!(ta.text(), "abPASTEcd");
    assert_eq!(undo_trail(&mut ta), ["abPASTE", "ab", ""]);
}

#[test]
fn enter_is_its_own_step() {
    let _clock = clock::scoped_virtual(None);
    let mut ta = area("");
    type_str(&mut ta, "ab");
    key(&mut ta, Key::Enter);
    type_str(&mut ta, "cd");
    assert_eq!(undo_trail(&mut ta), ["ab\n", "ab", ""]);
}

#[test]
fn an_input_method_commit_is_its_own_step() {
    let _clock = clock::scoped_virtual(None);
    let mut ta = area("");
    ta.on_event(&Event::FocusGained);
    type_str(&mut ta, "ab");
    ta.on_event(&Event::ImePreedit {
        text: "ni".into(),
        cursor: Some((2, 2)),
    });
    ta.on_event(&Event::TextInput { text: "你".into() });
    type_str(&mut ta, "cd");
    assert_eq!(ta.text(), "ab你cd");
    assert_eq!(undo_trail(&mut ta), ["ab你", "ab", ""]);
}

#[test]
fn redo_reapplies_whole_groups() {
    let _clock = clock::scoped_virtual(None);
    let mut ta = area("");
    type_str(&mut ta, "this is");
    ta.undo();
    ta.undo();
    assert_eq!(ta.text(), "");
    ta.redo();
    assert_eq!(ta.text(), "this");
    ta.redo();
    assert_eq!(ta.text(), "this is");
    assert!(!ta.can_redo());
}

#[test]
fn typing_after_an_undo_does_not_join_the_undone_group() {
    let _clock = clock::scoped_virtual(None);
    let mut ta = area("");
    type_str(&mut ta, "ab");
    ta.undo();
    type_str(&mut ta, "cd");
    assert_eq!(undo_trail(&mut ta), [""]);
    ta.redo();
    assert_eq!(ta.text(), "cd");
}

#[test]
fn an_outside_change_between_typed_letters_splits_the_group() {
    let _clock = clock::scoped_virtual(None);
    let mut ta = area("");
    type_str(&mut ta, "ab");
    {
        let edit = ta.edit_state();
        let mut st = edit.borrow_mut();
        st.text.push('X');
        st.cursor = st.text.len();
        st.anchor = st.cursor;
        st.note_text_change();
    }
    type_str(&mut ta, "cd");
    assert_eq!(ta.text(), "abXcd");
    assert_eq!(undo_trail(&mut ta), ["abX", "ab", ""]);
}

#[test]
fn record_outside_change_ends_the_group_even_without_a_text_change() {
    let _clock = clock::scoped_virtual(None);
    let mut ta = area("");
    type_str(&mut ta, "ab");
    {
        let edit = ta.edit_state();
        edit.borrow_mut().note_text_change();
    }
    ta.history().record_outside_change();
    type_str(&mut ta, "cd");
    assert_eq!(undo_trail(&mut ta), ["ab", ""]);
}

#[test]
fn a_merged_keystroke_adds_no_snapshot() {
    let _clock = clock::scoped_virtual(None);
    let mut ta = area("");
    type_str(&mut ta, "abcdefgh");
    let history = ta.history();
    assert_eq!(history.step_count(), 1);
    // The empty baseline and the step's after, which is the text now.
    assert_eq!(history.memory_bytes(), "abcdefgh".len());
}

#[test]
fn typing_continues_its_group_on_a_rebuilt_area() {
    let _clock = clock::scoped_virtual(None);
    let font = Arc::new(Font::from_slice(FONT_BYTES).expect("font"));
    let history = TextAreaHistory::new(Rc::new(RefCell::new(TextEditState::default())));
    let mut ta = TextArea::new(Arc::clone(&font)).with_history(history.clone());
    ta.layout(Size::new(400.0, 200.0));
    type_str(&mut ta, "ab");
    let mut ta = TextArea::new(font).with_history(history.clone());
    ta.layout(Size::new(400.0, 200.0));
    type_str(&mut ta, "cd");
    assert_eq!(ta.text(), "abcd");
    assert_eq!(undo_trail(&mut ta), [""]);
}
