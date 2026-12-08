//! A text field the app rebuilds while it has focus carries on with the
//! caret and selection the user had (`widget/app/focus_change.rs`).
//!
//! To the user the rebuilt field is the same field: typing "bob@" into an
//! address field that the app re-creates mid-typing must leave the next key
//! after the "@", not wipe the text by selecting it all (a field with
//! `select_all_on_focus`) or jump the caret to the start (a new field's
//! caret). Focus that moves to a field (Tab, a click) still selects all,
//! and so does a rebuilt field showing other text (a different record now
//! stands at the focused place).

use crate::{
    App, DrawCtx, Event, EventResult, Font, Key, Modifiers, MouseButton, Rect, Size, TextField,
    Widget,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use super::TEST_FONT;

const SIZE: Size = Size {
    width: 400.0,
    height: 40.0,
};

type Text = Rc<RefCell<String>>;

/// A container laying its children out side by side.
struct Row {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
}

impl Widget for Row {
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, b: Rect) {
        self.bounds = b;
    }
    fn children(&self) -> &[Box<dyn Widget>] {
        &self.children
    }
    fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
        &mut self.children
    }
    fn layout(&mut self, available: Size) -> Size {
        let w = available.width / self.children.len().max(1) as f64;
        for (i, child) in self.children.iter_mut().enumerate() {
            child.layout(Size::new(w, available.height));
            child.set_bounds(Rect::new(i as f64 * w, 0.0, w, available.height));
        }
        available
    }
    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _event: &Event) -> EventResult {
        EventResult::Ignored
    }
}

fn field(cell: &Text, select_all: bool) -> Box<dyn Widget> {
    let font = Arc::new(Font::from_slice(TEST_FONT).expect("font"));
    Box::new(
        TextField::new(font)
            .with_text_cell(Rc::clone(cell))
            .with_select_all_on_focus(select_all),
    )
}

fn type_text(app: &mut App, s: &str) {
    for c in s.chars() {
        app.on_key_down(Key::Char(c), Modifiers::default());
    }
}

fn key(app: &mut App, key: Key) {
    app.on_key_down(key, Modifiers::default());
}

/// A field (and a second one to Tab from) with the first focused by Tab.
fn focused_field(cell: &Text, select_all: bool) -> App {
    let other = Rc::new(RefCell::new(String::new()));
    let root = Row {
        bounds: Rect::default(),
        children: vec![field(cell, select_all), field(&other, false)],
    };
    let mut app = App::new(Box::new(root));
    app.layout(SIZE);
    key(&mut app, Key::Tab);
    assert_eq!(app.focused_path(), Some(&[0usize][..]));
    app
}

/// Typing "bob@", the app rebuilds the field, then "x": the rebuilt field
/// takes the key after the "@".
fn rebuilt_mid_typing_keeps_caret(select_all: bool) {
    let cell = Rc::new(RefCell::new(String::new()));
    let mut app = focused_field(&cell, select_all);
    type_text(&mut app, "bob@");

    app.root_mut().children_mut()[0] = field(&cell, select_all);
    app.layout(SIZE);
    assert_eq!(app.focused_path(), Some(&[0usize][..]));
    type_text(&mut app, "x");

    assert_eq!(cell.borrow().as_str(), "bob@x");
}

#[test]
fn rebuilt_select_all_field_keeps_the_caret() {
    rebuilt_mid_typing_keeps_caret(true);
}

#[test]
fn rebuilt_plain_field_keeps_the_caret() {
    rebuilt_mid_typing_keeps_caret(false);
}

/// The caret inside the text and a selection both carry over, also when the
/// rebuild lands before the next layout (the key reaches the new field).
#[test]
fn rebuilt_field_keeps_a_mid_text_caret_and_a_selection() {
    let cell = Rc::new(RefCell::new(String::new()));
    let mut app = focused_field(&cell, true);
    type_text(&mut app, "bob");
    key(&mut app, Key::ArrowLeft);

    app.root_mut().children_mut()[0] = field(&cell, true);
    type_text(&mut app, "x");
    assert_eq!(cell.borrow().as_str(), "boxb");

    let shift = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    app.on_key_down(Key::ArrowLeft, shift);
    app.on_key_down(Key::ArrowLeft, shift);
    app.root_mut().children_mut()[0] = field(&cell, true);
    app.layout(SIZE);
    type_text(&mut app, "y");
    assert_eq!(
        cell.borrow().as_str(),
        "byb",
        "the selected \"ox\" is replaced"
    );
}

/// Focus moved by Tab onto a field with text still selects all of it.
#[test]
fn tab_into_select_all_field_still_selects_all() {
    let cell = Rc::new(RefCell::new(String::from("old")));
    let mut app = focused_field(&cell, true);
    type_text(&mut app, "new");
    assert_eq!(cell.borrow().as_str(), "new");
}

/// The rebuilt field shows other text (another record at the same place):
/// it is a different field to the user, so it selects all as focus arrives.
#[test]
fn rebuilt_field_with_other_text_selects_all() {
    let cell = Rc::new(RefCell::new(String::new()));
    let mut app = focused_field(&cell, true);
    type_text(&mut app, "bob@");

    let other = Rc::new(RefCell::new(String::from("alice")));
    app.root_mut().children_mut()[0] = field(&other, true);
    app.layout(SIZE);
    type_text(&mut app, "x");

    assert_eq!(other.borrow().as_str(), "x");
    assert_eq!(cell.borrow().as_str(), "bob@");
}

/// A click that focuses a select-all field selects its text as the button
/// comes up; a rebuild right after keeps that selection, not the caret the
/// press had placed, so the next key replaces the text.
#[test]
fn rebuilt_field_keeps_the_selection_a_click_made() {
    let cell = Rc::new(RefCell::new(String::from("hello")));
    let mut app = focused_field(&cell, true);
    key(&mut app, Key::Tab);
    assert_eq!(app.focused_path(), Some(&[1usize][..]));
    let (x, y) = (SIZE.width * 0.5 - 10.0, SIZE.height * 0.5);
    app.on_mouse_move(x, y);
    app.on_mouse_down(x, y, MouseButton::Left, Modifiers::default());
    app.on_mouse_up(x, y, MouseButton::Left, Modifiers::default());
    assert_eq!(app.focused_path(), Some(&[0usize][..]));

    app.root_mut().children_mut()[0] = field(&cell, true);
    app.layout(SIZE);
    type_text(&mut app, "x");

    assert_eq!(cell.borrow().as_str(), "x");
}

/// The app rebuilds a select-all field while the press that focused it is
/// still held: the rebuilt field selects all as a newly focused field does,
/// not the caret the held press placed, so after the release the next key
/// replaces the text.
#[test]
fn field_rebuilt_during_its_focusing_press_still_selects_all() {
    let cell = Rc::new(RefCell::new(String::from("hello")));
    let mut app = focused_field(&cell, true);
    key(&mut app, Key::Tab);
    assert_eq!(app.focused_path(), Some(&[1usize][..]));
    let (x, y) = (SIZE.width * 0.5 - 10.0, SIZE.height * 0.5);
    app.on_mouse_move(x, y);
    app.on_mouse_down(x, y, MouseButton::Left, Modifiers::default());
    assert_eq!(app.focused_path(), Some(&[0usize][..]));

    app.root_mut().children_mut()[0] = field(&cell, true);
    app.layout(SIZE);
    app.on_mouse_up(x, y, MouseButton::Left, Modifiers::default());
    type_text(&mut app, "x");

    assert_eq!(cell.borrow().as_str(), "x");
}

/// On a phone, the app rebuilds the field while a key on the on-screen
/// keyboard is held: the press that focused the field ended long ago, so
/// the rebuilt field keeps the caret after the typed text and the held key
/// types after it.
#[test]
fn field_rebuilt_while_a_keyboard_key_is_held_keeps_the_caret() {
    use super::on_screen_keyboard_strip::{
        center, frame, painted_keys, tapped_open, type_word, KeyboardOn, PHONE,
    };
    use crate::input_profile::InputProfile;
    use crate::widgets::on_screen_keyboard::KeyAction;

    let _kb = KeyboardOn::new(InputProfile::MobileAndroid);
    let cell = Rc::new(RefCell::new(String::new()));
    let phone_field = |cell: &Text| -> Box<dyn Widget> {
        Box::new(
            TextField::new(super::on_screen_keyboard_touch::font())
                .with_text_cell(Rc::clone(cell))
                .with_select_all_on_focus(true),
        )
    };
    let mut app = tapped_open(phone_field(&cell));
    type_word(&mut app, "bob");
    assert_eq!(cell.borrow().as_str(), "bob");

    let q = painted_keys()
        .into_iter()
        .find(|k| matches!(k.action, KeyAction::Char('q')))
        .expect("the keyboard has a q");
    let at = center(q.rect);
    let (x, y) = super::touch_pan_fixtures::screen(PHONE.height, at.x, at.y);
    app.on_mouse_down(x, y, MouseButton::Left, Modifiers::default());
    app.root_mut().children_mut()[0] = phone_field(&cell);
    frame(&mut app);
    app.on_mouse_up(x, y, MouseButton::Left, Modifiers::default());

    assert_eq!(cell.borrow().as_str(), "bobq");
}
