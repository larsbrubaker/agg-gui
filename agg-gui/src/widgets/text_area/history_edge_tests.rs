//! Edge cases of a [`TextArea`]'s undo history (`undo.rs`, `undo_stack.rs`,
//! `history.rs`): an input-method composition never enters the history or
//! leaves a stale range behind, an outside change recorded on demand
//! (`TextAreaHistory::record_outside_change`), two areas on one handle, a
//! read-only area made editable with an outside change pending, the builder
//! chain an app's rebuild uses, the step floor and redo eviction of the byte
//! budget, and the memory the steps hold across undo and redo.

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

fn area_on(history: &TextAreaHistory) -> TextArea {
    let mut ta = TextArea::new(font()).with_history(history.clone());
    ta.layout(Size::new(400.0, 200.0));
    ta.on_event(&Event::FocusGained);
    ta
}

fn key(ta: &mut TextArea, key: Key) {
    ta.on_event(&Event::KeyDown {
        key,
        modifiers: Modifiers::default(),
    });
}

fn type_char(ta: &mut TextArea, c: char) {
    key(ta, Key::Char(c));
}

/// Type `c` as an undo step of its own: the run of typing it would extend
/// (`undo_group.rs`) is ended first, as a caret move or a pause would.
fn type_step(ta: &mut TextArea, c: char) {
    ta.break_undo_group();
    type_char(ta, c);
}

fn preedit(ta: &mut TextArea, text: &str) {
    ta.on_event(&Event::ImePreedit {
        text: text.to_string(),
        cursor: Some((text.len(), text.len())),
    });
}

fn commit(ta: &mut TextArea, text: &str) {
    ta.on_event(&Event::TextInput {
        text: text.to_string(),
    });
}

fn write_outside(edit: &Rc<RefCell<TextEditState>>, text: &str) {
    let mut st = edit.borrow_mut();
    st.text = text.to_string();
    st.cursor = st.text.len();
    st.anchor = st.cursor;
    st.note_text_change();
}

// ── Input-method composition ─────────────────────────────────────────────

#[test]
fn undo_and_redo_during_a_composition_cancel_it_first() {
    let history = TextAreaHistory::new(state(""));
    let mut ta = area_on(&history);
    type_char(&mut ta, 'a');
    preedit(&mut ta, "ka");
    assert_eq!(ta.text(), "aka");
    ta.undo();
    assert!(ta.preedit().is_none(), "the composition is cancelled");
    assert_eq!(ta.text(), "");
    ta.redo();
    assert_eq!(ta.text(), "a");
    ta.undo();
    assert_eq!(ta.text(), "", "the preedit never became a step");
    assert!(!ta.can_undo());
}

#[test]
fn backspace_during_a_composition_cancels_it_and_deletes_real_text() {
    let history = TextAreaHistory::new(state("ab"));
    let mut ta = area_on(&history);
    preedit(&mut ta, "ka");
    key(&mut ta, Key::Backspace);
    assert!(ta.preedit().is_none());
    assert_eq!(ta.text(), "a");
    ta.undo();
    assert_eq!(ta.text(), "ab");
    assert!(!ta.can_undo());
}

#[test]
fn an_outside_write_during_a_composition_survives_the_commit_and_undo() {
    let edit = state("ab");
    let history = TextAreaHistory::new(Rc::clone(&edit));
    let mut ta = area_on(&history);
    preedit(&mut ta, "ka");
    write_outside(&edit, "written");
    commit(&mut ta, "x");
    assert!(ta.preedit().is_none());
    assert_eq!(
        ta.text(),
        "writtenx",
        "the stale composition range deletes nothing"
    );
    ta.undo();
    assert_eq!(
        ta.text(),
        "written",
        "the commit and the outside write are separate steps"
    );
    ta.undo();
    assert_eq!(ta.text(), "ab");
}

#[test]
fn undo_during_a_composition_keeps_an_outside_write() {
    let edit = state("ab");
    let history = TextAreaHistory::new(Rc::clone(&edit));
    let mut ta = area_on(&history);
    preedit(&mut ta, "ka");
    write_outside(&edit, "written");
    ta.undo();
    assert_eq!(ta.text(), "ab");
    ta.redo();
    assert_eq!(ta.text(), "written", "redo brings the outside write back");
    assert!(ta.preedit().is_none());
}

#[test]
fn a_composition_alone_is_nothing_to_undo() {
    let history = TextAreaHistory::new(state("ab"));
    let mut ta = area_on(&history);
    preedit(&mut ta, "ka");
    assert!(!ta.can_undo(), "a fresh area with only a preedit shown");
    assert!(!ta.can_redo());
}

// ── Outside changes ──────────────────────────────────────────────────────

#[test]
fn record_outside_change_makes_each_write_its_own_step() {
    let edit = state("one");
    let history = TextAreaHistory::new(Rc::clone(&edit));
    let mut ta = area_on(&history);
    write_outside(&edit, "two");
    history.record_outside_change();
    write_outside(&edit, "three");
    history.record_outside_change();
    assert_eq!(history.step_count(), 2);
    ta.undo();
    assert_eq!(ta.text(), "two");
    ta.undo();
    assert_eq!(ta.text(), "one");
}

#[test]
fn two_areas_on_one_handle_share_an_outside_change() {
    let edit = state("t");
    let history = TextAreaHistory::new(Rc::clone(&edit));
    let mut a = area_on(&history);
    let mut b = area_on(&history);
    write_outside(&edit, "w");
    type_char(&mut a, 'x');
    assert_eq!(b.text(), "wx");
    b.undo();
    assert_eq!(b.text(), "w");
    b.undo();
    assert_eq!(b.text(), "t");
    assert!(!a.can_undo());
}

#[test]
fn a_read_only_area_made_editable_undoes_a_pending_outside_change() {
    let edit = state("t");
    let history = TextAreaHistory::new(Rc::clone(&edit));
    let mut ta = TextArea::new(font())
        .with_history(history.clone())
        .with_read_only(true);
    ta.layout(Size::new(400.0, 200.0));
    write_outside(&edit, "w");
    assert!(!ta.can_undo());
    ta.undo();
    assert_eq!(ta.text(), "w");
    ta.set_read_only(false);
    assert!(ta.can_undo());
    ta.undo();
    assert_eq!(ta.text(), "t");
}

// ── Builders ─────────────────────────────────────────────────────────────

#[test]
fn with_edit_state_after_with_text_leaves_the_handles_history_alone() {
    let edit = state("kept");
    let history = TextAreaHistory::new(Rc::clone(&edit));
    let mut first = area_on(&history);
    type_char(&mut first, '!');
    edit.borrow_mut().cursor = 2;
    edit.borrow_mut().anchor = 2;
    drop(first);

    let ta = TextArea::new(font())
        .with_text("placeholder")
        .with_edit_state(Rc::clone(&edit))
        .with_history(history.clone());
    assert_eq!(ta.text(), "kept!");
    assert_eq!(ta.cursor(), 2, "the caret stays where it was");
    assert!(ta.can_undo(), "the steps survive the rebuild");
}

// ── Byte budget and memory ───────────────────────────────────────────────

fn typed(history: &TextAreaHistory, steps: usize) -> TextArea {
    let mut ta = area_on(history);
    ta.set_cursor_to_end();
    for _ in 0..steps {
        type_step(&mut ta, 'k');
    }
    ta
}

/// An area on `history` with `steps` pastes of `bytes` bytes each at its
/// end, each paste a step holding its `bytes`.
fn pasted(history: &TextAreaHistory, steps: usize, bytes: usize) -> TextArea {
    let mut ta = area_on(history);
    ta.set_cursor_to_end();
    for _ in 0..steps {
        commit(&mut ta, &"p".repeat(bytes));
    }
    ta
}

#[test]
fn the_budget_keeps_at_least_the_step_floor() {
    let history = TextAreaHistory::new(state(&"z".repeat(5000))).with_byte_budget(100);
    let _ta = pasted(&history, MIN_UNDO_STEPS + 5, 50);
    assert_eq!(history.step_count(), MIN_UNDO_STEPS);
}

#[test]
fn the_budget_drops_the_oldest_steps_past_the_floor() {
    let history = TextAreaHistory::new(state(&"z".repeat(1000))).with_byte_budget(20_000);
    let mut ta = pasted(&history, 40, 1000);
    let steps = history.step_count();
    assert!(steps > MIN_UNDO_STEPS && steps < 40, "{steps} steps kept");
    assert!(history.memory_bytes() <= 20_000);
    for _ in 0..steps {
        ta.undo();
    }
    assert_eq!(
        ta.text().len(),
        41_000 - steps * 1000,
        "the newest steps were kept"
    );
    assert!(!ta.can_undo());
}

#[test]
fn a_smaller_budget_drops_redo_steps_before_undo_steps() {
    let history = TextAreaHistory::new(state(&"z".repeat(1000))).with_byte_budget(usize::MAX);
    let mut ta = pasted(&history, 30, 1000);
    for _ in 0..5 {
        ta.undo();
    }
    assert_eq!((history.step_count(), history.redo_step_count()), (25, 5));
    let undo_only = 25 * 1000;
    history.set_byte_budget(undo_only + 1000);
    assert_eq!(history.step_count(), 25, "the undo steps are kept");
    assert!(
        history.redo_step_count() < 5,
        "the furthest redo steps go first"
    );
    assert!(history.memory_bytes() <= undo_only + 1000);
    // What is left still redoes in order.
    ta.redo();
    assert_eq!(ta.text().len(), 27_000);
}

#[test]
fn typing_into_a_text_bigger_than_the_budget_keeps_every_step() {
    let history = TextAreaHistory::new(state(&"z".repeat(5000))).with_byte_budget(100);
    let _ta = typed(&history, MIN_UNDO_STEPS + 5);
    assert_eq!(
        history.step_count(),
        MIN_UNDO_STEPS + 5,
        "a typed step costs its byte, not the text"
    );
}

#[test]
fn undo_and_redo_add_no_memory() {
    let history = TextAreaHistory::new(state(&"z".repeat(1000)));
    let mut ta = typed(&history, 5);
    let bytes = history.memory_bytes();
    ta.undo();
    ta.undo();
    assert_eq!(history.memory_bytes(), bytes);
    ta.redo();
    ta.redo();
    assert_eq!(history.memory_bytes(), bytes);
}

// ── A dictation resumed in a rebuilt area ────────────────────────────────
//
// `resume_text_input(caret, tail, true)` adopts a dictation's shown tail that
// the replaced area left in the shared buffer. The tail is uncommitted: the
// area's committed text (`text_input_value`) leaves it out, as the replaced
// area's did. The App commits it before a typed key reaches the area
// (`voice_session::end_keeping_tail`), and a cancelled dictation discards it
// (`voice_session::cancel`), as in an area that was never rebuilt.

/// An area on a buffer holding "say " plus the replaced area's dictation
/// tail "hello", resumed over it.
fn resumed_dictation() -> (TextArea, TextAreaHistory) {
    let edit = state("say ");
    let history = TextAreaHistory::new(Rc::clone(&edit));
    write_outside(&edit, "say hello");
    let mut ta = area_on(&history);
    assert!(ta.resume_text_input(4, "hello", true));
    assert_eq!(
        ta.text_input_value().as_deref(),
        Some("say "),
        "the tail is not committed"
    );
    (ta, history)
}

#[test]
fn cancelling_a_resumed_dictation_keeps_every_committed_character() {
    let (mut ta, _history) = resumed_dictation();
    preedit(&mut ta, "");
    assert!(ta.preedit().is_none());
    assert_eq!(ta.text(), "say ", "only the uncommitted tail goes");
    assert_eq!(ta.text_input_value().as_deref(), Some("say "));
}

#[test]
fn a_key_after_a_resumed_dictation_commits_the_tail_first() {
    let (mut ta, _history) = resumed_dictation();
    // What the App delivers before the key: the tail, committed.
    commit(&mut ta, "hello");
    key(&mut ta, Key::Backspace);
    assert_eq!(ta.text(), "say hell", "the word minus one character");
    ta.undo();
    assert_eq!(ta.text(), "say hello");
    ta.undo();
    assert_eq!(ta.text(), "say ", "committing the tail was one step");
    assert!(!ta.can_undo());
}

#[test]
fn committing_a_replacement_over_a_resumed_dictation_is_one_step() {
    let (mut ta, _history) = resumed_dictation();
    commit(&mut ta, "world");
    assert_eq!(ta.text(), "say world");
    ta.undo();
    assert_eq!(ta.text(), "say ", "undo returns to the committed text");
    assert!(!ta.can_undo());
    ta.redo();
    assert_eq!(ta.text(), "say world");
}
