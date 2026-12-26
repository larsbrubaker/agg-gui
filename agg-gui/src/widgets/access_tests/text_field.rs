//! A text field for a screen reader: what it says of its text and caret while
//! the user edits, and what one can set. Its right-click menu is in `menu.rs`,
//! passwords are in `password.rs`.

use super::*;
use crate::platform::{override_platform_for_thread, Platform};
use crate::{Key, Modifiers, MouseButton};

type Texts = Rc<RefCell<Vec<String>>>;

const PLAIN: Modifiers = Modifiers {
    shift: false,
    ctrl: false,
    alt: false,
    meta: false,
};
const SHIFT: Modifiers = Modifiers {
    shift: true,
    ..PLAIN
};
const CTRL: Modifiers = Modifiers {
    ctrl: true,
    ..PLAIN
};

/// `field` on a screen, not focused; its node's id, and what it told its
/// `on_change` and `on_edit_complete`.
fn screen_of(field: TextField) -> (Screen, AccessNodeId, Texts, Texts) {
    let (changes, mut change) = log::<String>();
    let (commits, mut commit) = log::<String>();
    let field = field
        .on_change(move |t| change(t.to_owned()))
        .on_edit_complete(move |t| commit(t.to_owned()))
        .with_access_name("Name");
    let screen = Screen::one(field);
    let id = screen.named("Name").id;
    (screen, id, changes, commits)
}

/// As [`screen_of`], focused by Tab.
fn focused(field: TextField) -> (Screen, AccessNodeId, Texts, Texts) {
    let (mut screen, id, changes, commits) = screen_of(field);
    screen.key(Key::Tab, PLAIN);
    (screen, id, changes, commits)
}

fn field() -> TextField {
    TextField::new(font())
}

fn set(text: &str) -> AccessAction {
    AccessAction::SetText(text.to_owned())
}

fn select(anchor: usize, caret: usize) -> AccessAction {
    AccessAction::SetTextSelection { anchor, caret }
}

/// The field in the column at the root.
fn widget(screen: &Screen) -> &TextField {
    let field = screen.app.root().children()[0].as_any().expect("any");
    field.downcast_ref().expect("a text field")
}

#[test]
fn an_empty_field_tells_its_placeholder_but_not_as_its_name() {
    let screen = Screen::one(field().with_placeholder("Search"));
    let node = screen.role(AccessRole::TextInput);
    assert_eq!(node.node.name, None);
    assert_eq!(node.node.placeholder.as_deref(), Some("Search"));
    assert_eq!(node.node.value, None);
    assert_eq!(screen.text(node.id), "");
    assert_eq!(screen.selection(node.id), (0, 0));
    for kind in [
        AccessActionKind::SetText,
        AccessActionKind::SetTextSelection,
        AccessActionKind::Focus,
    ] {
        assert!(node.node.actions.contains(&kind), "{kind:?}");
    }
}

#[test]
fn typing_and_moving_show_up() {
    let _windows = override_platform_for_thread(Platform::Windows);
    let (mut screen, id, ..) = focused(field());
    screen.type_text("one två");
    assert_eq!(screen.text(id), "one två");
    assert_eq!(screen.selection(id), (7, 7));
    screen.key(Key::ArrowLeft, PLAIN);
    assert_eq!(screen.selection(id), (6, 6));
    screen.key(Key::ArrowLeft, SHIFT);
    assert_eq!(screen.selection(id), (6, 5));
    screen.key(Key::Home, PLAIN);
    // A word is where Ctrl+Right stops.
    screen.key(Key::ArrowRight, CTRL);
    let run = screen.role(AccessRole::TextInput).text.expect("text").runs[0];
    let run = screen.tree.text_run(id, run).expect("told");
    assert_eq!(run.text.word_starts, [0, 4]);
    assert_eq!(screen.selection(id), (4, 4));
}

#[test]
fn the_mouse_selects_what_is_told_under_it() {
    let (mut screen, id, ..) = screen_of(field().with_text("hello world"));
    let run = screen.role(AccessRole::TextInput).text.expect("text").runs[0];
    let run = screen.tree.text_run(id, run).expect("told").clone();
    let x = |at: usize| run.bounds.x + f64::from(run.text.character_positions[at]);
    let y = run.bounds.center().y;
    screen.app.on_mouse_move(x(2), y);
    screen.app.on_mouse_down(x(2), y, MouseButton::Left, PLAIN);
    screen.app.on_mouse_move(x(7), y);
    screen.app.on_mouse_up(x(7), y, MouseButton::Left, PLAIN);
    screen.frame();
    assert_eq!(screen.selection(id), (2, 7));
}

#[test]
fn every_boundary_is_where_the_caret_is_drawn() {
    let face = include_bytes!("../../../../demo/assets/Georgia-Regular.ttf");
    let font = Arc::new(Font::from_slice(face).expect("font"));
    let text = "AVA To fi é漢 .";
    let (mut screen, id, ..) = focused(TextField::new(font).with_text(text));
    screen.key(Key::Home, PLAIN);
    let run = screen.role(AccessRole::TextInput).text.expect("text").runs[0];
    for at in 0..text.chars().count() {
        let run = screen.tree.text_run(id, run).expect("told");
        let told = run.bounds.x + f64::from(run.text.character_positions[at]);
        let drawn = screen.named("Name").bounds.x + widget(&screen).caret_x();
        assert!((told - drawn).abs() < 1e-3, "{at}: {told} {drawn}");
        screen.key(Key::ArrowRight, PLAIN);
    }
}

#[test]
fn what_a_client_selects_is_what_typing_replaces() {
    let (mut screen, id, changes, _) = focused(field().with_text("one two three"));
    assert!(screen.act(id, select(4, 7)));
    assert_eq!(screen.selection(id), (4, 7));
    assert!(changes.borrow().is_empty());
    screen.type_text("2");
    assert_eq!(screen.text(id), "one 2 three");
    // Out of the text, or in a character: refused.
    assert!(!screen.act(id, select(0, 99)));
    assert_eq!(screen.selection(id), (5, 5));
}

#[test]
fn setting_the_text_is_one_edit() {
    let _windows = override_platform_for_thread(Platform::Windows);
    let cell = Rc::new(RefCell::new("one".to_owned()));
    let (mut screen, id, changes, commits) = focused(field().with_text_cell(Rc::clone(&cell)));
    screen.key(Key::End, PLAIN);
    screen.type_text("!");
    assert!(screen.act(id, set("two words")));
    assert_eq!(screen.text(id), "two words");
    assert_eq!(screen.selection(id), (9, 9));
    assert_eq!(*changes.borrow(), ["one!", "two words"]);
    assert_eq!(*cell.borrow(), "two words");
    assert!(commits.borrow().is_empty(), "it can still be edited");
    screen.key(Key::Char('z'), CTRL);
    assert_eq!(screen.text(id), "one!", "one step, apart from the typing");
    screen.key(Key::Char('z'), CTRL);
    assert_eq!(screen.text(id), "one");
    screen.key(Key::Char('y'), CTRL);
    screen.key(Key::Char('y'), CTRL);
    screen.key(Key::Enter, PLAIN);
    assert_eq!(*commits.borrow(), ["two words"]);
    // Nothing is a text too.
    assert!(screen.act(id, set("")));
    assert_eq!(screen.text(id), "");
    assert_eq!(changes.borrow().last().map(String::as_str), Some(""));
    let told = changes.borrow().len();
    assert!(screen.act(id, set("")));
    assert_eq!(changes.borrow().len(), told, "it was empty");
}

#[test]
fn a_text_set_without_the_focus_is_a_finished_edit() {
    let (mut screen, id, changes, commits) = screen_of(field().with_text("one"));
    assert!(screen.act(id, set("two")));
    assert_eq!(*changes.borrow(), ["two"]);
    assert_eq!(*commits.borrow(), ["two"]);
    assert!(!screen.app.has_focus());
    // Passing through it later commits nothing again.
    screen.key(Key::Tab, PLAIN);
    screen.blur();
    screen.frame();
    assert_eq!(*commits.borrow(), ["two"]);
}

#[test]
fn enter_is_not_pressed_by_setting_the_text() {
    let (entered, mut enter) = counter();
    let (mut screen, id, ..) = focused(field().on_enter(move |_| enter()));
    assert!(screen.act(id, set("a\nb")));
    assert_eq!(entered.get(), 0);
    // A break stays, as in a pasted text, and ends a line of the client's.
    assert_eq!(screen.text(id), "a\nb");
    let runs = screen.role(AccessRole::TextInput).text.expect("text").runs;
    assert_eq!(runs.len(), 2);
}

#[test]
fn the_filters_judge_a_text_a_client_sets() {
    let _windows = override_platform_for_thread(Platform::Windows);
    let digits = field()
        .with_text("12")
        .with_char_filter(|c| c.is_ascii_digit())
        .with_text_filter(|_, whole| whole.len() <= 3);
    let (mut screen, id, changes, _) = focused(digits);
    assert!(screen.act(id, select(1, 0)));
    for refused in ["1234", "abc"] {
        assert!(!screen.act(id, set(refused)), "{refused}");
        assert_eq!(
            (screen.text(id).as_str(), screen.selection(id)),
            ("12", (1, 0))
        );
    }
    assert!(changes.borrow().is_empty());
    screen.key(Key::Char('z'), CTRL);
    assert_eq!(screen.text(id), "12", "nothing was done");
    assert!(screen.act(id, set("4-5-6")), "as a paste, by what is left");
    assert_eq!(screen.text(id), "456");
}

#[test]
fn a_read_only_field_is_read_and_selected_in() {
    let (mut screen, id, changes, _) = focused(field().with_text("fixed").with_read_only(true));
    let node = screen.role(AccessRole::TextInput).node;
    assert!(node.read_only && !node.actions.contains(&AccessActionKind::SetText));
    assert!(!screen.act(id, set("other")));
    assert!(screen.act(id, select(0, 2)));
    assert_eq!(screen.selection(id), (0, 2));
    assert_eq!(screen.text(id), "fixed");
    assert!(changes.borrow().is_empty());
}

#[test]
fn a_disabled_field_is_only_read() {
    let (mut screen, id, ..) = screen_of(field().with_text("grey").with_enabled(false));
    let node = screen.role(AccessRole::TextInput);
    assert!(node.node.disabled && node.node.actions.is_empty() && !node.focusable);
    assert!(!screen.act(id, set("other")));
    assert!(!screen.act(id, select(0, 1)));
    assert_eq!(screen.text(id), "grey");
}

#[test]
fn a_long_text_scrolls_to_the_caret_a_client_sets() {
    let long = "0123456789".repeat(20);
    let (mut screen, id, ..) = focused(field().with_text(long.clone()));
    let run = screen.role(AccessRole::TextInput).text.expect("text").runs[0];
    let at = screen.named("Name").bounds;
    let start = |s: &Screen| s.tree.text_run(id, run).expect("told").bounds.x;
    let shaped = Rc::clone(&screen.tree.text_run(id, run).expect("told").text);
    assert!(screen.act(id, select(0, 0)));
    let unscrolled = start(&screen);
    assert!(unscrolled >= at.x);
    assert!(screen.act(id, select(3, long.len())));
    let end = start(&screen) + screen.tree.text_run(id, run).expect("told").bounds.width;
    assert!(start(&screen) < unscrolled);
    assert!(end <= at.x + at.width + 0.01, "{end} {at:?}");
    // Scrolling only moves what was measured.
    let now = &screen.tree.text_run(id, run).expect("told").text;
    assert!(Rc::ptr_eq(now, &shaped));
}

#[test]
fn a_caret_blink_sends_nothing_and_a_client_restarts_it() {
    let _clock = crate::clock::scoped_virtual(None);
    let (mut screen, id, ..) = focused(field().with_text("still"));
    crate::clock::advance(std::time::Duration::from_millis(700));
    assert!(widget(&screen).needs_draw(), "the caret goes out");
    screen.painted_frame();
    crate::clock::advance(std::time::Duration::from_millis(500));
    screen.app.layout(VIEW);
    let update = screen.tree.update(&screen.app, "Test");
    assert!(update.is_empty(), "{update:?}");
    crate::clock::advance(std::time::Duration::from_millis(400));
    assert!(screen.act(id, select(2, 2)));
    screen.painted_frame();
    let next = widget(&screen).next_draw_deadline().expect("blinks");
    assert_eq!(
        next - crate::clock::now(),
        std::time::Duration::from_millis(500)
    );
}

#[test]
fn a_composition_is_told_as_it_is_shown() {
    let (mut screen, id, changes, _) = focused(field().with_text("ab cd"));
    assert!(screen.act(id, select(3, 5)));
    screen.app.on_ime_preedit("にほ", Some((3, 3)));
    screen.frame();
    assert_eq!(screen.text(id), "ab にほ");
    assert_eq!(screen.selection(id), (4, 4), "where its caret is drawn");
    assert!(!screen.act(id, select(0, 1)));
    assert_eq!(screen.text(id), "ab にほ");
    screen.app.on_ime_preedit("", None);
    screen.frame();
    assert_eq!(
        (screen.text(id).as_str(), screen.selection(id)),
        ("ab cd", (3, 5))
    );
    assert!(changes.borrow().is_empty());
}

#[test]
fn setting_the_text_ends_a_composition_first() {
    let _windows = override_platform_for_thread(Platform::Windows);
    let (mut screen, id, changes, _) =
        focused(field().with_text("ab").with_text_filter(|_, t| t != "no"));
    screen.app.on_ime_preedit("にほ", None);
    screen.frame();
    assert!(!screen.act(id, set("no")));
    assert_eq!(screen.text(id), "abにほ", "refused, it goes on");
    assert!(screen.act(id, set("new")));
    assert_eq!(screen.text(id), "new");
    assert_eq!(*changes.borrow(), ["new"]);
    screen.key(Key::Char('z'), CTRL);
    assert_eq!(screen.text(id), "ab", "it was never in the text");
}

#[test]
fn a_request_ends_the_drag_of_the_mouse() {
    let (left, mods) = (MouseButton::Left, PLAIN);
    for by_word in [false, true] {
        for replaced in [false, true] {
            let (mut screen, id, ..) = focused(field().with_text("one two three"));
            let run = screen.role(AccessRole::TextInput).text.expect("text").runs[0];
            let run = screen.tree.text_run(id, run).expect("told").clone();
            let x = |at: usize| run.bounds.x + f64::from(run.text.character_positions[at]);
            let y = run.bounds.center().y;
            if by_word {
                screen.app.on_mouse_down(x(5) + 1.0, y, left, mods);
                screen.app.on_mouse_up(x(5) + 1.0, y, left, mods);
            }
            screen.app.on_mouse_down(x(5) + 1.0, y, left, mods);
            let text = if replaced { "ab" } else { "one two three" };
            if replaced {
                assert!(screen.act(id, set(text)));
                screen.app.on_mouse_move(x(9), y);
                screen.frame();
                assert_eq!(screen.selection(id), (2, 2), "word {by_word}");
            }
            assert!(screen.act(id, select(1, 2)));
            screen.app.on_mouse_move(x(4), y);
            screen.frame();
            assert_eq!(screen.selection(id), (1, 2), "word {by_word}");
            screen.app.on_mouse_up(x(4), y, left, mods);
            screen.type_text("x");
            assert_eq!(screen.text(id), format!("{}x{}", &text[..1], &text[2..]));
        }
    }
}

/// The release would select all, as the click gave the field the focus.
#[test]
fn a_request_during_the_click_that_focuses_a_field_stands() {
    let (left, mods) = (MouseButton::Left, PLAIN);
    let (mut screen, id, ..) =
        screen_of(field().with_text("one two").with_select_all_on_focus(true));
    let at = screen.named("Name").bounds.center();
    screen.app.on_mouse_down(at.x, at.y, left, mods);
    assert!(screen.act(id, select(1, 1)));
    screen.app.on_mouse_up(at.x, at.y, left, mods);
    screen.frame();
    assert_eq!(screen.selection(id), (1, 1));
}
