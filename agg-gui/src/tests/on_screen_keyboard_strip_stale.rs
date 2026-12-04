//! The suggestion strip stays true to the field (`on_screen_keyboard/strip.rs`):
//! a tap in the field blanks it, a strip tap after the field changed (or
//! with a selection) edits nothing, words after multi-byte text are replaced
//! exactly, a caret inside a word gets no words, one undo leaves the caret
//! collapsed after the typed word, a slide from a key lifting in the strip
//! types the key, and a blank slot doesn't end a dictation. Covered in a
//! `TextField` and a `TextArea` where the field matters.

use std::cell::RefCell;
use std::rc::Rc;

use super::on_screen_keyboard_strip::{
    center, field, frame, labels, slot, tap, tapped_open_at, type_word, undo, KeyboardOn, FIELD,
    FINGER,
};
use crate::geometry::Point;
use crate::input_profile::InputProfile;
use crate::widgets::on_screen_keyboard::caret_ops::{self, CaretOp, StepKind};
use crate::widgets::on_screen_keyboard::{self as osk, test_hook, KeyAction, KeyboardLayer};
use crate::widgets::TextArea;
use crate::{App, Key, Modifiers, Widget};

/// A one-line field or a text area, prefilled with `text`, reporting its
/// text into the returned cell.
fn editor(area: bool, text: &str) -> (Box<dyn Widget>, Rc<RefCell<String>>) {
    let cell = Rc::new(RefCell::new(text.to_string()));
    let c = Rc::clone(&cell);
    let widget: Box<dyn Widget> = if area {
        Box::new(
            TextArea::new(super::on_screen_keyboard_touch::font())
                .with_text(text)
                .on_change(move |s| *c.borrow_mut() = s.to_string()),
        )
    } else {
        Box::new(field(&cell).with_text(text))
    };
    (widget, cell)
}

/// Open the keyboard on `w`, tapped at `at`, on its lower-case letters (a
/// text area opens shifted for a sentence's start).
fn open_at(w: Box<dyn Widget>, at: Point) -> App {
    let mut app = tapped_open_at(w, at);
    test_hook::force_layer(KeyboardLayer::Letters);
    frame(&mut app);
    app
}

fn open(w: Box<dyn Widget>) -> App {
    open_at(w, center(FIELD))
}

/// Tap the field near its left edge: the caret goes to the start.
fn tap_field_start(app: &mut App) {
    let at = Point::new(FIELD.x + 2.0, FIELD.y + FIELD.height - 12.0);
    FINGER.down(app, at.x, at.y);
    FINGER.up(app);
}

fn blank() -> bool {
    labels().iter().all(String::is_empty)
}

#[test]
fn a_tap_in_the_field_blanks_the_strip_and_a_late_strip_tap_edits_nothing() {
    for area in [false, true] {
        let _on = KeyboardOn::new(InputProfile::MobileAndroid);
        let (w, text) = editor(area, "");
        let mut app = open(w);
        type_word(&mut app, "go with me teh");
        let the = slot("the");
        // The finger moves the caret to the start of the text, and in the
        // same frame the strip, still showing, is tapped.
        tap_field_start(&mut app);
        FINGER.down(&mut app, center(the.rect).x, center(the.rect).y);
        FINGER.up(&mut app);
        frame(&mut app);
        assert_eq!(
            *text.borrow(),
            "go with me teh",
            "area={area}: nothing edited"
        );
        assert!(blank(), "area={area}: the strip went blank");
    }
}

#[test]
fn a_strip_tap_with_a_selection_edits_nothing() {
    for area in [false, true] {
        let _on = KeyboardOn::new(InputProfile::MobileAndroid);
        let (w, text) = editor(area, "");
        let mut app = open(w);
        type_word(&mut app, "teh");
        assert!(!blank());
        // Select the word (Shift+Left three times, sent as the keyboard's
        // own caret steps), then the strip's edit arrives.
        let shift = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        for _ in 0..3 {
            caret_ops::push(CaretOp::Step {
                key: Key::ArrowLeft,
                mods: shift,
                kind: StepKind::Char,
            });
        }
        caret_ops::push(CaretOp::ApplySuggestion {
            typed: "teh".into(),
            replacement: Some("the".into()),
        });
        frame(&mut app);
        assert_eq!(
            *text.borrow(),
            "teh",
            "area={area}: the selection is left alone"
        );
        assert!(blank(), "area={area}: no words while something is selected");
    }
}

#[test]
fn a_word_after_multi_byte_text_is_replaced_exactly() {
    for area in [false, true] {
        for prefix in ["café", "\u{1F44D}"] {
            let _on = KeyboardOn::new(InputProfile::MobileAndroid);
            let (w, text) = editor(area, prefix);
            let mut app = open_at(w, Point::new(FIELD.x + FIELD.width - 4.0, center(FIELD).y));
            type_word(&mut app, " teh");
            assert_eq!(*text.borrow(), format!("{prefix} teh"));
            tap(&mut app, center(slot("the").rect));
            assert_eq!(
                *text.borrow(),
                format!("{prefix} the "),
                "area={area} {prefix:?}"
            );
        }
    }
}

#[test]
fn a_caret_inside_a_word_gets_no_words() {
    let _on = KeyboardOn::new(InputProfile::MobileAndroid);
    let (w, _text) = editor(false, "");
    let mut app = open(w);
    type_word(&mut app, "world");
    assert!(!blank(), "words for the word before the caret");
    // The space-bar slide's caret steps: two characters left, into "wor|ld".
    for _ in 0..2 {
        caret_ops::push(CaretOp::Step {
            key: Key::ArrowLeft,
            mods: Modifiers::default(),
            kind: StepKind::Char,
        });
    }
    frame(&mut app);
    assert!(blank(), "a caret inside a word blanks the strip");
}

#[test]
fn one_undo_puts_back_the_typed_word_with_the_caret_after_it() {
    let _on = KeyboardOn::new(InputProfile::MobileAndroid);
    let (w, text) = editor(false, "");
    let mut app = open(w);
    type_word(&mut app, "teh");
    tap(&mut app, center(slot("the").rect));
    assert_eq!(*text.borrow(), "the ");
    undo(&mut app);
    assert_eq!(*text.borrow(), "teh");
    // The caret is collapsed after the word: the next letter adds to it.
    app.on_key_down(Key::Char('s'), Modifiers::default());
    assert_eq!(*text.borrow(), "tehs");
}

#[test]
fn a_slide_from_a_key_lifting_in_the_strip_types_the_key() {
    let _on = KeyboardOn::new(InputProfile::MobileAndroid);
    let (w, text) = editor(false, "");
    let mut app = open(w);
    type_word(&mut app, "teh");
    let the = center(slot("the").rect);
    // Gboard's top row is its number row.
    let one = super::on_screen_keyboard_strip::painted_keys()
        .into_iter()
        .find(|k| matches!(k.action, KeyAction::Char('1')))
        .expect("a 1 key");
    let start = center(one.rect);
    FINGER.down(&mut app, start.x, start.y);
    FINGER.move_to(&mut app, start.x, the.y);
    FINGER.up(&mut app);
    frame(&mut app);
    assert_eq!(*text.borrow(), "teh1", "the key typed, no word picked");
}

#[test]
fn a_blank_slot_on_the_iphone_does_not_end_a_dictation() {
    use super::on_screen_keyboard_voice::{bound_field, FakeVoice, Rig};
    use crate::widgets::on_screen_keyboard::VoiceState;
    let voice = FakeVoice::new(VoiceState::Ready);
    let (field, _cell) = bound_field("");
    let mut rig = Rig::new(field, InputProfile::MobileIOS, Some(&voice));
    rig.start_dictation();
    assert!(osk::is_dictating());
    assert!(test_hook::strip_slots().iter().all(|(l, _)| l.is_empty()));
    let blank_slot =
        super::on_screen_keyboard_voice::key_where(|a| matches!(a, KeyAction::Suggestion(_)));
    rig.tap(blank_slot.rect);
    assert!(osk::is_dictating(), "a blank slot is inert");
}
