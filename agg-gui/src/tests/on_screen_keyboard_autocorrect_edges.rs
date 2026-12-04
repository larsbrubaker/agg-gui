//! Autocorrect's edges (`on_screen_keyboard/autocorrect.rs`): a field with a
//! completion list gets no corrections and its list behaves as with physical
//! keys, a word replacement refilters an open list, a correction the field
//! refuses still types its separator, a held Backspace or a Backspace slide
//! right after a correction deletes as usual, Enter in a text area puts the
//! new line after the corrected word, and a custom widget that takes text
//! without saying it holds prose, or a host focus without hints, gets no
//! words and no correction.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use super::on_screen_keyboard_strip::{
    center, field, frame, painted_keys, tap, tapped_open, type_word, KeyboardOn, FINGER,
};
use crate::input_profile::InputProfile;
use crate::widgets::on_screen_keyboard::caret_ops::{self, CaretOp};
use crate::widgets::on_screen_keyboard::cursor_slide::DELETE_WORD_STEP;
use crate::widgets::on_screen_keyboard::{test_hook, KeyAction, KeyboardLayer};
use crate::widgets::text_suggestion::{
    TextSuggestion, TextSuggestionController, TextSuggestionList,
};
use crate::widgets::TextArea;
use crate::{App, Key, Modifiers};

const WORDS: [&str; 4] = ["really", "realm", "cab", "cad"];

/// A list offering `WORDS` that start with the letters before the caret.
fn completions() -> TextSuggestionController {
    TextSuggestionController::new(|text: &str, caret: usize| {
        let bytes = text.as_bytes();
        let mut start = caret;
        while start > 0 && bytes[start - 1].is_ascii_alphabetic() {
            start -= 1;
        }
        let word = &text[start..caret];
        if word.is_empty() {
            return TextSuggestionList::empty();
        }
        let rows = WORDS
            .iter()
            .filter(|w| w.starts_with(word))
            .map(|w| TextSuggestion::new(*w))
            .collect();
        TextSuggestionList::new(start, caret - start, rows)
    })
}

fn key(f: impl Fn(&KeyAction) -> bool) -> crate::geometry::Point {
    let k = painted_keys()
        .into_iter()
        .find(|k| f(&k.action))
        .expect("the keyboard has the key");
    center(k.rect)
}

/// Type "realy" and then `end` into a completion-list field, on the
/// keyboard or with physical keys: the text it ends with.
fn realy_then(end: Key, on_screen: bool) -> String {
    let _on = KeyboardOn::new(InputProfile::MobileAndroid);
    let text = Rc::new(RefCell::new(String::new()));
    let mut app = tapped_open(Box::new(field(&text).with_text_suggestions(completions())));
    assert!(
        !test_hook::strip_field() || test_hook::strip_slots().iter().all(|(l, _)| l.is_empty())
    );
    if on_screen {
        type_word(&mut app, "realy");
        let at = match end {
            Key::Enter => key(|a| matches!(a, KeyAction::Enter)),
            _ => key(|a| matches!(a, KeyAction::Space)),
        };
        tap(&mut app, at);
    } else {
        for c in "realy".chars() {
            app.on_key_down(Key::Char(c), Modifiers::default());
            frame(&mut app);
        }
        app.on_key_down(end, Modifiers::default());
        frame(&mut app);
    }
    let t = text.borrow().clone();
    t
}

#[test]
fn a_completion_list_field_gets_no_correction_and_its_list_behaves_as_with_keys() {
    for end in [Key::Enter, Key::Char(' ')] {
        let on_screen = realy_then(end.clone(), true);
        let physical = realy_then(end.clone(), false);
        assert_eq!(on_screen, physical, "{end:?}");
        assert!(
            !on_screen.contains("really "),
            "{end:?}: no autocorrect: {on_screen:?}"
        );
    }
}

#[test]
fn a_word_replacement_refilters_an_open_completion_list() {
    let _on = KeyboardOn::new(InputProfile::MobileAndroid);
    let text = Rc::new(RefCell::new(String::new()));
    let list = completions();
    let mut app = tapped_open(Box::new(field(&text).with_text_suggestions(list.clone())));
    for c in "ca".chars() {
        app.on_key_down(Key::Char(c), Modifiers::default());
        frame(&mut app);
    }
    assert!(list.is_open(), "the list shows cab and cad");
    caret_ops::push(CaretOp::ApplySuggestion {
        typed: "ca".into(),
        replacement: Some("cab".into()),
    });
    frame(&mut app);
    assert_eq!(*text.borrow(), "cab ");
    assert!(
        !list.is_open(),
        "refiltered after the replacement: no word, no list"
    );
}

#[test]
fn a_correction_the_field_refuses_still_types_its_separator() {
    let _on = KeyboardOn::new(InputProfile::MobileAndroid);
    let text = Rc::new(RefCell::new(String::new()));
    let f = field(&text).with_text_filter(|_, new: &str| !new.contains("the"));
    let mut app = tapped_open(Box::new(f));
    type_word(&mut app, "teh ");
    assert_eq!(*text.borrow(), "teh ", "the space typed alone");
}

/// Wait `total` on the virtual clock, a frame every 20 ms.
fn wait(app: &mut App, total: Duration) {
    let step = Duration::from_millis(20);
    let mut waited = Duration::ZERO;
    while waited < total {
        crate::clock::advance(step);
        frame(app);
        waited += step;
    }
}

#[test]
fn a_held_backspace_right_after_a_correction_deletes_as_usual() {
    let _clock = crate::clock::scoped_virtual(None);
    let _on = KeyboardOn::new(InputProfile::MobileAndroid);
    let text = Rc::new(RefCell::new(String::new()));
    let mut app = tapped_open(Box::new(field(&text)));
    type_word(&mut app, "teh ");
    assert_eq!(*text.borrow(), "the ");
    let at = key(|a| matches!(a, KeyAction::Backspace));
    FINGER.down(&mut app, at.x, at.y);
    // The first repeat fires at 450 ms.
    wait(&mut app, Duration::from_millis(480));
    FINGER.up(&mut app);
    frame(&mut app);
    assert_eq!(
        *text.borrow(),
        "the",
        "the space deleted, the correction kept"
    );
}

/// Type `typed` on the keyboard, then slide left from Backspace one word
/// step and lift: the text left.
fn slide_after(typed: &str, autocorrect: bool) -> String {
    let _clock = crate::clock::scoped_virtual(None);
    let _on = KeyboardOn::new(InputProfile::MobileAndroid);
    let text = Rc::new(RefCell::new(String::new()));
    let mut app = tapped_open(Box::new(field(&text).with_autocorrect(autocorrect)));
    type_word(&mut app, typed);
    let at = key(|a| matches!(a, KeyAction::Backspace));
    FINGER.down(&mut app, at.x, at.y);
    let mut x = at.x;
    for _ in 0..8 {
        x -= (DELETE_WORD_STEP + 1.0) / 8.0;
        FINGER.move_to(&mut app, x, at.y);
        frame(&mut app);
    }
    FINGER.up(&mut app);
    frame(&mut app);
    let t = text.borrow().clone();
    t
}

#[test]
fn a_backspace_slide_right_after_a_correction_deletes_as_usual() {
    let corrected = slide_after("go teh ", true);
    let typed = slide_after("go the ", false);
    assert_eq!(
        corrected, typed,
        "the slide deletes as without a correction"
    );
    assert!(!corrected.contains("teh"), "{corrected:?}");
    assert!(
        corrected.len() < "go the ".len(),
        "the slide deleted: {corrected:?}"
    );
}

#[test]
fn enter_in_a_text_area_puts_the_new_line_after_the_corrected_word() {
    let _on = KeyboardOn::new(InputProfile::MobileAndroid);
    let text = Rc::new(RefCell::new(String::new()));
    let t = Rc::clone(&text);
    let area = TextArea::new(super::on_screen_keyboard_touch::font())
        .on_change(move |s| *t.borrow_mut() = s.to_string());
    let mut app = tapped_open(Box::new(area));
    test_hook::force_layer(KeyboardLayer::Letters);
    frame(&mut app);
    type_word(&mut app, "teh");
    tap(&mut app, key(|a| matches!(a, KeyAction::Enter)));
    assert_eq!(*text.borrow(), "the\n");
}

/// A custom widget that takes focus and text itself, passing every edit and
/// caret question to a private field, and says nothing about its hints (a
/// sheet cell or formula box).
struct CustomEntry {
    inner: crate::widgets::TextField,
}

impl crate::Widget for CustomEntry {
    fn type_name(&self) -> &'static str {
        "CustomEntry"
    }
    fn bounds(&self) -> crate::geometry::Rect {
        self.inner.bounds()
    }
    fn set_bounds(&mut self, b: crate::geometry::Rect) {
        self.inner.set_bounds(b);
    }
    fn children(&self) -> &[Box<dyn crate::Widget>] {
        &[]
    }
    fn children_mut(&mut self) -> &mut Vec<Box<dyn crate::Widget>> {
        self.inner.children_mut()
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn accepts_text_input(&self) -> bool {
        true
    }
    fn text_input_value(&self) -> Option<String> {
        self.inner.text_input_value()
    }
    fn text_before_caret(&self) -> Option<String> {
        self.inner.text_before_caret()
    }
    fn text_selection(&self) -> Option<crate::widget::TextSelection> {
        self.inner.text_selection()
    }
    fn set_text_selection(&mut self, selection: crate::widget::TextSelection) -> bool {
        self.inner.set_text_selection(selection)
    }
    fn caret_word(&self) -> Option<crate::widget::CaretWord> {
        self.inner.caret_word()
    }
    fn replace_before_caret(&mut self, bytes: usize, text: &str) -> bool {
        self.inner.replace_before_caret(bytes, text)
    }
    fn layout(&mut self, available: crate::geometry::Size) -> crate::geometry::Size {
        self.inner.layout(available)
    }
    fn paint(&mut self, ctx: &mut dyn crate::DrawCtx) {
        self.inner.paint(ctx);
    }
    fn on_event(&mut self, event: &crate::Event) -> crate::EventResult {
        self.inner.on_event(event)
    }
}

#[test]
fn a_custom_text_widget_without_hints_gets_no_suggestions_or_correction() {
    let _on = KeyboardOn::new(InputProfile::MobileAndroid);
    let text = Rc::new(RefCell::new(String::new()));
    let entry = CustomEntry {
        inner: field(&text),
    };
    assert!(
        !crate::Widget::text_input_hints(&entry).autocorrect,
        "the trait default is off"
    );
    let mut app = tapped_open(Box::new(entry));
    test_hook::force_layer(KeyboardLayer::Letters);
    frame(&mut app);
    type_word(&mut app, "teh");
    assert!(
        test_hook::strip_field(),
        "the blank strip row keeps its height"
    );
    assert!(
        test_hook::strip_slots().iter().all(|(l, _)| l.is_empty()),
        "no words offered"
    );
    type_word(&mut app, " ");
    assert_eq!(text.borrow().as_str(), "teh ", "no correction");
}

/// The strip's words for "teh" before the caret, once a host focused a
/// field through `focus`.
fn words_after_host_focus(focus: impl FnOnce()) -> Vec<String> {
    let _on = KeyboardOn::new(InputProfile::MobileAndroid);
    focus();
    test_hook::force_visible();
    crate::widgets::on_screen_keyboard::refresh_suggestions(&crate::widget::CaretWord {
        word: "teh".into(),
        next: None,
        collapsed: true,
    });
    test_hook::strip_slots()
        .into_iter()
        .map(|(l, _)| l)
        .filter(|l| !l.is_empty())
        .collect()
}

#[test]
fn a_host_focus_without_hints_gets_no_suggestions() {
    use crate::widgets::on_screen_keyboard::{
        set_text_input_focused, set_text_input_focused_with_hints, KeyboardInputMode,
        TextInputHints,
    };
    assert!(!TextInputHints::default().autocorrect);
    let prose = words_after_host_focus(|| {
        set_text_input_focused_with_hints(
            true,
            Some(""),
            KeyboardInputMode::Text,
            TextInputHints::MULTI_LINE,
        )
    });
    assert!(!prose.is_empty(), "a prose field gets words for \"teh\"");
    let hintless =
        words_after_host_focus(|| set_text_input_focused(true, Some(""), KeyboardInputMode::Text));
    assert_eq!(hintless, Vec::<String>::new(), "no words without hints");
}
