//! Cutting and pasting whole lines with nothing selected (`line_clipboard.rs`),
//! the rest of VS Code's empty-selection clipboard that
//! [`TextArea::with_line_clipboard_when_empty`] turns on: Cut takes the
//! caret's line out, and a line copied or cut that way pastes as a line of its
//! own above the caret's line. The production widget is driven through the
//! Ctrl+X / Ctrl+V / Ctrl+Z chords and the right-click menu on a simulated
//! clipboard; `line_clipboard_tests.rs` covers Copy.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use super::*;
use crate::event::{Event, MouseButton};
use crate::widget::Widget;
use crate::widgets::text_context_menu::TextMenuAction;

const FONT_BYTES: &[u8] = include_bytes!("../../../../demo/assets/CascadiaCode.ttf");

const TEXT: &str = "one\ntwo\nthree";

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

/// An area holding `text` with the line clipboard on, the caret at `at`.
fn line_area(text: &str, at: usize) -> TextArea {
    let mut ta = laid_out(|ta| ta.with_text(text).with_line_clipboard_when_empty(true));
    ta.move_cursor_to(at, false);
    ta
}

fn chord(ta: &mut TextArea, c: char) -> EventResult {
    ta.on_event(&Event::KeyDown {
        key: Key::Char(c),
        modifiers: Modifiers {
            ctrl: true,
            ..Modifiers::default()
        },
    })
}

fn clipboard() -> Option<String> {
    crate::clipboard::get_text()
}

fn right_click_first_line(ta: &mut TextArea) {
    ta.on_event(&Event::MouseDown {
        pos: Point::new(20.0, 85.0),
        button: MouseButton::Right,
        modifiers: Modifiers::default(),
    });
    assert!(ta.context_menu.is_open());
}

// ─── Cut ─────────────────────────────────────────────────────────────────────

#[test]
fn cut_takes_the_middle_line_and_the_caret_keeps_its_column_on_the_next() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_area(TEXT, 5); // "t|wo"
    assert!(chord(&mut ta, 'x').is_consumed());
    assert_eq!(clipboard().as_deref(), Some("two\n"));
    assert!(crate::clipboard::is_line_copy("two\n"));
    assert_eq!(ta.text(), "one\nthree");
    assert_eq!(ta.cursor(), 5, "\"t|hree\": the same column, one line on");
    assert_eq!(ta.selection(), None);
}

#[test]
fn cut_clamps_the_column_to_a_shorter_next_line() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_area("one\nlonger\nab\n", 10); // "longer|"
    chord(&mut ta, 'x');
    assert_eq!(ta.text(), "one\nab\n");
    assert_eq!(ta.cursor(), 6, "\"ab|\": clamped to the line's end");
}

#[test]
fn cutting_the_last_line_removes_the_newline_before_it() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_area(TEXT, 10); // "th|ree"
    chord(&mut ta, 'x');
    assert_eq!(clipboard().as_deref(), Some("three\n"));
    assert_eq!(ta.text(), "one\ntwo", "no empty line is left behind");
    assert_eq!(ta.cursor(), 6, "\"tw|o\": the line above, same column");
}

#[test]
fn cutting_the_last_line_after_a_final_newline_keeps_the_rest() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_area("one\ntwo\n", 5);
    chord(&mut ta, 'x');
    assert_eq!(clipboard().as_deref(), Some("two\n"));
    assert_eq!(ta.text(), "one\n");
    assert_eq!(ta.cursor(), 4, "the empty last line takes its place");
}

#[test]
fn cutting_the_only_line_empties_the_text() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_area("only", 2);
    chord(&mut ta, 'x');
    assert_eq!(clipboard().as_deref(), Some("only\n"));
    assert_eq!(ta.text(), "");
    assert_eq!(ta.cursor(), 0);
}

#[test]
fn cut_keeps_crlf_line_endings_and_takes_the_one_before_a_last_line() {
    let _clip = crate::clipboard::simulate();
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
    chord(&mut ta, 'x');
    assert_eq!(clipboard().as_deref(), Some("two\r\n"));
    assert_eq!(state.borrow().text, "one\r\nthree");
    assert_eq!(state.borrow().cursor, 6, "\"t|hree\"");
    chord(&mut ta, 'x');
    assert_eq!(clipboard().as_deref(), Some("three\n"));
    assert_eq!(
        state.borrow().text,
        "one",
        "the \"\\r\\n\" before it goes too"
    );
    assert_eq!(state.borrow().cursor, 1);
}

#[test]
fn a_line_cut_is_one_undo_step() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_area(TEXT, 5);
    chord(&mut ta, 'x');
    chord(&mut ta, 'z');
    assert_eq!(ta.text(), TEXT);
    assert_eq!(ta.cursor(), 5, "undo puts the caret back on the line");
    chord(&mut ta, 'z');
    assert_eq!(ta.text(), TEXT, "there was only the one step");
}

#[test]
fn a_read_only_area_refuses_the_line_cut() {
    let _clip = crate::clipboard::simulate();
    let mut ta = laid_out(|ta| {
        ta.with_text(TEXT)
            .with_read_only(true)
            .with_line_clipboard_when_empty(true)
    });
    ta.move_cursor_to(5, false);
    crate::clipboard::set_text("SENTINEL");
    chord(&mut ta, 'x');
    assert_eq!(clipboard().as_deref(), Some("SENTINEL"));
    assert_eq!(ta.text(), TEXT);
    right_click_first_line(&mut ta);
    assert_eq!(
        ta.context_menu.action_enabled(TextMenuAction::Cut),
        Some(false)
    );
}

#[test]
fn with_the_setting_off_cut_without_a_selection_does_nothing() {
    let _clip = crate::clipboard::simulate();
    let mut ta = laid_out(|ta| ta.with_text(TEXT));
    ta.move_cursor_to(5, false);
    crate::clipboard::set_text("SENTINEL");
    chord(&mut ta, 'x');
    assert_eq!(clipboard().as_deref(), Some("SENTINEL"));
    assert_eq!(ta.text(), TEXT);
    right_click_first_line(&mut ta);
    assert_eq!(
        ta.context_menu.action_enabled(TextMenuAction::Cut),
        Some(false)
    );
}

#[test]
fn the_menus_cut_takes_the_caret_line() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_area(TEXT, 0);
    right_click_first_line(&mut ta);
    assert_eq!(
        ta.context_menu.action_enabled(TextMenuAction::Cut),
        Some(true)
    );
    ta.apply_text_menu_action(TextMenuAction::Cut);
    assert_eq!(clipboard().as_deref(), Some("one\n"));
    assert_eq!(ta.text(), "two\nthree");
}

#[test]
fn a_selection_is_cut_as_before() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_area(TEXT, 4);
    ta.move_cursor_to(6, true);
    chord(&mut ta, 'x');
    assert_eq!(clipboard().as_deref(), Some("tw"));
    assert!(!crate::clipboard::is_line_copy("tw"));
    assert_eq!(ta.text(), "one\no\nthree");
}

// ─── Paste ───────────────────────────────────────────────────────────────────

#[test]
fn a_copied_line_pastes_above_the_caret_line_and_the_caret_stays_in_its_line() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_area(TEXT, 1); // "o|ne"
    chord(&mut ta, 'c');
    ta.move_cursor_to(10, false); // "th|ree"
    chord(&mut ta, 'v');
    assert_eq!(ta.text(), "one\ntwo\none\nthree");
    assert_eq!(ta.cursor(), 14, "still \"th|ree\", one line lower");
    assert_eq!(ta.selection(), None);
}

#[test]
fn repeated_line_pastes_stack_above() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_area(TEXT, 1);
    chord(&mut ta, 'c');
    ta.move_cursor_to(10, false);
    chord(&mut ta, 'v');
    chord(&mut ta, 'v');
    assert_eq!(ta.text(), "one\ntwo\none\none\nthree");
    assert_eq!(ta.cursor(), 18);
}

#[test]
fn a_cut_line_pastes_back_above_the_line_that_took_its_place() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_area(TEXT, 5);
    chord(&mut ta, 'x');
    chord(&mut ta, 'v');
    assert_eq!(ta.text(), TEXT, "the cut line is back where it was");
    assert_eq!(ta.cursor(), 9, "\"t|hree\"");
}

#[test]
fn the_last_line_copied_pastes_as_a_whole_line() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_area(TEXT, TEXT.len());
    chord(&mut ta, 'c');
    ta.move_cursor_to(0, false);
    chord(&mut ta, 'v');
    assert_eq!(ta.text(), "three\none\ntwo\nthree");
    assert_eq!(ta.cursor(), 6);
}

#[test]
fn a_line_paste_is_one_undo_step() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_area(TEXT, 1);
    chord(&mut ta, 'c');
    ta.move_cursor_to(5, false);
    chord(&mut ta, 'v');
    chord(&mut ta, 'z');
    assert_eq!(ta.text(), TEXT);
}

#[test]
fn a_line_paste_over_a_selection_replaces_the_selection() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_area(TEXT, 1);
    chord(&mut ta, 'c');
    ta.move_cursor_to(4, false);
    ta.move_cursor_to(7, true); // "two"
    chord(&mut ta, 'v');
    assert_eq!(ta.text(), "one\none\n\nthree");
    assert_eq!(ta.cursor(), 8);
}

#[test]
fn a_selection_copy_after_a_line_copy_pastes_at_the_caret() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_area(TEXT, 1);
    chord(&mut ta, 'c');
    ta.move_cursor_to(4, false);
    ta.move_cursor_to(6, true); // "tw"
    chord(&mut ta, 'c');
    ta.move_cursor_to(1, false);
    chord(&mut ta, 'v');
    assert_eq!(ta.text(), "otwne\ntwo\nthree");
}

#[test]
fn the_same_text_copied_from_elsewhere_pastes_at_the_caret() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_area(TEXT, 1);
    chord(&mut ta, 'c');
    // Another copy of the very same text: no longer this area's line copy.
    crate::clipboard::set_text("one\n");
    ta.move_cursor_to(5, false);
    chord(&mut ta, 'v');
    assert_eq!(ta.text(), "one\ntone\nwo\nthree");
}

#[test]
fn other_text_on_the_clipboard_pastes_at_the_caret() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_area(TEXT, 1);
    chord(&mut ta, 'c');
    crate::clipboard::set_text("X\n");
    ta.move_cursor_to(5, false);
    chord(&mut ta, 'v');
    assert_eq!(ta.text(), "one\ntX\nwo\nthree");
}

#[test]
fn with_the_setting_off_a_line_copy_pastes_at_the_caret() {
    let _clip = crate::clipboard::simulate();
    let mut copier = line_area(TEXT, 1);
    chord(&mut copier, 'c');
    let mut plain = laid_out(|ta| ta.with_text(TEXT));
    plain.move_cursor_to(5, false);
    chord(&mut plain, 'v');
    assert_eq!(plain.text(), "one\ntone\nwo\nthree");
}

#[test]
fn a_read_only_area_refuses_the_line_paste() {
    let _clip = crate::clipboard::simulate();
    let mut copier = line_area(TEXT, 1);
    chord(&mut copier, 'c');
    let mut ta = laid_out(|ta| {
        ta.with_text(TEXT)
            .with_read_only(true)
            .with_line_clipboard_when_empty(true)
    });
    ta.move_cursor_to(5, false);
    chord(&mut ta, 'v');
    assert_eq!(ta.text(), TEXT);
}

#[test]
fn the_menus_paste_pastes_a_line_above() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_area(TEXT, 5);
    chord(&mut ta, 'c');
    right_click_first_line(&mut ta);
    ta.apply_text_menu_action(TextMenuAction::Paste);
    assert_eq!(ta.text(), "two\none\ntwo\nthree");
}

// ─── With an input method composing ──────────────────────────────────────────

/// Start an input method composition of `preedit` at the caret, its caret at
/// its end: the preedit shows in the buffer, uncommitted.
fn compose(ta: &mut TextArea, preedit: &str) {
    ta.on_event(&Event::ImePreedit {
        text: preedit.into(),
        cursor: Some((preedit.len(), preedit.len())),
    });
    assert!(ta.preedit().is_some());
}

#[test]
fn a_line_cut_while_composing_at_the_end_cuts_only_committed_text() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_area("ab", 2);
    compose(&mut ta, "かな");
    assert_eq!(ta.text(), "abかな");
    chord(&mut ta, 'x');
    assert_eq!(
        clipboard().as_deref(),
        Some("ab\n"),
        "no preedit in the cut"
    );
    assert_eq!(ta.text(), "");
    assert_eq!(ta.cursor(), 0);
    assert!(ta.preedit().is_none(), "the composition is cancelled");
    chord(&mut ta, 'z');
    assert_eq!(ta.text(), "ab");
    assert_eq!(ta.cursor(), 2, "undo puts the caret back where it was");
}

#[test]
fn a_line_cut_while_composing_mid_text_cuts_the_committed_line() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_area(TEXT, 5); // "t|wo"
    compose(&mut ta, "かな");
    assert_eq!(ta.text(), "one\ntかなwo\nthree");
    chord(&mut ta, 'x');
    assert_eq!(clipboard().as_deref(), Some("two\n"));
    assert_eq!(ta.text(), "one\nthree");
    assert_eq!(ta.cursor(), 5, "\"t|hree\": the same column, one line on");
    chord(&mut ta, 'z');
    assert_eq!(ta.text(), TEXT);
    assert_eq!(ta.cursor(), 5);
}

#[test]
fn a_line_cut_while_composing_over_a_selection_cuts_the_selection() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_area(TEXT, 4);
    ta.move_cursor_to(7, true); // "two"
    compose(&mut ta, "かな");
    chord(&mut ta, 'x');
    assert_eq!(
        clipboard().as_deref(),
        Some("two"),
        "the selection the composition displaced is back and is what Cut takes"
    );
    assert_eq!(ta.text(), "one\n\nthree");
}

#[test]
fn a_line_copy_while_composing_leaves_out_the_preedit() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_area("one\nab", 6);
    compose(&mut ta, "かな");
    chord(&mut ta, 'c');
    assert_eq!(clipboard().as_deref(), Some("ab\n"));
    assert_eq!(
        ta.text(),
        "one\nabかな",
        "Copy leaves the composition alone"
    );
    assert!(ta.preedit().is_some());
}

#[test]
fn a_line_paste_while_composing_at_the_end_goes_above_the_committed_line() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_area(TEXT, 1);
    chord(&mut ta, 'c'); // "one\n"
    ta.move_cursor_to(TEXT.len(), false); // "three|"
    compose(&mut ta, "かな");
    chord(&mut ta, 'v');
    assert_eq!(ta.text(), "one\ntwo\none\nthree");
    assert_eq!(ta.cursor(), 17, "still \"three|\", one line lower");
    assert!(ta.preedit().is_none(), "the composition is cancelled");
    chord(&mut ta, 'z');
    assert_eq!(ta.text(), TEXT);
    assert_eq!(ta.cursor(), TEXT.len());
}

#[test]
fn a_line_paste_while_composing_mid_text_keeps_the_caret_in_its_line() {
    let _clip = crate::clipboard::simulate();
    let mut ta = line_area(TEXT, 1);
    chord(&mut ta, 'c'); // "one\n"
    ta.move_cursor_to(5, false); // "t|wo"
    compose(&mut ta, "かな");
    chord(&mut ta, 'v');
    assert_eq!(ta.text(), "one\none\ntwo\nthree");
    assert_eq!(ta.cursor(), 9, "still \"t|wo\", one line lower");
    chord(&mut ta, 'z');
    assert_eq!(ta.text(), TEXT);
    assert_eq!(ta.cursor(), 5);
}
