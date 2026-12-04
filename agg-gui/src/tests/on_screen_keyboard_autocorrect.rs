//! Autocorrect on the on-screen keyboard (`on_screen_keyboard/autocorrect.rs`):
//! a space, punctuation or Enter puts the engine's correction in place of
//! the typed word as one edit, Backspace right after takes it back and
//! learns the word, and nothing else (a field with suggestions off, a
//! physical key, a caret move in between) does. Covered on Android and the
//! iPhone, in a `TextField` and a `TextArea`.

use std::cell::RefCell;
use std::rc::Rc;

use super::on_screen_keyboard_strip::{
    center, field, frame, painted_keys, slot, tap, tapped_open, type_word, undo, KeyboardOn,
};
use crate::input_profile::InputProfile;
use crate::widgets::on_screen_keyboard::caret_ops::{self, CaretOp, StepKind};
use crate::widgets::on_screen_keyboard::{self as osk, test_hook, KeyAction, KeyboardLayer};
use crate::widgets::TextArea;
use crate::{App, Key, Modifiers, Widget};

const PHONES: [InputProfile; 2] = [InputProfile::MobileAndroid, InputProfile::MobileIOS];

fn press(app: &mut App, f: impl Fn(&KeyAction) -> bool) {
    let key = painted_keys()
        .into_iter()
        .find(|k| f(&k.action))
        .expect("the keyboard has the key");
    tap(app, center(key.rect));
}

fn backspace(app: &mut App) {
    press(app, |a| matches!(a, KeyAction::Backspace));
}

/// A text area reporting its text into the returned cell, the keyboard up
/// on its lower-case letters.
fn area_open() -> (App, Rc<RefCell<String>>) {
    let text = Rc::new(RefCell::new(String::new()));
    let t = Rc::clone(&text);
    let area = TextArea::new(super::on_screen_keyboard_touch::font())
        .on_change(move |s| *t.borrow_mut() = s.to_string());
    let mut app = tapped_open(Box::new(area));
    test_hook::force_layer(KeyboardLayer::Letters);
    frame(&mut app);
    (app, text)
}

fn field_open(w: Box<dyn Widget>) -> App {
    tapped_open(w)
}

#[test]
fn space_corrects_and_backspace_right_after_takes_it_back_and_learns_the_word() {
    for profile in PHONES {
        let _on = KeyboardOn::new(profile);
        let saved = Rc::new(RefCell::new(Vec::<String>::new()));
        let s = Rc::clone(&saved);
        osk::on_learned_words_changed(move |t| s.borrow_mut().push(t.to_string()));
        let text = Rc::new(RefCell::new(String::new()));
        let mut app = field_open(Box::new(field(&text)));
        type_word(&mut app, "teh ");
        assert_eq!(*text.borrow(), "the ", "{profile:?}: corrected on space");
        backspace(&mut app);
        assert_eq!(
            *text.borrow(),
            "teh ",
            "{profile:?}: the typed word back, space kept"
        );
        assert_eq!(
            *saved.borrow(),
            ["teh\n"],
            "{profile:?}: learned, the app told"
        );
        assert!(test_hook::strip_slots().iter().all(|(l, _)| l.is_empty()));
        type_word(&mut app, "teh ");
        assert_eq!(
            *text.borrow(),
            "teh teh ",
            "{profile:?}: not corrected again"
        );
    }
}

#[test]
fn punctuation_corrects_the_word_before_it() {
    let _on = KeyboardOn::new(InputProfile::MobileAndroid);
    let text = Rc::new(RefCell::new(String::new()));
    let mut app = field_open(Box::new(field(&text)));
    type_word(&mut app, "recieve");
    press(&mut app, |a| matches!(a, KeyAction::Char(',')));
    assert_eq!(*text.borrow(), "receive,");
}

#[test]
fn enter_in_a_one_line_field_submits_the_corrected_text() {
    for profile in PHONES {
        let _on = KeyboardOn::new(profile);
        let entered = Rc::new(RefCell::new(Vec::<String>::new()));
        let e = Rc::clone(&entered);
        let text = Rc::new(RefCell::new(String::new()));
        let f = field(&text).on_enter(move |t| e.borrow_mut().push(t.to_string()));
        let mut app = field_open(Box::new(f));
        type_word(&mut app, "teh");
        press(&mut app, |a| matches!(a, KeyAction::Enter));
        assert_eq!(*entered.borrow(), ["the"], "{profile:?}");
    }
}

#[test]
fn a_field_with_suggestions_off_and_physical_keys_are_never_corrected() {
    let _on = KeyboardOn::new(InputProfile::MobileAndroid);
    let text = Rc::new(RefCell::new(String::new()));
    let mut app = field_open(Box::new(field(&text).with_autocorrect(false)));
    type_word(&mut app, "teh ");
    assert_eq!(*text.borrow(), "teh ", "suggestions off: no correction");
    drop(app);
    drop(_on);

    let _on = KeyboardOn::new(InputProfile::MobileAndroid);
    let text = Rc::new(RefCell::new(String::new()));
    let mut app = field_open(Box::new(field(&text)));
    for c in "teh ".chars() {
        app.on_key_down(Key::Char(c), Modifiers::default());
        frame(&mut app);
    }
    assert_eq!(*text.borrow(), "teh ", "physical keys: no correction");
}

#[test]
fn a_caret_move_between_the_correction_and_backspace_makes_it_a_plain_backspace() {
    let _on = KeyboardOn::new(InputProfile::MobileAndroid);
    let text = Rc::new(RefCell::new(String::new()));
    let mut app = field_open(Box::new(field(&text)));
    type_word(&mut app, "teh ");
    assert_eq!(*text.borrow(), "the ");
    for key in [Key::ArrowLeft, Key::ArrowRight] {
        caret_ops::push(CaretOp::Step {
            key,
            mods: Modifiers::default(),
            kind: StepKind::Char,
        });
        frame(&mut app);
    }
    backspace(&mut app);
    assert_eq!(*text.borrow(), "the", "a plain Backspace");
}

#[test]
fn one_undo_takes_back_a_correction_or_a_strip_tap_in_a_text_area_too() {
    let _on = KeyboardOn::new(InputProfile::MobileAndroid);
    let (mut app, text) = area_open();
    type_word(&mut app, "teh");
    tap(&mut app, center(slot("the").rect));
    assert_eq!(*text.borrow(), "the ");
    undo(&mut app);
    assert_eq!(*text.borrow(), "teh");
    app.on_key_down(Key::Char('s'), Modifiers::default());
    assert_eq!(*text.borrow(), "tehs", "the caret after the restored word");
    drop(app);
    drop(_on);

    let _on = KeyboardOn::new(InputProfile::MobileAndroid);
    let (mut app, text) = area_open();
    type_word(&mut app, "teh ");
    assert_eq!(*text.borrow(), "the ");
    undo(&mut app);
    assert_eq!(
        *text.borrow(),
        "teh",
        "the correction and its space are one edit"
    );
    app.on_key_down(Key::Char('s'), Modifiers::default());
    assert_eq!(*text.borrow(), "tehs");
}

#[test]
fn one_undo_after_a_correction_in_a_one_line_field_gives_the_typed_word() {
    let _on = KeyboardOn::new(InputProfile::MobileIOS);
    let text = Rc::new(RefCell::new(String::new()));
    let mut app = field_open(Box::new(field(&text)));
    type_word(&mut app, "teh ");
    assert_eq!(*text.borrow(), "the ");
    undo(&mut app);
    assert_eq!(*text.borrow(), "teh");
    app.on_key_down(Key::Char('s'), Modifiers::default());
    assert_eq!(*text.borrow(), "tehs");
}

#[test]
fn text_widgets_report_the_word_before_the_caret_without_copying_the_text() {
    use crate::widget::{CaretWord, TextSelection};
    use crate::widgets::TextField;
    let font = super::on_screen_keyboard_touch::font;
    let mut widgets: Vec<Box<dyn Widget>> = vec![
        Box::new(TextField::new(font()).with_text("go world")),
        Box::new(TextArea::new(font()).with_text("go world")),
    ];
    for w in &mut widgets {
        assert!(w.set_text_selection(TextSelection::new(6, 6)));
        assert_eq!(
            w.caret_word(),
            Some(CaretWord {
                word: "wor".into(),
                next: Some('l'),
                collapsed: true,
            })
        );
        assert!(w.set_text_selection(TextSelection::new(8, 3)));
        assert_eq!(
            w.caret_word(),
            Some(CaretWord {
                word: "".into(),
                next: None,
                collapsed: false,
            })
        );
    }
}

#[test]
fn a_text_area_can_turn_suggestions_off() {
    let _on = KeyboardOn::new(InputProfile::MobileAndroid);
    let text = Rc::new(RefCell::new(String::new()));
    let t = Rc::clone(&text);
    let area = TextArea::new(super::on_screen_keyboard_touch::font())
        .with_autocorrect(false)
        .on_change(move |s| *t.borrow_mut() = s.to_string());
    assert!(!area.text_input_hints().autocorrect);
    assert!(
        TextArea::new(super::on_screen_keyboard_touch::font())
            .text_input_hints()
            .autocorrect
    );
    let mut app = tapped_open(Box::new(area));
    test_hook::force_layer(KeyboardLayer::Letters);
    frame(&mut app);
    type_word(&mut app, "teh ");
    assert_eq!(*text.borrow(), "teh ", "no correction");
    assert!(test_hook::strip_slots().iter().all(|(l, _)| l.is_empty()));
    assert!(test_hook::strip_field(), "the strip row stays, blank");
}
