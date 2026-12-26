//! The caret suggestion list of a text field for a screen reader: its rows,
//! when the focus is on one of them, and what a client can ask of them.

use super::*;
use crate::{Key, Modifiers, MouseButton};

const FRUIT: [&str; 4] = ["apple", "apricot", "avocado", "banana"];

/// Offers the `words` that start with the word at the caret, and "20" beside
/// the first.
fn offering(words: Vec<String>) -> TextSuggestionController {
    TextSuggestionController::new(move |text: &str, caret: usize| {
        let start = text[..caret].rfind(' ').map_or(0, |at| at + 1);
        let typed = &text[start..caret];
        let rows = words
            .iter()
            .filter(|word| !typed.is_empty() && word.starts_with(typed) && *word != typed);
        let mut rows: Vec<_> = rows.map(TextSuggestion::new).collect();
        if let Some(first) = rows.first_mut() {
            first.detail = Some("20".to_owned());
        }
        TextSuggestionList::new(start, caret - start, rows)
    })
}

/// A field with `list` between two buttons, focused; and what it was told.
fn field(list: &TextSuggestionController) -> (Screen, AccessNodeId, Rc<RefCell<Vec<String>>>) {
    let (changes, mut change) = log::<String>();
    let field = TextField::new(font())
        .with_text_suggestions(list.clone())
        .on_change(move |text| change(text.to_owned()));
    let mut screen = Screen::column(vec![
        Box::new(Button::new("Above", font())),
        Box::new(field.with_access_name("Fruit")),
        Box::new(Button::new("Below", font())),
    ]);
    let id = screen.named("Fruit").id;
    assert!(screen.act(id, AccessAction::Focus));
    (screen, id, changes)
}

fn fruit() -> TextSuggestionController {
    offering(FRUIT.map(str::to_owned).to_vec())
}

fn key(screen: &mut Screen, key: Key) {
    screen.key(key, Modifiers::default());
}

#[test]
fn an_open_list_is_a_part_of_the_field_and_hides_nothing() {
    let list = fruit();
    let (mut screen, id, _) = field(&list);
    let closed = ["Button Above", "TextInput Fruit", "Button Below"];
    assert_eq!(screen.outline(), closed);
    let node = screen.named("Fruit").node;
    assert_eq!((node.expanded, node.popup), (None, None));

    screen.type_text("a");
    screen.painted_frame();
    let open = [
        "Button Above",
        "TextInput Fruit",
        "ListBox apple, 20",
        "ListBoxOption apple",
        "ListBoxOption apricot",
        "ListBoxOption avocado",
        "Button Below",
    ];
    assert_eq!(screen.outline(), open);
    let field = screen.named("Fruit");
    assert_eq!(field.id, id);
    assert_eq!(field.node.expanded, Some(true));
    assert_eq!(field.node.popup, Some(AccessPopup::ListBox));
    assert_eq!(screen.focused(), "Fruit", "it is being typed in");
    let first = screen.named("apple").node;
    assert_eq!(first.description.as_deref(), Some("20"));
    assert_eq!(first.selected, None, "a highlight is no choice");
    assert_eq!(first.position, Some(AccessPosition::new(0, 3)));
    let third = screen.named("avocado");
    assert_eq!(third.node.description, None);
    // Where it is painted; the window's Y goes down.
    let row = list.row_bounds(2).expect("in view");
    assert_eq!(third.bounds.x, row.x);
    assert_eq!(third.bounds.y, VIEW.height - row.y - row.height);
    assert_eq!(third.bounds.height, row.height);
}

#[test]
fn the_focus_is_on_a_row_only_once_the_user_went_there() {
    let (mut screen, _, _) = field(&fruit());
    screen.type_text("a");
    let kept = screen.named("apricot").id;
    key(&mut screen, Key::ArrowDown);
    assert_eq!(screen.focused(), "apricot");
    // A key that changes nothing leaves it there.
    key(&mut screen, Key::Other("Control".to_owned()));
    assert_eq!(screen.focused(), "apricot");
    screen.type_text("p");
    assert_eq!(screen.focused(), "Fruit", "typing");
    assert_eq!(screen.named("apricot").id, kept, "the same row");
    key(&mut screen, Key::ArrowUp);
    assert_eq!(screen.focused(), "apricot", "from the first, round the end");
    key(&mut screen, Key::ArrowLeft);
    assert_eq!(screen.focused(), "Fruit", "a caret move");
    key(&mut screen, Key::ArrowDown);
    assert_ne!(screen.focused(), "Fruit");
    key(&mut screen, Key::Escape);
    assert_eq!(screen.focused(), "Fruit");
    assert!(screen.find("apple").is_none());
}

/// The one part to be spoken when it changes, as a client is told of it.
fn spoken(screen: &Screen) -> Option<(AccessNodeId, String)> {
    let mut live = screen.all().into_iter().filter(|n| n.node.live);
    let node = live.next()?;
    assert!(live.next().is_none(), "no more than one");
    Some((node.id, node.node.name.expect("words")))
}

#[test]
fn the_row_enter_would_take_is_spoken_while_the_focus_is_on_the_text() {
    let (mut screen, id, _) = field(&fruit());
    assert_eq!(spoken(&screen), None);
    screen.type_text("a");
    let opened = spoken(&screen).expect("the first row");
    assert_eq!(opened.1, "apple, 20");
    // The same row again: nothing about it changes.
    screen.type_text("p");
    assert_eq!(spoken(&screen).as_ref(), Some(&opened));
    // On a row the focus says it.
    key(&mut screen, Key::ArrowDown);
    assert_eq!(
        (spoken(&screen), screen.focused().as_str()),
        (None, "apricot")
    );
    assert!(screen.act(id, AccessAction::Focus));
    assert_eq!(spoken(&screen), Some((opened.0, "apricot".to_owned())));
    // Another row by typing.
    screen.type_text("r");
    assert_eq!(spoken(&screen), Some((opened.0, "apricot, 20".to_owned())));
    key(&mut screen, Key::Escape);
    assert_eq!(spoken(&screen), None);
}

#[test]
fn only_what_has_words_is_spoken_of_a_row() {
    for (label, detail, words) in [
        ("apple", "", "apple"),
        ("apple", " \u{F00C}", "apple"),
        ("\u{F00C}", "20", "20"),
        ("\u{F00C} apple", "20 \u{F00C}", "apple, 20"),
    ] {
        let list = TextSuggestionController::new(move |_: &str, caret: usize| {
            let row = TextSuggestion::new(label).with_detail(detail);
            TextSuggestionList::new(0, caret, vec![row])
        });
        let (mut screen, _, _) = field(&list);
        screen.type_text("a");
        let told = spoken(&screen).map(|(_, words)| words);
        assert_eq!(told.as_deref(), Some(words), "{label:?} {detail:?}");
    }
}

#[test]
fn a_row_the_wheel_brings_the_highlight_to_is_spoken() {
    let words: Vec<_> = (10..40).map(|n| format!("a{n}")).collect();
    let list = offering(words.clone());
    let (mut screen, _, _) = field(&list);
    screen.type_text("a");
    screen.painted_frame();
    let (id, first) = spoken(&screen).expect("the first row");
    assert_eq!(first, "a10, 20");
    let over = list.row_bounds(1).expect("in view").center();
    screen
        .app
        .on_mouse_wheel(over.x, VIEW.height - over.y, -1.0);
    screen.painted_frame();
    let now = list.highlight_index();
    assert_ne!(now, 0, "the wheel moved it");
    assert_eq!(screen.focused(), "Fruit");
    assert_eq!(spoken(&screen), Some((id, words[now].clone())));
}

#[test]
fn a_request_on_the_text_takes_the_focus_back_to_it() {
    let list = fruit();
    let (mut screen, id, changes) = field(&list);
    screen.type_text("a");
    let caret = AccessAction::SetTextSelection {
        anchor: 1,
        caret: 1,
    };
    let same = AccessAction::SetText("a".to_owned());
    // The last two leave the text and the caret as they are.
    for action in [AccessAction::Focus, caret, same] {
        key(&mut screen, Key::ArrowDown);
        assert_ne!(screen.focused(), "Fruit");
        assert!(screen.act(id, action.clone()));
        assert_eq!(screen.focused(), "Fruit", "{action:?}");
        assert!(list.is_open(), "{action:?}");
    }
    assert_eq!(*changes.borrow().first().expect("typed"), "a");
}

#[test]
fn a_client_goes_to_a_row_and_picks_one() {
    let list = fruit();
    let (mut screen, id, changes) = field(&list);
    screen.type_text("a");
    let (apple, avocado) = (screen.named("apple").id, screen.named("avocado").id);
    assert!(screen.act(avocado, AccessAction::ScrollIntoView));
    assert_eq!(screen.focused(), "Fruit");
    assert!(screen.act(avocado, AccessAction::Focus));
    assert_eq!(screen.focused(), "avocado");
    assert_eq!(list.highlight_index(), 2);
    assert!(screen.act(avocado, AccessAction::Click));
    assert_eq!(screen.text(id), "avocado");
    assert_eq!(*changes.borrow(), ["a", "avocado"], "once");
    assert_eq!(screen.focused(), "Fruit");
    for gone in [apple, avocado] {
        assert!(!screen.act(gone, AccessAction::Click));
    }
    // One step to undo, as after a mouse click.
    let undo = Modifiers {
        ctrl: true,
        ..Modifiers::default()
    };
    let _pc = crate::platform::override_platform_for_thread(crate::platform::Platform::Windows);
    screen.key(Key::Char('z'), undo);
    assert_eq!(screen.text(id), "a");
}

#[test]
fn a_client_closes_the_list() {
    let list = fruit();
    let (mut screen, id, changes) = field(&list);
    assert!(!screen.act(id, AccessAction::Collapse), "it is closed");
    screen.type_text("a");
    assert!(screen.act(id, AccessAction::Collapse));
    assert!(!list.is_open());
    assert_eq!(screen.outline().len(), 3);
    assert_eq!(*changes.borrow(), ["a"]);
    // A text a client sets asks again, as an edit does.
    screen.type_text("p");
    key(&mut screen, Key::ArrowDown);
    assert!(screen.act(id, AccessAction::SetText("b".to_owned())));
    assert_eq!(screen.focused(), "Fruit");
    assert!(screen.find("banana").is_some());
}

#[test]
fn a_long_list_tells_the_rows_in_view_and_their_places_in_all() {
    let words = (10..40).map(|n| format!("x{n}")).collect();
    let (mut screen, _, _) = field(&offering(words));
    screen.type_text("x");
    let rows = |screen: &Screen| -> Vec<String> {
        let options = screen.all().into_iter();
        let options = options.filter(|n| n.node.role == AccessRole::ListBoxOption);
        options.filter_map(|n| n.node.name).collect()
    };
    assert_eq!(rows(&screen).len(), 8);
    let first = screen.named("x10").id;
    key(&mut screen, Key::ArrowUp);
    assert_eq!(screen.focused(), "x39");
    let last = screen.named("x39").node;
    assert_eq!(last.position, Some(AccessPosition::new(29, 30)));
    assert_eq!(rows(&screen).first().map(String::as_str), Some("x32"));
    assert!(!screen.act(first, AccessAction::Click), "out of view");
}

/// Two rows that say the same are two rows, each with its own node.
#[test]
fn rows_alike_are_told_apart() {
    let words = vec!["same".to_owned(), "same".to_owned()];
    let list = offering(words);
    let (mut screen, _, _) = field(&list);
    screen.type_text("s");
    let ids: Vec<_> = screen
        .all()
        .into_iter()
        .filter(|n| n.node.name.as_deref() == Some("same"))
        .map(|n| n.id)
        .collect();
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1]);
    assert!(screen.act(ids[1], AccessAction::Focus));
    assert_eq!(list.highlight_index(), 1);
}

#[test]
fn the_right_click_menu_goes_before_the_list() {
    let _desktop = super::menu::desktop();
    let (mut screen, _, _) = field(&fruit());
    screen.type_text("a");
    let row = screen.named("apple").id;
    let at = screen.named("Fruit").bounds.center();
    let mods = Modifiers::default();
    screen
        .app
        .on_mouse_down(at.x, at.y, MouseButton::Right, mods);
    screen.app.on_mouse_up(at.x, at.y, MouseButton::Right, mods);
    screen.painted_frame();
    screen.role(AccessRole::Menu);
    assert!(!screen.act(row, AccessAction::Click));
    let node = screen.named("Fruit").node;
    assert!(!node.actions.contains(&AccessActionKind::Collapse));
}

/// What would complete a password is part of it.
#[test]
fn the_rows_of_a_masked_field_are_not_told() {
    let list = fruit();
    let field = TextField::new(font())
        .with_password_mode(true)
        .with_text_suggestions(list.clone())
        .with_access_name("Secret");
    let mut screen = Screen::one(field);
    let id = screen.named("Secret").id;
    assert!(screen.act(id, AccessAction::Focus));
    screen.type_text("a");
    assert!(list.is_open());
    assert_eq!(screen.outline(), ["PasswordInput Secret"]);
    assert_eq!(screen.named("Secret").node.expanded, None);
}
