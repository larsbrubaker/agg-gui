//! A password field for a screen reader: bullets, wherever one could look, and
//! the real text once the user reveals it.

use super::*;
use crate::platform::{override_platform_for_thread, Platform};
use crate::{Key, Modifiers};

/// Four characters of two to four bytes.
const SECRET: &str = "Жñ漢😀";

fn screen_of(text: &str) -> (Screen, Rc<Cell<bool>>, AccessNodeId) {
    let reveal = Rc::new(Cell::new(false));
    let field = TextField::new(font())
        .with_text(text)
        .with_password_mode(true)
        .with_password_reveal_cell(Rc::clone(&reveal))
        .with_access_name("Password");
    let screen = Screen::one(field);
    let id = screen.named("Password").id;
    (screen, reveal, id)
}

fn field(screen: &Screen) -> &TextField {
    let field = screen.app.root().children()[0].as_any().expect("any");
    field.downcast_ref().expect("a text field")
}

/// Panics with nothing of what it found.
fn assert_no_secret(shown: &str) {
    for c in SECRET.chars() {
        assert!(!shown.contains(c), "a character of the password is told");
    }
    assert!(
        !shown.contains(&format!("{}", SECRET.len())),
        "its length in bytes is told"
    );
}

#[test]
fn nothing_told_of_it_holds_its_characters() {
    assert_eq!((SECRET.len(), SECRET.chars().count()), (11, 4));
    let (mut screen, _, id) = screen_of(SECRET);
    let node = screen.role(AccessRole::PasswordInput);
    assert_eq!(node.node.value, None);
    assert!(screen.text(id) == "••••");
    let action = AccessAction::SetText(SECRET.to_owned());
    assert_no_secret(&format!("{action:?}"));
    let place = |s: &Screen| s.selection(id);
    screen.key(Key::Tab, Modifiers::default());
    screen.key(Key::Home, Modifiers::default());
    for at in 0..=4 {
        assert_eq!(place(&screen), (at, at));
        let full = screen.tree.full().expect("updated");
        for run in &full.runs {
            assert!(run.text.value.chars().all(|c| c == '•'));
            assert!(run.text.word_starts.is_empty());
            assert!(run.text.character_lengths.iter().all(|&l| l == 3));
            // Bounds and ids are numbers of their own.
            assert_no_secret(&format!(
                "{:?} {:?}",
                run.text.value, run.text.character_lengths
            ));
        }
        let node = screen.role(AccessRole::PasswordInput).node;
        assert_no_secret(&format!("{node:?}"));
        screen.key(Key::ArrowRight, Modifiers::default());
    }
    assert!(field(&screen).properties().is_empty());
}

#[test]
fn offsets_count_bullets_and_reach_the_real_characters() {
    let (mut screen, _, id) = screen_of(SECRET);
    screen.key(Key::Tab, Modifiers::default());
    // The third bullet alone.
    let third = AccessAction::SetTextSelection {
        anchor: 6,
        caret: 9,
    };
    assert!(screen.act(id, third));
    assert_eq!(screen.selection(id), (2, 3));
    screen.type_text("x");
    assert!(field(&screen).text() == "Жñx😀");
    assert!(screen.text(id) == "••••");
}

#[test]
fn setting_it_replaces_the_real_text() {
    let _windows = override_platform_for_thread(Platform::Windows);
    let (mut screen, _, id) = screen_of(SECRET);
    screen.key(Key::Tab, Modifiers::default());
    assert!(screen.act(id, AccessAction::SetText("nü".to_owned())));
    assert!(field(&screen).text() == "nü");
    assert!(screen.text(id) == "••");
    let ctrl = Modifiers {
        ctrl: true,
        ..Modifiers::default()
    };
    screen.key(Key::Char('z'), ctrl);
    assert!(field(&screen).text() == SECRET);
}

#[test]
fn a_composition_in_it_is_masked_too() {
    let (mut screen, _, id) = screen_of("ab");
    screen.key(Key::Tab, Modifiers::default());
    screen.app.on_ime_preedit("漢字", Some((3, 3)));
    screen.frame();
    assert!(screen.text(id) == "••••");
    assert_eq!(screen.selection(id), (3, 3));
}

#[test]
fn revealed_it_is_a_text_and_hidden_again_a_password() {
    let (mut screen, reveal, _) = screen_of("pass word");
    screen.key(Key::Tab, Modifiers::default());
    reveal.set(true);
    screen.frame();
    let shown = screen.role(AccessRole::TextInput);
    assert_eq!(screen.text(shown.id), "pass word");
    assert_eq!(screen.focused(), "Password");
    reveal.set(false);
    screen.frame();
    let hidden = screen.role(AccessRole::PasswordInput);
    assert!(screen.text(hidden.id) == "•".repeat(9));
    assert!(!format!("{:?}", screen.tree.full()).contains("pass"));
}
