//! Tests for the undo half of the shared [`TextAreaHistory`] handle
//! (`history.rs`, `undo_stack.rs`): a [`TextArea`] rebuilt with the same
//! handle continues its undo stack, an edit made outside the area is a step
//! of its own, two handles never share a step, a read-only area built on a
//! handle still refuses edits, the builder order does not matter, the steps
//! share their text snapshots, an area
//! built without a handle keeps its own history as before, and the
//! handle's revision comes back with undo and redo and moves with every
//! other change. The scroll half
//! is tested in `history_scroll_tests.rs`, the byte budget and the edge
//! cases in `history_edge_tests.rs`.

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
        cursor: text.len(),
        anchor: text.len(),
        epoch: 0,
    }))
}

/// A laid-out area on `history`, as an app's rebuild makes one.
fn area_on(history: &TextAreaHistory) -> TextArea {
    let mut ta = TextArea::new(font()).with_history(history.clone());
    ta.layout(Size::new(400.0, 200.0));
    ta
}

fn type_char(ta: &mut TextArea, c: char) {
    ta.on_event(&Event::KeyDown {
        key: Key::Char(c),
        modifiers: Modifiers::default(),
    });
}

/// Type `c` as an undo step of its own: the run of typing it would extend
/// (`undo_group.rs`) is ended first, as a caret move or a pause would.
fn type_step(ta: &mut TextArea, c: char) {
    ta.break_undo_group();
    type_char(ta, c);
}

fn ctrl_z(ta: &mut TextArea) {
    ta.on_event(&Event::KeyDown {
        key: Key::Char('z'),
        modifiers: Modifiers {
            ctrl: true,
            ..Modifiers::default()
        },
    });
}

#[test]
fn undo_and_redo_survive_a_rebuild_with_the_same_handle() {
    let history = TextAreaHistory::new(state("ab"));
    let mut first = area_on(&history);
    type_step(&mut first, 'c');
    type_step(&mut first, 'd');
    drop(first);

    let mut second = area_on(&history);
    assert_eq!(second.text(), "abcd");
    assert!(second.can_undo());
    ctrl_z(&mut second);
    assert_eq!(second.text(), "abc");
    ctrl_z(&mut second);
    assert_eq!(second.text(), "ab");
    assert!(
        !second.can_undo(),
        "the text the handle started with is where undo stops"
    );
    drop(second);

    let mut third = area_on(&history);
    assert!(third.can_redo());
    third.redo();
    assert_eq!(third.text(), "abc");
    third.redo();
    assert_eq!(third.text(), "abcd");
}

#[test]
fn separate_steps_stay_separate_across_a_rebuild() {
    let history = TextAreaHistory::new(state(""));
    let mut first = area_on(&history);
    type_step(&mut first, 'a');
    drop(first);
    let mut second = area_on(&history);
    type_step(&mut second, 'b');
    second.undo();
    assert_eq!(second.text(), "a");
    second.undo();
    assert_eq!(second.text(), "");
}

#[test]
fn the_handle_order_against_with_edit_state_does_not_matter() {
    let edit = state("x");
    let history = TextAreaHistory::new(Rc::clone(&edit));
    let mut first = area_on(&history);
    type_char(&mut first, 'y');
    drop(first);

    let after = TextArea::new(font())
        .with_edit_state(Rc::clone(&edit))
        .with_history(history.clone());
    assert!(after.can_undo());
    let before = TextArea::new(font())
        .with_history(history.clone())
        .with_edit_state(Rc::clone(&edit));
    assert!(
        before.can_undo(),
        "re-binding the handle's own state keeps its steps"
    );

    // A different state leaves the handle alone and gets a history of its own.
    let other = TextArea::new(font())
        .with_history(history.clone())
        .with_edit_state(state("z"));
    assert!(!other.can_undo());
    assert!(history.can_undo());
}

#[test]
fn two_handles_are_independent() {
    let one = TextAreaHistory::new(state(""));
    let two = TextAreaHistory::new(state(""));
    let mut a = area_on(&one);
    type_char(&mut a, '1');
    a.set_scroll_offset(0.0);
    let mut b = area_on(&two);
    type_char(&mut b, '2');
    type_char(&mut b, '2');
    drop((a, b));

    let mut a = area_on(&one);
    a.undo();
    assert_eq!(a.text(), "");
    assert!(!a.can_undo());
    let b = area_on(&two);
    assert_eq!(b.text(), "22");
    assert!(two.can_undo());
}

#[test]
fn a_read_only_area_on_a_handle_still_refuses_edits_and_undo() {
    let history = TextAreaHistory::new(state("ab"));
    let mut editable = area_on(&history);
    type_char(&mut editable, 'c');
    drop(editable);

    let mut ta = TextArea::new(font())
        .with_history(history.clone())
        .with_read_only(true);
    ta.layout(Size::new(400.0, 200.0));
    ta.on_event(&Event::FocusGained);
    type_char(&mut ta, 'x');
    ctrl_z(&mut ta);
    ta.undo();
    assert_eq!(ta.text(), "abc");
    assert!(!ta.can_undo());
    assert!(history.can_undo(), "the steps wait for an editable area");
}

#[test]
fn clearing_the_handle_makes_the_current_text_where_undo_stops() {
    let edit = state("");
    let history = TextAreaHistory::new(Rc::clone(&edit));
    let mut ta = area_on(&history);
    type_char(&mut ta, 'a');
    // A reload from disk: the text is replaced from outside and the history
    // that led to the old text is forgotten.
    {
        let mut st = edit.borrow_mut();
        st.text = "reloaded".to_string();
        st.cursor = 0;
        st.anchor = 0;
        st.note_text_change();
    }
    history.clear();
    assert!(!ta.can_undo());
    ctrl_z(&mut ta);
    assert_eq!(ta.text(), "reloaded");
    ta.set_cursor_to_end();
    type_char(&mut ta, '!');
    ta.undo();
    assert_eq!(ta.text(), "reloaded");
    assert!(!ta.can_undo());
}

#[test]
fn with_text_on_a_handle_is_a_new_baseline() {
    let history = TextAreaHistory::new(state(""));
    let mut first = area_on(&history);
    type_char(&mut first, 'a');
    drop(first);
    let ta = TextArea::new(font())
        .with_history(history.clone())
        .with_text("fresh");
    assert!(!ta.can_undo());
    assert_eq!(history.edit_state().borrow().text, "fresh");
}

#[test]
fn areas_without_a_handle_keep_their_own_history() {
    let edit = state("");
    let mut a = TextArea::new(font()).with_edit_state(Rc::clone(&edit));
    a.layout(Size::new(400.0, 200.0));
    type_char(&mut a, 'a');
    drop(a);
    let b = TextArea::new(font()).with_edit_state(Rc::clone(&edit));
    assert_eq!(b.text(), "a");
    assert!(
        !b.can_undo(),
        "with_edit_state alone starts a fresh history, as before"
    );
}

/// Replace the whole buffer from outside the area, as an app's other view or
/// a replace command does.
fn write_outside(edit: &Rc<RefCell<TextEditState>>, text: &str) {
    let mut st = edit.borrow_mut();
    st.text = text.to_string();
    st.cursor = 0;
    st.anchor = 0;
    st.note_text_change();
}

#[test]
fn an_outside_change_while_no_area_is_shown_is_one_undo_step() {
    let edit = state("");
    let history = TextAreaHistory::new(Rc::clone(&edit));
    let mut first = area_on(&history);
    type_char(&mut first, 'a');
    drop(first);
    write_outside(&edit, "a and a paragraph");

    let mut second = area_on(&history);
    assert!(second.can_undo());
    second.undo();
    assert_eq!(
        second.text(),
        "a",
        "undo takes back the outside change alone"
    );
    second.undo();
    assert_eq!(second.text(), "");
    second.redo();
    second.redo();
    assert_eq!(
        second.text(),
        "a and a paragraph",
        "redo reaches the outside change"
    );
}

#[test]
fn an_outside_change_while_the_area_is_live_is_one_undo_step() {
    let edit = state("x");
    let history = TextAreaHistory::new(Rc::clone(&edit));
    let mut ta = area_on(&history);
    type_char(&mut ta, 'y');
    write_outside(&edit, "replaced");
    ctrl_z(&mut ta);
    assert_eq!(ta.text(), "xy");
    ctrl_z(&mut ta);
    assert_eq!(ta.text(), "x");
}

#[test]
fn redo_after_an_outside_change_does_not_overwrite_it() {
    let edit = state("");
    let history = TextAreaHistory::new(Rc::clone(&edit));
    let mut ta = area_on(&history);
    type_char(&mut ta, 'a');
    ta.undo();
    write_outside(&edit, "outside");
    assert!(!ta.can_redo());
    ta.redo();
    assert_eq!(ta.text(), "outside");
    ta.undo();
    assert_eq!(ta.text(), "");
}

#[test]
fn text_set_before_the_handle_goes_into_the_handles_buffer() {
    let edit = state("old");
    let history = TextAreaHistory::new(Rc::clone(&edit));
    let ta = TextArea::new(font())
        .with_text("x")
        .with_history(history.clone());
    assert_eq!(ta.text(), "x");
    assert_eq!(edit.borrow().text, "x");
    assert!(
        !ta.can_undo(),
        "built text is where undo stops, in either order"
    );
}

/// A text of `len` bytes with `steps` characters typed at its end.
fn typed_steps(history: &TextAreaHistory, steps: usize) -> TextArea {
    let mut ta = area_on(history);
    ta.set_cursor_to_end();
    for _ in 0..steps {
        type_step(&mut ta, 'k');
    }
    ta
}

#[test]
fn steps_hold_their_edits_not_the_text() {
    let text = "z".repeat(1000);
    let history = TextAreaHistory::new(state(&text));
    let _ta = typed_steps(&history, 10);
    assert_eq!(history.step_count(), 10);
    // Each step holds the one byte it typed; a copy of the text per step
    // would be about 10 000.
    assert_eq!(history.memory_bytes(), 10);
}

// ---- revision ------------------------------------------------------------------------

#[test]
fn undo_and_redo_come_back_to_the_same_revision() {
    let history = TextAreaHistory::new(state("ab"));
    let mut ta = area_on(&history);
    let start = history.revision();
    assert!(
        start.is_some(),
        "the history knows the text it started from"
    );
    type_step(&mut ta, 'c');
    let one = history.revision();
    assert_ne!(one, start);
    type_step(&mut ta, 'd');
    let two = history.revision();
    assert_ne!(two, one);
    ta.undo();
    assert_eq!(
        history.revision(),
        one,
        "undo comes back to the step's text"
    );
    ta.undo();
    assert_eq!(history.revision(), start);
    ta.redo();
    assert_eq!(history.revision(), one, "so does redo");
    ta.redo();
    assert_eq!(history.revision(), two);
}

#[test]
fn a_run_of_typing_moves_the_revision_on_every_key() {
    let history = TextAreaHistory::new(state(""));
    let mut ta = area_on(&history);
    type_char(&mut ta, 'a');
    let a = history.revision();
    type_char(&mut ta, 'b');
    assert_eq!(history.step_count(), 1, "one run, one step");
    let ab = history.revision();
    assert_ne!(ab, a, "the step grew, so its text is new");
    ta.undo();
    assert_eq!(ta.text(), "");
    ta.redo();
    assert_eq!(history.revision(), ab);
}

#[test]
fn caret_moves_keep_the_revision_and_other_changes_move_it() {
    let edit = state("one two");
    let history = TextAreaHistory::new(Rc::clone(&edit));
    let mut ta = area_on(&history);
    let start = history.revision();
    ta.on_event(&Event::KeyDown {
        key: Key::ArrowLeft,
        modifiers: Modifiers::default(),
    });
    assert_eq!(history.revision(), start, "a caret move is no new text");

    // Typed and deleted again: the same text, but a new revision.
    type_step(&mut ta, 'x');
    ta.on_event(&Event::KeyDown {
        key: Key::Backspace,
        modifiers: Modifiers::default(),
    });
    assert_eq!(ta.text(), "one two");
    assert_ne!(history.revision(), start);

    // A write from outside the area is unknown until the history records it.
    let before = history.revision();
    {
        let mut st = edit.borrow_mut();
        st.text = "outside".to_string();
        st.note_text_change();
    }
    assert_eq!(history.revision(), None);
    history.record_outside_change();
    let outside = history.revision();
    assert!(outside.is_some() && outside != before);
    ta.undo();
    assert_eq!(
        history.revision(),
        before,
        "undo takes the outside change back"
    );

    history.clear();
    assert!(history.revision().is_some() && history.revision() != before);
}

#[test]
fn two_histories_never_share_a_revision() {
    let one = TextAreaHistory::new(state("same"));
    let two = TextAreaHistory::new(state("same"));
    assert_ne!(one.revision(), two.revision());
}
