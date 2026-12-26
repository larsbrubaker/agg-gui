//! A caret or anchor that the owner of the shared text put inside a character
//! or past the end: every key, edit and reader takes it for the place before,
//! where the character starts, and none panics.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use super::*;
use crate::event::{Event, Key, Modifiers};
use crate::widget::Widget;

const FONT_BYTES: &[u8] = include_bytes!("../../../../demo/assets/CascadiaCode.ttf");

/// The bytes of the characters: a 0, é 1 to 3, b 3, the face 4 to 8, c 8, the
/// line break 9, d 10.
const TEXT: &str = "aéb🙂c\nd";

/// A focused area of [`TEXT`], changed by `with`, its owner having put the
/// anchor and caret as given.
fn area(anchor: usize, caret: usize, with: impl Fn(TextArea) -> TextArea) -> TextArea {
    let font = Arc::new(Font::from_slice(FONT_BYTES).expect("font"));
    let mut ta = with(TextArea::new(font).with_text(TEXT));
    ta.layout(Size::new(200.0, 80.0));
    ta.on_event(&Event::FocusGained);
    let state = ta.edit_state();
    (state.borrow_mut().anchor, state.borrow_mut().cursor) = (anchor, caret);
    ta
}

fn chord(key: Key, ctrl: bool, shift: bool) -> Event {
    let modifiers = Modifiers {
        ctrl,
        shift,
        ..Modifiers::default()
    };
    Event::KeyDown { key, modifiers }
}

fn keys() -> Vec<Event> {
    let mut keys = Vec::new();
    for ctrl in [false, true] {
        for shift in [false, true] {
            for key in [
                Key::Char('x'),
                Key::Char('X'),
                Key::Char('c'),
                Key::Char('v'),
                Key::Char('z'),
                Key::Char('y'),
                Key::Char(' '),
                Key::Enter,
                Key::Tab,
                Key::Backspace,
                Key::Delete,
                Key::ArrowLeft,
                Key::ArrowRight,
                Key::ArrowUp,
                Key::ArrowDown,
                Key::Home,
                Key::End,
                Key::PageUp,
                Key::PageDown,
            ] {
                keys.push(chord(key, ctrl, shift));
            }
        }
    }
    keys.push(Event::TextInput { text: "né".into() });
    for text in ["né", ""] {
        keys.push(Event::ImePreedit {
            text: text.into(),
            cursor: Some((1, 1)),
        });
    }
    keys
}

/// The state of `ta` with both its ends where they count.
fn settled(ta: &TextArea) -> (String, usize, usize) {
    let state = ta.edit_state();
    let st = state.borrow();
    let floor = crate::widgets::text_field_core::floor_char_boundary;
    (
        st.text.clone(),
        floor(&st.text, st.anchor),
        floor(&st.text, st.cursor),
    )
}

#[test]
fn every_event_does_what_it_does_with_both_ends_at_the_characters_start() {
    let _clip = crate::clipboard::simulate();
    for platform in [
        crate::platform::Platform::Windows,
        crate::platform::Platform::MacOS,
    ] {
        let _platform = crate::platform::override_platform_for_thread(platform);
        let kinds: [fn(TextArea) -> TextArea; 4] = [
            |ta| ta,
            |ta| ta.with_text_filter(|_, result| result.is_char_boundary(0)),
            |ta| ta.with_line_clipboard_when_empty(true),
            |ta| ta.with_text_suggestions(reading_controller()),
        ];
        for (kind, with) in kinds.iter().enumerate() {
            for (anchor, caret) in [(2, 2), (2, 6), (6, 2), (0, 7), (5, 10), (5, 7), (99, 2)] {
                for event in keys() {
                    crate::clipboard::set_text("påste\n");
                    let mut ta = area(anchor, caret, with);
                    ta.on_event(&event);
                    ta.layout(Size::new(200.0, 80.0));
                    let floor = |at| crate::widgets::text_field_core::floor_char_boundary(TEXT, at);
                    crate::clipboard::set_text("påste\n");
                    let mut like = area(floor(anchor), floor(caret), with);
                    like.on_event(&event);
                    assert_eq!(
                        settled(&ta),
                        settled(&like),
                        "{anchor}, {caret}, {event:?}, kind {kind}, {platform:?}"
                    );
                    ta.undo();
                    assert!(ta.on_event(&Event::FocusLost) == EventResult::Ignored);
                }
            }
        }
    }
}

/// Suggests nothing, but slices the text at the caret as providers do.
fn reading_controller() -> crate::widgets::TextSuggestionController {
    crate::widgets::TextSuggestionController::new(|text: &str, caret: usize| {
        let start = text[..caret].len();
        crate::widgets::TextSuggestionList::new(start, 0, Vec::new())
    })
}

#[test]
fn what_is_selected_is_whole_characters() {
    let _clip = crate::clipboard::simulate();
    let mut ta = area(2, 6, |ta| ta);
    assert_eq!(ta.selection(), Some((1, 4)));
    assert_eq!(ta.selected_text(), "éb");
    ta.on_event(&chord(Key::Char('c'), true, false));
    assert_eq!(crate::clipboard::get_text().as_deref(), Some("éb"));
    let told = ta.text_selection().expect("one");
    assert_eq!((told.anchor, told.caret), (1, 4));
    assert_eq!(ta.char_index_to_insert_before(), 3);
    assert_eq!(ta.selection_index_to_start_before(), 1);
    assert_eq!(ta.text_before_caret().as_deref(), Some("a"));
    // Both ends in one character select nothing.
    let ta = area(5, 7, |ta| ta);
    assert_eq!((ta.selection(), ta.selected_text()), (None, String::new()));
    let word = ta.caret_word().expect("a caret");
    assert!(word.collapsed);
    assert_eq!((word.word.as_str(), word.next), ("aéb", Some('🙂')));
}

#[test]
fn a_dictation_and_a_suggested_word_go_in_before_the_character() {
    let changes = Rc::new(RefCell::new(0));
    let count = Rc::clone(&changes);
    let mut ta = area(5, 5, |ta| ta);
    ta = ta.on_change(move |_| *count.borrow_mut() += 1);
    assert!(ta.replace_before_caret("éb".len(), "x"));
    assert_eq!(ta.text(), "ax🙂c\nd");
    assert_eq!(*changes.borrow(), 1);
}
