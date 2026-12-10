//! A read-only [`TextArea`] (`read_only.rs`) shows text the user may read,
//! select, copy and scroll but not change. These tests drive the production
//! widget through real events and its edit funnels: every path that edits
//! (keys, clipboard chords, undo, input methods, the key intercept, the
//! right-click menu, the touch toolbar, the on-screen keyboard's word
//! replacement) leaves the text alone, and focus, the caret, selection, copy,
//! Select All, caret navigation, the wheel and the scroll bar keep working.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use super::*;
use crate::event::{Event, MouseButton};
use crate::widget::Widget;
use crate::widgets::text_context_menu::TextMenuAction;
use crate::widgets::touch_selection::TouchSelectable;

const FONT_BYTES: &[u8] = include_bytes!("../../../../demo/assets/CascadiaCode.ttf");

fn font() -> Arc<Font> {
    Arc::new(Font::from_slice(FONT_BYTES).expect("font"))
}

/// A focused, laid-out read-only area holding `text`.
fn read_only(text: &str) -> TextArea {
    crate::widget::set_current_viewport(Size::new(800.0, 600.0));
    let mut ta = TextArea::new(font()).with_text(text).with_read_only(true);
    ta.set_bounds(Rect::new(0.0, 0.0, 200.0, 100.0));
    ta.layout(Size::new(200.0, 100.0));
    ta.on_event(&Event::FocusGained);
    ta
}

fn press(ta: &mut TextArea, key: Key, modifiers: Modifiers) -> EventResult {
    ta.on_event(&Event::KeyDown { key, modifiers })
}

fn plain() -> Modifiers {
    Modifiers::default()
}

fn ctrl() -> Modifiers {
    Modifiers {
        ctrl: true,
        ..Modifiers::default()
    }
}

fn shift() -> Modifiers {
    Modifiers {
        shift: true,
        ..Modifiers::default()
    }
}

#[test]
fn a_read_only_area_is_focusable_but_asks_for_no_keyboard() {
    let ta = read_only("abc");
    assert!(ta.is_read_only());
    assert!(ta.is_enabled());
    assert!(ta.is_focusable());
    assert!(ta.focused, "a read-only area takes focus");
    assert!(!ta.accepts_text_input(), "no on-screen keyboard");
    assert!(!ta.text_input_hints().autocorrect, "no autocorrect");
}

#[test]
fn typing_enter_and_deleting_keys_leave_the_text_alone() {
    let mut ta = read_only("abc def");
    ta.move_cursor_to(3, false);
    for (key, mods) in [
        (Key::Char('x'), plain()),
        (Key::Enter, plain()),
        (Key::Backspace, plain()),
        (Key::Delete, plain()),
        (Key::Backspace, ctrl()),
        (Key::Delete, ctrl()),
    ] {
        assert_eq!(
            press(&mut ta, key.clone(), mods),
            EventResult::Ignored,
            "{key:?} must not be taken as an edit"
        );
    }
    let mac_command = Modifiers {
        meta: true,
        ..Modifiers::default()
    };
    press(&mut ta, Key::Backspace, mac_command);
    assert_eq!(ta.text(), "abc def");
}

#[test]
fn tab_moves_focus_instead_of_indenting() {
    let mut ta = read_only("one\ntwo");
    ta.select_all_text();
    assert_eq!(press(&mut ta, Key::Tab, plain()), EventResult::Ignored);
    assert_eq!(press(&mut ta, Key::Tab, shift()), EventResult::Ignored);
    ta.move_cursor_to(0, false);
    assert_eq!(press(&mut ta, Key::Tab, plain()), EventResult::Ignored);
    assert_eq!(ta.text(), "one\ntwo");
}

#[test]
fn cut_and_paste_chords_change_nothing() {
    let _clip = crate::clipboard::simulate();
    let mut ta = read_only("hello world");
    ta.select_all_text();
    crate::clipboard::set_text("PASTED");
    assert!(press(&mut ta, Key::Char('x'), ctrl()).is_consumed());
    assert_eq!(ta.text(), "hello world");
    assert_eq!(
        crate::clipboard::get_text().as_deref(),
        Some("PASTED"),
        "a refused cut copies nothing either"
    );
    assert!(press(&mut ta, Key::Char('v'), ctrl()).is_consumed());
    assert_eq!(ta.text(), "hello world");
}

#[test]
fn select_all_and_copy_reach_the_clipboard() {
    let _clip = crate::clipboard::simulate();
    let mut ta = read_only("hello world");
    assert!(press(&mut ta, Key::Char('a'), ctrl()).is_consumed());
    assert_eq!(ta.selected_text(), "hello world");
    assert!(press(&mut ta, Key::Char('c'), ctrl()).is_consumed());
    assert_eq!(crate::clipboard::get_text().as_deref(), Some("hello world"));
}

#[test]
fn undo_and_redo_are_refused() {
    let mut ta = read_only("");
    ta.set_read_only(false);
    press(&mut ta, Key::Char('a'), plain());
    assert_eq!(ta.text(), "a");
    ta.set_read_only(true);
    assert!(!ta.can_undo(), "nothing can be undone in a read-only area");
    assert!(press(&mut ta, Key::Char('z'), ctrl()).is_consumed());
    ta.undo();
    assert_eq!(ta.text(), "a");
    ta.set_read_only(false);
    ta.undo();
    assert_eq!(ta.text(), "");
    ta.set_read_only(true);
    assert!(!ta.can_redo());
    assert!(press(&mut ta, Key::Char('y'), ctrl()).is_consumed());
    ta.redo();
    assert_eq!(ta.text(), "");
}

#[test]
fn caret_navigation_and_shift_selection_still_work() {
    let mut ta = read_only("abc def");
    ta.move_cursor_to(0, false);
    assert!(press(&mut ta, Key::ArrowRight, plain()).is_consumed());
    assert_eq!(ta.cursor(), 1);
    assert!(press(&mut ta, Key::End, shift()).is_consumed());
    assert_eq!(ta.selected_text(), "bc def");
    assert!(press(&mut ta, Key::Home, plain()).is_consumed());
    assert_eq!(ta.cursor(), 0);
    assert!(press(&mut ta, Key::ArrowRight, ctrl()).is_consumed());
    assert!(ta.cursor() > 0);
}

#[test]
fn a_click_places_the_caret_and_a_drag_selects() {
    let mut ta = read_only("abcdefgh");
    ta.move_cursor_to(8, false);
    let y = 85.0;
    ta.on_event(&Event::MouseDown {
        pos: Point::new(9.0, y),
        button: MouseButton::Left,
        modifiers: plain(),
    });
    assert_eq!(ta.cursor(), 0, "the click placed the caret");
    ta.on_event(&Event::MouseMove {
        pos: Point::new(190.0, y),
    });
    ta.on_event(&Event::MouseUp {
        pos: Point::new(190.0, y),
        button: MouseButton::Left,
        modifiers: plain(),
    });
    assert_eq!(ta.selected_text(), "abcdefgh");
}

#[test]
fn the_wheel_scrolls_a_long_read_only_text() {
    let text = (0..60).map(|i| format!("line {i}\n")).collect::<String>();
    let mut ta = read_only(&text);
    assert_eq!(ta.scroll_offset(), 0.0);
    let result = ta.on_event(&Event::MouseWheel {
        pos: Point::new(100.0, 50.0),
        delta_y: -3.0,
        delta_x: 0.0,
        modifiers: plain(),
    });
    assert!(result.is_consumed());
    assert!(ta.scroll_offset() > 0.0, "the wheel scrolled down");
}

#[test]
fn an_input_method_neither_commits_nor_composes() {
    let mut ta = read_only("abc");
    let committed = ta.on_event(&Event::TextInput { text: "x".into() });
    assert_eq!(committed, EventResult::Ignored);
    let composed = ta.on_event(&Event::ImePreedit {
        text: "ka".into(),
        cursor: Some((2, 2)),
    });
    assert_eq!(composed, EventResult::Ignored);
    assert!(ta.preedit().is_none());
    assert!(!ta.resume_text_input(0, "ka", false));
    assert_eq!(ta.text(), "abc");
}

/// A read-only area over a shared state holding "abc" whose key intercept
/// appends a second line on `q` (telling the state, or not, as `notes`) and
/// consumes it; returns the area and the intercept's call count.
fn area_with_editing_intercept(notes: bool) -> (TextArea, Rc<Cell<u32>>) {
    // The state holds "abc" when the area binds it, so "abc" is where undo
    // stops (a write after binding would be an undo step of its own).
    let state = Rc::new(RefCell::new(TextEditState::default()));
    {
        let mut st = state.borrow_mut();
        st.text = "abc".into();
        st.note_text_change();
    }
    let calls = Rc::new(Cell::new(0));
    let (s, c) = (Rc::clone(&state), Rc::clone(&calls));
    let mut ta = TextArea::new(font())
        .with_edit_state(Rc::clone(&state))
        .with_read_only(true)
        .with_key_intercept(move |key, _| {
            c.set(c.get() + 1);
            if *key == Key::Char('q') {
                let mut st = s.borrow_mut();
                st.text.push_str("!\nmore");
                if notes {
                    st.note_text_change();
                }
                return true;
            }
            false
        });
    ta.layout(Size::new(200.0, 100.0));
    ta.on_event(&Event::FocusGained);
    (ta, calls)
}

#[test]
fn an_edit_made_by_the_key_intercept_is_undone() {
    let (mut ta, calls) = area_with_editing_intercept(true);
    assert!(press(&mut ta, Key::Char('q'), plain()).is_consumed());
    assert_eq!(calls.get(), 1, "the intercept still hears keys");
    assert_eq!(ta.text(), "abc", "but its edit does not stand");
    ta.set_read_only(false);
    assert!(!ta.can_undo(), "the reverted edit left no undo step");
}

#[test]
fn an_intercept_edit_that_skips_note_text_change_is_undone_too() {
    let (mut ta, calls) = area_with_editing_intercept(false);
    let epoch = ta.edit_state().borrow().epoch;
    assert!(press(&mut ta, Key::Char('q'), plain()).is_consumed());
    assert_eq!(calls.get(), 1);
    assert_eq!(ta.text(), "abc", "the unannounced edit is put back");
    assert_ne!(
        ta.edit_state().borrow().epoch,
        epoch,
        "the restore is announced, so the wrap cache is rebuilt"
    );
    ta.layout(Size::new(200.0, 100.0));
    assert_eq!(ta.visual_line_count(), 1);
    ta.set_read_only(false);
    assert!(!ta.can_undo());
}

#[test]
fn the_edit_funnels_refuse_every_change() {
    let mut ta = read_only("one\n    two");
    ta.move_cursor_to(3, false);
    ta.insert_str("X");
    ta.delete(-1);
    ta.delete(1);
    ta.delete_word(-1);
    ta.delete_word(1);
    ta.delete_to_line_start();
    ta.select_all_text();
    ta.indent_selection();
    ta.outdent_selection();
    ta.delete(0);
    ta.move_cursor_to(3, false);
    assert!(!ta.replace_before_caret(3, "uno"));
    assert_eq!(ta.text(), "one\n    two");
}

#[test]
fn the_context_menu_offers_copy_and_select_all_only() {
    let _clip = crate::clipboard::simulate();
    let mut ta = read_only("hello world");
    ta.select_all_text();
    ta.on_event(&Event::MouseDown {
        pos: Point::new(20.0, 85.0),
        button: MouseButton::Right,
        modifiers: plain(),
    });
    let menu = &ta.context_menu;
    assert_eq!(menu.action_enabled(TextMenuAction::Cut), Some(false));
    assert_eq!(menu.action_enabled(TextMenuAction::Paste), Some(false));
    assert_eq!(menu.action_enabled(TextMenuAction::Copy), Some(true));
    assert_eq!(menu.action_enabled(TextMenuAction::SelectAll), Some(true));
    crate::clipboard::set_text("PASTED");
    ta.apply_text_menu_action(TextMenuAction::Paste);
    ta.apply_text_menu_action(TextMenuAction::Cut);
    assert_eq!(ta.text(), "hello world");
    ta.apply_text_menu_action(TextMenuAction::Copy);
    assert_eq!(crate::clipboard::get_text().as_deref(), Some("hello world"));
}

#[test]
fn the_touch_toolbar_has_no_cut_or_paste() {
    let _clip = crate::clipboard::simulate();
    let mut ta = read_only("hello world");
    assert!(!ta.ts_editable());
    ta.select_all_text();
    crate::clipboard::set_text("PASTED");
    ta.ts_apply(TextMenuAction::Cut);
    ta.ts_apply(TextMenuAction::Paste);
    assert_eq!(ta.text(), "hello world");
}

#[test]
fn turning_read_only_on_ends_a_composition_and_off_edits_again() {
    let mut ta = read_only("abc");
    ta.set_read_only(false);
    ta.move_cursor_to(3, false);
    ta.on_event(&Event::ImePreedit {
        text: "ka".into(),
        cursor: Some((2, 2)),
    });
    assert_eq!(ta.text(), "abcka");
    ta.set_read_only(true);
    assert!(ta.preedit().is_none());
    assert_eq!(ta.text(), "abc", "the composition is taken out");
    assert!(ta.focused, "read-only keeps focus");
    ta.set_read_only(false);
    assert!(ta.accepts_text_input());
    press(&mut ta, Key::Char('d'), plain());
    assert_eq!(ta.text(), "abcd");
}
