//! Copying the caret's line when nothing is selected (`line_clipboard.rs`), the
//! code-editor behaviour [`TextArea::with_line_clipboard_when_empty`] turns on.
//! These tests drive the production widget through the Ctrl+C chord and the
//! right-click menu's Copy item, both of which reach `clipboard_copy` in
//! `context_menu.rs`, on a simulated clipboard. Cutting and pasting whole
//! lines are tested in `line_cut_paste_tests.rs`.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use super::*;
use crate::event::{Event, MouseButton};
use crate::widget::Widget;
use crate::widgets::text_context_menu::TextMenuAction;

const FONT_BYTES: &[u8] = include_bytes!("../../../../demo/assets/CascadiaCode.ttf");

fn font() -> Arc<Font> {
    Arc::new(Font::from_slice(FONT_BYTES).expect("font"))
}

/// A focused, laid-out area, built by `build` from a fresh `TextArea`.
fn laid_out(build: impl FnOnce(TextArea) -> TextArea) -> TextArea {
    crate::widget::set_current_viewport(Size::new(800.0, 600.0));
    let mut ta = build(TextArea::new(font()));
    ta.set_bounds(Rect::new(0.0, 0.0, 200.0, 100.0));
    ta.layout(Size::new(200.0, 100.0));
    ta.on_event(&Event::FocusGained);
    ta
}

/// An area holding `text` that copies the caret's line when nothing is
/// selected.
fn line_copier(text: &str) -> TextArea {
    laid_out(|ta| ta.with_text(text).with_line_clipboard_when_empty(true))
}

fn ctrl() -> Modifiers {
    Modifiers {
        ctrl: true,
        ..Modifiers::default()
    }
}

fn copy_chord(ta: &mut TextArea) -> EventResult {
    ta.on_event(&Event::KeyDown {
        key: Key::Char('c'),
        modifiers: ctrl(),
    })
}

fn clipboard() -> Option<String> {
    crate::clipboard::get_text()
}

#[test]
fn the_setting_is_off_by_default() {
    let ta = laid_out(|ta| ta.with_text("abc"));
    assert!(!ta.line_clipboard_when_empty());
    assert!(line_copier("abc").line_clipboard_when_empty());
}

#[test]
fn copy_with_nothing_selected_copies_the_middle_line_and_its_newline() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_copier("one\ntwo\nthree");
    ta.move_cursor_to(5, false); // "t|wo"
    crate::clipboard::set_text("SENTINEL");
    assert!(copy_chord(&mut ta).is_consumed());
    assert_eq!(clipboard().as_deref(), Some("two\n"));
    assert_eq!(ta.cursor(), 5, "the caret stays where it was");
    assert_eq!(ta.selection(), None, "nothing becomes selected");
    assert_eq!(ta.text(), "one\ntwo\nthree");
}

#[test]
fn the_last_line_without_a_newline_gets_one_added() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_copier("one\ntwo\nthree");
    ta.set_cursor_to_end();
    copy_chord(&mut ta);
    assert_eq!(clipboard().as_deref(), Some("three\n"));
    assert_eq!(ta.text(), "one\ntwo\nthree");
}

#[test]
fn a_caret_at_a_line_start_copies_that_line_not_the_one_before() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_copier("one\ntwo\nthree");
    ta.move_cursor_to(4, false); // "|two"
    copy_chord(&mut ta);
    assert_eq!(clipboard().as_deref(), Some("two\n"));
    ta.move_cursor_to(3, false); // "one|"
    copy_chord(&mut ta);
    assert_eq!(clipboard().as_deref(), Some("one\n"));
}

#[test]
fn an_empty_line_copies_its_newline() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_copier("one\n\nthree");
    ta.move_cursor_to(4, false);
    copy_chord(&mut ta);
    assert_eq!(clipboard().as_deref(), Some("\n"));
}

#[test]
fn a_crlf_line_keeps_its_crlf_ending() {
    let _clip = crate::clipboard::simulate();
    // `with_text` normalises line endings; a bound edit state holds the text
    // as its owner wrote it.
    let state = Rc::new(RefCell::new(TextEditState {
        text: "one\r\ntwo\r\nthree".to_string(),
        cursor: 6, // "t|wo"
        anchor: 6,
        epoch: 0,
    }));
    let mut ta = laid_out(|ta| {
        ta.with_edit_state(Rc::clone(&state))
            .with_line_clipboard_when_empty(true)
    });
    copy_chord(&mut ta);
    assert_eq!(clipboard().as_deref(), Some("two\r\n"));
    assert_eq!(state.borrow().text, "one\r\ntwo\r\nthree");
}

#[test]
fn with_the_setting_off_an_empty_selection_copies_nothing() {
    let _clip = crate::clipboard::simulate();
    let mut ta = laid_out(|ta| ta.with_text("one\ntwo"));
    ta.move_cursor_to(5, false);
    crate::clipboard::set_text("SENTINEL");
    copy_chord(&mut ta);
    assert_eq!(clipboard().as_deref(), Some("SENTINEL"));
}

#[test]
fn a_selection_is_copied_as_before() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_copier("one\ntwo\nthree");
    ta.move_cursor_to(4, false);
    ta.move_cursor_to(6, true); // "tw"
    copy_chord(&mut ta);
    assert_eq!(clipboard().as_deref(), Some("tw"));
    assert_eq!(ta.selection(), Some((4, 6)));
}

#[test]
fn a_read_only_area_copies_the_line_too() {
    let _clip = crate::clipboard::simulate();
    let mut ta = laid_out(|ta| {
        ta.with_text("one\ntwo")
            .with_read_only(true)
            .with_line_clipboard_when_empty(true)
    });
    ta.move_cursor_to(1, false);
    assert!(copy_chord(&mut ta).is_consumed());
    assert_eq!(clipboard().as_deref(), Some("one\n"));
    assert_eq!(ta.text(), "one\ntwo");
}

#[test]
fn a_line_copy_is_marked_and_a_selection_copy_is_not() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_copier("one\ntwo");
    ta.move_cursor_to(1, false);
    copy_chord(&mut ta);
    assert!(crate::clipboard::is_line_copy("one\n"));
    ta.move_cursor_to(4, false);
    ta.move_cursor_to(7, true);
    copy_chord(&mut ta);
    assert_eq!(clipboard().as_deref(), Some("two"));
    assert!(!crate::clipboard::is_line_copy("one\n"));
    assert!(!crate::clipboard::is_line_copy("two"));
}

#[test]
fn the_context_menu_enables_copy_without_a_selection_and_copies_the_line() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_copier("one\ntwo");
    // A right-click away from any selection puts the caret on the first line.
    ta.on_event(&Event::MouseDown {
        pos: Point::new(20.0, 85.0),
        button: MouseButton::Right,
        modifiers: Modifiers::default(),
    });
    assert!(ta.context_menu.is_open());
    assert_eq!(ta.selection(), None);
    let menu = &ta.context_menu;
    assert_eq!(menu.action_enabled(TextMenuAction::Copy), Some(true));
    assert_eq!(
        menu.action_enabled(TextMenuAction::Cut),
        Some(true),
        "Cut takes the line too"
    );
    ta.apply_text_menu_action(TextMenuAction::Copy);
    assert_eq!(clipboard().as_deref(), Some("one\n"));
}

#[test]
fn with_the_setting_off_the_menu_keeps_copy_disabled_without_a_selection() {
    let mut ta = laid_out(|ta| ta.with_text("one\ntwo"));
    ta.on_event(&Event::MouseDown {
        pos: Point::new(20.0, 85.0),
        button: MouseButton::Right,
        modifiers: Modifiers::default(),
    });
    assert_eq!(
        ta.context_menu.action_enabled(TextMenuAction::Copy),
        Some(false)
    );
}
