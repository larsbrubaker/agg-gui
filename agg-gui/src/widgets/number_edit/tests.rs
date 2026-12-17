//! Unit tests for [`NumberEdit`]: Up / Down stepping, the commit's fallback
//! to the last good value, expression commits, range clamping, the
//! constructor's option checks and the whole-edit judge on paste.
//!
//! Events go through `send`, which mirrors routed dispatch for a focused
//! field: the box's `preview_event` first, then the field unless the preview
//! consumed it. TextEditTests' NumEdit tests (the C#-ported ones) are in
//! agg-gui-automation's `tests/text_edit/num_edit.rs`.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use super::*;
use crate::event::{Event, Key, Modifiers};

const FONT_BYTES: &[u8] = include_bytes!("../../../../demo/assets/CascadiaCode.ttf");

fn font() -> Arc<Font> {
    Arc::new(Font::from_slice(FONT_BYTES).expect("font"))
}

fn decimal_edit(start: f64) -> NumberEdit {
    let mut edit = NumberEdit::new(
        font(),
        NumberEditOptions {
            starting_value: start,
            allow_negatives: true,
            allow_decimals: true,
            ..NumberEditOptions::default()
        },
    )
    .expect("valid options");
    send(&mut edit, &Event::FocusGained);
    edit
}

fn send(edit: &mut NumberEdit, event: &Event) {
    if edit.preview_event(event).is_consumed() {
        return;
    }
    edit.children_mut()[0].on_event(event);
}

fn key(edit: &mut NumberEdit, key: Key) {
    send(
        edit,
        &Event::KeyDown {
            key,
            modifiers: Modifiers::default(),
        },
    );
}

fn type_text(edit: &mut NumberEdit, text: &str) {
    for c in text.chars() {
        key(edit, Key::Char(c));
    }
}

fn clear(edit: &mut NumberEdit) {
    edit.text_field_mut().expect("field").set_text("");
}

fn record_commits(edit: NumberEdit) -> (NumberEdit, Rc<RefCell<Vec<NumberCommit>>>) {
    let commits = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&commits);
    let edit = edit.on_edit_complete(move |commit| sink.borrow_mut().push(commit.clone()));
    (edit, commits)
}

/// C#'s `OnKeyDown` steps on Up / Down only when the base edit widget left
/// the key unhandled, and the base always handles both (caret to the line
/// above / below), so C#'s stepping never runs. The box steps as C# meant to.
#[test]
fn rust_only_up_and_down_step_by_the_increment_and_commit() {
    let (mut edit, commits) = record_commits(decimal_edit(2.0));
    key(&mut edit, Key::ArrowUp);
    assert_eq!(edit.value(), 3.0);
    assert_eq!(edit.text(), "3");
    key(&mut edit, Key::ArrowDown);
    key(&mut edit, Key::ArrowDown);
    assert_eq!(edit.text(), "1");
    let values: Vec<f64> = commits.borrow().iter().map(|c| c.value).collect();
    assert_eq!(values, vec![3.0, 2.0, 1.0]);
}

#[test]
fn rust_only_stepping_clamps_to_the_range_and_uses_the_increment() {
    let mut edit = NumberEdit::new(
        font(),
        NumberEditOptions {
            starting_value: 4.0,
            max_value: 5.0,
            increment: 2.0,
            ..NumberEditOptions::default()
        },
    )
    .expect("valid options");
    send(&mut edit, &Event::FocusGained);
    key(&mut edit, Key::ArrowUp);
    assert_eq!(edit.value(), 5.0);
    key(&mut edit, Key::ArrowDown);
    key(&mut edit, Key::ArrowDown);
    key(&mut edit, Key::ArrowDown);
    // no negatives: the minimum was raised to 0
    assert_eq!(edit.value(), 0.0);
    assert_eq!(edit.min_value(), 0.0);
}

#[test]
fn rust_only_arrow_stepping_can_be_turned_off() {
    let mut edit = decimal_edit(2.0).with_arrow_stepping(false);
    key(&mut edit, Key::ArrowUp);
    assert_eq!(edit.text(), "2");
}

#[test]
fn rust_only_unreadable_commit_falls_back_to_the_last_good_value() {
    let (mut edit, commits) = record_commits(decimal_edit(7.5));
    clear(&mut edit);
    type_text(&mut edit, "-.");
    assert_eq!(edit.text(), "-.");
    key(&mut edit, Key::Enter);
    assert_eq!(edit.text(), "7.5");
    assert_eq!(edit.value(), 7.5);
    assert_eq!(commits.borrow().last().map(|c| c.value), Some(7.5));

    // a good entry becomes the new fallback
    clear(&mut edit);
    type_text(&mut edit, "3");
    key(&mut edit, Key::Enter);
    clear(&mut edit);
    type_text(&mut edit, ".");
    send(&mut edit, &Event::FocusLost);
    assert_eq!(edit.text(), "3");
    assert_eq!(commits.borrow().len(), 3);
}

#[test]
fn rust_only_commit_clamps_the_typed_value_into_range() {
    let mut edit = decimal_edit(0.0);
    edit.set_max_value(10.0).expect("decimal box");
    clear(&mut edit);
    type_text(&mut edit, "25");
    key(&mut edit, Key::Enter);
    assert_eq!(edit.text(), "10");
    // Enter committed the rewritten text: focus loss commits nothing more
    let (mut edit, commits) = record_commits(edit);
    send(&mut edit, &Event::FocusLost);
    assert!(commits.borrow().is_empty());
}

/// C#'s `OnEditComplete` says an expression "is left alone", but then reads
/// `Value` (the error value, 0) and writes it back, replacing "=10*2" with
/// "0". The box leaves the expression for its owner, as C# documents.
#[test]
fn rust_only_expression_commit_leaves_the_text_for_the_owner() {
    let (mut edit, commits) = record_commits(decimal_edit(4.0).with_allow_expression_entry(true));
    clear(&mut edit);
    type_text(&mut edit, "=10*2");
    key(&mut edit, Key::Enter);
    assert_eq!(edit.text(), "=10*2");
    let commit = commits.borrow().last().cloned().expect("committed");
    assert_eq!(commit.text, "=10*2");
    assert_eq!(commit.value, 4.0);
}

#[test]
fn rust_only_options_the_box_cannot_hold_are_refused() {
    let negative = NumberEditOptions {
        starting_value: -1.0,
        ..NumberEditOptions::default()
    };
    assert_eq!(
        NumberEdit::new(font(), negative).err(),
        Some(NumberEditError::NegativeNotAllowed)
    );
    let fraction = NumberEditOptions {
        increment: 0.5,
        ..NumberEditOptions::default()
    };
    assert_eq!(
        NumberEdit::new(font(), fraction).err(),
        Some(NumberEditError::FractionNotAllowed)
    );
    let mut whole = NumberEdit::new(font(), NumberEditOptions::default()).expect("defaults");
    assert_eq!(
        whole.set_max_value(2.5),
        Err(NumberEditError::FractionNotAllowed)
    );
    assert_eq!(
        whole.set_min_value(-1.0),
        Err(NumberEditError::NegativeNotAllowed)
    );
}

#[test]
fn rust_only_paste_is_judged_whole() {
    let mut edit = decimal_edit(0.0);
    clear(&mut edit);
    let field = edit.text_field_mut().expect("field");
    field.replace_range(0, 0, "1.5");
    assert_eq!(field.text(), "1.5");
    field.replace_range(3, 0, ".2");
    assert_eq!(field.text(), "1.5");
    field.replace_range(0, 3, "abc");
    assert_eq!(field.text(), "1.5");
}

#[test]
fn rust_only_max_decimal_places_rounds_what_is_shown() {
    let mut edit = decimal_edit(1.23456).with_max_decimal_places(2);
    assert_eq!(edit.text(), "1.23");
    edit.set_value(2.0);
    assert_eq!(edit.text(), "2");
}

#[test]
fn rust_only_commit_hands_the_parsed_entry_to_the_callback() {
    let edit = decimal_edit(0.0).with_text_value_parser(|text| {
        text.strip_suffix("in")
            .and_then(|n| n.parse::<f64>().ok())
            .map(|n| n * 25.4)
    });
    let (mut edit, commits) = record_commits(edit);
    clear(&mut edit);
    type_text(&mut edit, "2in");
    key(&mut edit, Key::Enter);
    let commit = commits.borrow().last().cloned().expect("committed");
    assert_eq!(commit.value, 50.8);
    assert_eq!(commit.text, "50.8");
    assert_eq!(commit.last_parsed_text.as_deref(), Some("2in"));
}

fn inch_parser(text: &str) -> Option<f64> {
    text.strip_suffix("in")
        .and_then(|n| n.parse::<f64>().ok())
        .map(|n| n * 25.4)
}

/// Up then Down on `edit`, asserting neither commits nor touches the text.
fn assert_steps_do_nothing(edit: &mut NumberEdit, commits: &Rc<RefCell<Vec<NumberCommit>>>) {
    let typed = edit.text();
    key(edit, Key::ArrowUp);
    assert_eq!(edit.text(), typed, "Up left the text as typed");
    key(edit, Key::ArrowDown);
    assert_eq!(edit.text(), typed, "Down left the text as typed");
    assert!(
        commits.borrow().is_empty(),
        "a step on {typed:?} committed {:?}",
        commits.borrow()
    );
}

/// Text the box cannot read would step from the error value (0) and commit
/// 1 or -1, a value the user never asked for; the step waits for an entry
/// it can read instead, leaving the text to keep editing.
#[test]
fn rust_only_a_step_on_letters_does_nothing() {
    let (mut edit, commits) = record_commits(decimal_edit(4.0).with_text_value_parser(inch_parser));
    clear(&mut edit);
    type_text(&mut edit, "abc");
    assert_eq!(edit.text(), "abc");
    assert_steps_do_nothing(&mut edit, &commits);
}

#[test]
fn rust_only_a_step_on_a_half_typed_parser_entry_does_nothing() {
    let (mut edit, commits) = record_commits(decimal_edit(4.0).with_text_value_parser(inch_parser));
    clear(&mut edit);
    type_text(&mut edit, "2i");
    assert_eq!(edit.text(), "2i");
    assert_steps_do_nothing(&mut edit, &commits);
}

#[test]
fn rust_only_a_step_on_an_expression_does_nothing() {
    let (mut edit, commits) = record_commits(decimal_edit(4.0).with_allow_expression_entry(true));
    clear(&mut edit);
    type_text(&mut edit, "=10*2");
    assert_eq!(edit.text(), "=10*2");
    assert_steps_do_nothing(&mut edit, &commits);
}

#[test]
fn rust_only_a_step_on_a_parser_entry_steps_its_reading() {
    let (mut edit, commits) = record_commits(decimal_edit(0.0).with_text_value_parser(inch_parser));
    clear(&mut edit);
    type_text(&mut edit, "1in");
    key(&mut edit, Key::ArrowUp);
    assert_eq!(edit.text(), "26.4");
    assert_eq!(commits.borrow().last().map(|c| c.value), Some(26.4));
}

#[test]
fn rust_only_a_step_on_a_typed_number_commits_the_next_value() {
    let (mut edit, commits) = record_commits(decimal_edit(0.0));
    clear(&mut edit);
    type_text(&mut edit, "5");
    key(&mut edit, Key::ArrowUp);
    assert_eq!(edit.text(), "6");
    let values: Vec<f64> = commits.borrow().iter().map(|c| c.value).collect();
    assert_eq!(values, vec![6.0]);
}

/// A cleared box still holds its last good value (Enter or focus loss would
/// put it back), so a step nudges that value rather than doing nothing.
#[test]
fn rust_only_a_step_on_a_cleared_box_steps_the_last_good_value() {
    let (mut edit, commits) = record_commits(decimal_edit(5.0));
    clear(&mut edit);
    key(&mut edit, Key::ArrowUp);
    assert_eq!(edit.text(), "6");
    let values: Vec<f64> = commits.borrow().iter().map(|c| c.value).collect();
    assert_eq!(values, vec![6.0]);
}

#[test]
fn rust_only_a_step_on_whitespace_steps_the_last_good_value() {
    let (mut edit, commits) = record_commits(decimal_edit(5.0));
    edit.text_field_mut().expect("field").set_text("  ");
    key(&mut edit, Key::ArrowUp);
    assert_eq!(edit.text(), "6");
    let values: Vec<f64> = commits.borrow().iter().map(|c| c.value).collect();
    assert_eq!(values, vec![6.0]);
}

/// "-", "." and "-." are numbers still being typed: a step there waits.
#[test]
fn rust_only_a_step_on_the_start_of_a_number_does_nothing() {
    for start in ["-", ".", "-."] {
        let (mut edit, commits) = record_commits(decimal_edit(5.0));
        clear(&mut edit);
        type_text(&mut edit, start);
        assert_eq!(edit.text(), start);
        assert_steps_do_nothing(&mut edit, &commits);
    }
}

/// A step selects the whole new value, as a number spinner does: a digit typed next replaces it
/// rather than going in front of it ("5", not "521"), and the caret keys still move from there.
#[test]
fn rust_only_a_step_selects_the_whole_value_so_a_digit_replaces_it() {
    let mut edit = decimal_edit(20.0);
    key(&mut edit, Key::ArrowUp);
    assert_eq!(edit.text(), "21");
    let field = edit.text_field().expect("field");
    assert_eq!(field.selection(), "21", "the stepped value is selected");
    type_text(&mut edit, "5");
    assert_eq!(edit.text(), "5", "the digit replaces the stepped value");
}

#[test]
fn rust_only_steps_go_on_from_each_stepped_value_and_end_then_a_digit_appends() {
    let mut edit = decimal_edit(20.0);
    for _ in 0..3 {
        key(&mut edit, Key::ArrowUp);
    }
    assert_eq!(edit.text(), "23", "three steps from 20");
    key(&mut edit, Key::ArrowDown);
    assert_eq!(edit.text(), "22");
    key(&mut edit, Key::End);
    type_text(&mut edit, "5");
    assert_eq!(edit.text(), "225", "End then a digit appends");
}

/// `select_all` selects the whole text of a box refilled from outside, so typing replaces it.
#[test]
fn rust_only_select_all_selects_the_whole_refilled_value() {
    let mut edit = decimal_edit(20.0);
    edit.set_value(42.0);
    edit.select_all();
    assert_eq!(edit.text_field().expect("field").selection(), "42");
    type_text(&mut edit, "7");
    assert_eq!(edit.text(), "7");
}

/// A box at 20 whose owner steps it (stepping off, the field's key interceptor writing its text
/// cell, as an owner that commits each step to its own model does), laid out and focused.
fn owner_stepped_edit() -> NumberEdit {
    let cell = Rc::new(RefCell::new(String::from("20")));
    let mut edit = NumberEdit::new(
        font(),
        NumberEditOptions {
            starting_value: 20.0,
            allow_decimals: true,
            ..NumberEditOptions::default()
        },
    )
    .expect("valid options")
    .with_arrow_stepping(false)
    .map_field(|field| {
        let step = Rc::clone(&cell);
        field
            .with_text_cell(Rc::clone(&cell))
            .with_key_intercept(move |key, _| {
                if !matches!(key, Key::ArrowUp) {
                    return false;
                }
                let next = step.borrow().parse::<f64>().map(|v| v + 1.0);
                if let Ok(next) = next {
                    *step.borrow_mut() = format_display_number(next, 0);
                }
                true
            })
    });
    edit.layout(Size::new(200.0, 32.0));
    send(&mut edit, &Event::FocusGained);
    edit
}

/// An owner that steps the box itself gets the same spinner result as the box's own stepping:
/// from 20, Up then 5 reads "5".
#[test]
fn rust_only_an_owner_step_through_the_key_intercept_selects_the_value() {
    let mut edit = owner_stepped_edit();
    key(&mut edit, Key::ArrowUp);
    edit.layout(Size::new(200.0, 32.0));
    assert_eq!(edit.text(), "21");
    assert_eq!(edit.text_field().expect("field").selection(), "21");
    type_text(&mut edit, "5");
    assert_eq!(edit.text(), "5", "the digit replaces the stepped value");
}

/// The owner's step took the value to 21, so typing 20 back and pressing Enter commits 20: the box
/// does not mistake the text it was focused on for nothing changed.
#[test]
fn rust_only_typing_the_focus_value_back_after_an_owner_step_commits_it() {
    let (mut edit, commits) = record_commits(owner_stepped_edit());
    key(&mut edit, Key::ArrowUp);
    edit.layout(Size::new(200.0, 32.0));
    type_text(&mut edit, "20");
    key(&mut edit, Key::Enter);
    let values: Vec<f64> = commits.borrow().iter().map(|c| c.value).collect();
    assert_eq!(values, vec![20.0]);
}

/// Escape after typing shows the box's old value again and commits nothing, then or when the box
/// loses focus. The key passes on, so a dialog holding the box still cancels.
#[test]
fn rust_only_escape_after_typing_shows_the_old_value_and_commits_nothing() {
    let (mut edit, commits) = record_commits(decimal_edit(2.0));
    type_text(&mut edit, "5");
    assert_ne!(edit.text(), "2");
    let result = edit.children_mut()[0].on_event(&Event::KeyDown {
        key: Key::Escape,
        modifiers: Modifiers::default(),
    });
    assert!(!result.is_consumed());
    assert_eq!(edit.text(), "2");
    assert_eq!(edit.value(), 2.0);
    send(&mut edit, &Event::FocusLost);
    assert!(commits.borrow().is_empty(), "got {:?}", commits.borrow());
}

/// A step commits its value, so Escape after typing over the stepped value goes back to it, and
/// the next step goes on from it.
#[test]
fn rust_only_escape_after_a_step_goes_back_to_the_stepped_value() {
    let (mut edit, commits) = record_commits(decimal_edit(2.0));
    key(&mut edit, Key::ArrowUp);
    type_text(&mut edit, "9");
    assert_eq!(edit.text(), "9");
    key(&mut edit, Key::Escape);
    assert_eq!(edit.text(), "3");
    key(&mut edit, Key::ArrowUp);
    send(&mut edit, &Event::FocusLost);
    let values: Vec<f64> = commits.borrow().iter().map(|c| c.value).collect();
    assert_eq!(values, vec![3.0, 4.0]);
}
