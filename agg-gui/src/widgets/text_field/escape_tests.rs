//! Escape in a [`TextField`] cancels typing (`keys.rs`'s Escape arm): text
//! that differs from the commit baseline goes back to it, and nothing is
//! committed then or on the later focus loss. The key flows on as it did
//! before the revert existed (a selection is collapsed and the key taken,
//! else it passes to the parent), so one Escape still cancels a dialog
//! (`tests/modal_sheet_keys.rs`). Events go through the production
//! `Widget::on_event` path.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use super::*;
use crate::event::{Event, Key, Modifiers};
use crate::widget::Widget;

const FONT_BYTES: &[u8] = include_bytes!("../../../../demo/assets/CascadiaCode.ttf");

type Log = Rc<RefCell<Vec<String>>>;

/// A focused field holding `text`, with its edit-complete and change
/// callbacks recorded.
fn recorded(text: &str) -> (TextField, Log, Log) {
    let commits: Log = Rc::new(RefCell::new(Vec::new()));
    let changes: Log = Rc::new(RefCell::new(Vec::new()));
    let commit_sink = Rc::clone(&commits);
    let change_sink = Rc::clone(&changes);
    let mut field = TextField::new(Arc::new(Font::from_slice(FONT_BYTES).expect("font")))
        .with_text(text)
        .on_edit_complete(move |t| commit_sink.borrow_mut().push(t.to_string()))
        .on_change(move |t| change_sink.borrow_mut().push(t.to_string()));
    field.layout(Size::new(400.0, 32.0));
    field.on_event(&Event::FocusGained);
    (field, commits, changes)
}

fn key(field: &mut TextField, key: Key) -> EventResult {
    field.on_event(&Event::KeyDown {
        key,
        modifiers: Modifiers::default(),
    })
}

fn type_text(field: &mut TextField, text: &str) {
    for c in text.chars() {
        key(field, Key::Char(c));
    }
}

#[test]
fn rust_only_escape_after_typing_puts_back_the_old_text_and_commits_nothing() {
    let (mut field, commits, changes) = recorded("20");
    field.set_cursor_position(2);
    type_text(&mut field, "5");
    assert_eq!(field.text(), "205");

    assert!(
        !key(&mut field, Key::Escape).is_consumed(),
        "the Escape passes on, so a dialog around the field still cancels"
    );
    assert_eq!(field.text(), "20");
    assert_eq!(
        field.cursor_pos(),
        2,
        "caret at the end of the restored text"
    );
    assert_eq!(field.selection(), "");
    assert_eq!(
        changes.borrow().last().map(String::as_str),
        Some("20"),
        "on_change hears the text go back"
    );
    assert!(commits.borrow().is_empty(), "got {:?}", commits.borrow());

    field.on_event(&Event::FocusLost);
    assert!(commits.borrow().is_empty(), "got {:?}", commits.borrow());
}

#[test]
fn rust_only_escape_with_nothing_typed_and_no_selection_passes_the_key_on() {
    let (mut field, commits, changes) = recorded("20");
    assert!(!key(&mut field, Key::Escape).is_consumed());
    assert_eq!(field.text(), "20");
    assert!(changes.borrow().is_empty());
    field.on_event(&Event::FocusLost);
    assert!(commits.borrow().is_empty());
}

#[test]
fn rust_only_escape_with_a_selection_and_nothing_typed_collapses_it() {
    let (mut field, _commits, changes) = recorded("hello");
    field.select_all();
    assert_eq!(field.selection(), "hello");
    assert!(key(&mut field, Key::Escape).is_consumed());
    assert_eq!(field.selection(), "");
    assert_eq!(field.text(), "hello");
    assert!(changes.borrow().is_empty());
    // the next Escape reaches the app
    assert!(!key(&mut field, Key::Escape).is_consumed());
}

#[test]
fn rust_only_escape_after_enter_goes_back_to_the_committed_text() {
    let (mut field, commits, _changes) = recorded("1");
    field.set_cursor_position(1);
    type_text(&mut field, "2");
    assert!(key(&mut field, Key::Enter).is_consumed());
    assert_eq!(*commits.borrow(), vec!["12".to_string()]);

    type_text(&mut field, "3");
    assert_eq!(field.text(), "123");
    key(&mut field, Key::Escape);
    assert_eq!(field.text(), "12");
    field.on_event(&Event::FocusLost);
    assert_eq!(*commits.borrow(), vec!["12".to_string()]);
}

/// The revert is one edit in the field's own history: Ctrl+Z brings the
/// cancelled typing back, and leaving the field then commits it.
#[test]
fn rust_only_undo_after_escape_brings_the_typing_back() {
    let _windows =
        crate::platform::override_platform_for_thread(crate::platform::Platform::Windows);
    let (mut field, commits, _changes) = recorded("20");
    field.set_cursor_position(2);
    type_text(&mut field, "5");
    key(&mut field, Key::Escape);
    assert_eq!(field.text(), "20");
    field.on_event(&Event::KeyDown {
        key: Key::Char('z'),
        modifiers: Modifiers {
            ctrl: true,
            ..Modifiers::default()
        },
    });
    assert_eq!(field.text(), "205");
    field.on_event(&Event::FocusLost);
    assert_eq!(*commits.borrow(), vec!["205".to_string()]);
}

/// A field that selects everything on taking focus gets the caret at the end
/// of the restored text too, nothing selected: a second Escape then has
/// nothing to collapse and goes on to the host, as on a field never typed in.
#[test]
fn rust_only_escape_in_a_select_all_on_focus_field_puts_the_caret_at_the_end() {
    let mut field = TextField::new(Arc::new(Font::from_slice(FONT_BYTES).expect("font")))
        .with_text("20")
        .with_select_all_on_focus(true);
    field.layout(Size::new(400.0, 32.0));
    field.on_event(&Event::FocusGained);
    type_text(&mut field, "7");
    assert_eq!(field.text(), "7");
    assert!(!key(&mut field, Key::Escape).is_consumed());
    assert_eq!(field.text(), "20");
    assert_eq!(field.selection(), "");
    assert_eq!(field.cursor_pos(), 2);
    assert!(!key(&mut field, Key::Escape).is_consumed());
}

/// Typing, then selecting: Escape puts the text back and takes the key, as
/// collapsing that selection did.
#[test]
fn rust_only_escape_after_typing_with_a_selection_still_takes_the_key() {
    let (mut field, commits, _changes) = recorded("abc");
    field.set_cursor_position(3);
    type_text(&mut field, "d");
    field.select_all();
    assert!(key(&mut field, Key::Escape).is_consumed());
    assert_eq!(field.text(), "abc");
    field.on_event(&Event::FocusLost);
    assert!(commits.borrow().is_empty(), "got {:?}", commits.borrow());
}
