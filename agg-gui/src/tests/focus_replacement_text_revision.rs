//! A rebuilt `TextArea` carries on with the caret and selection of the one
//! it replaced, as a rebuilt `TextField` does
//! (`focus_replacement_keeps_selection.rs`), now that `App` remembers a text
//! area's text by its [`TextRevision`](crate::TextRevision) instead of a copy
//! (`widget/app/focus_change.rs`): on the same shared buffer, on another
//! buffer holding the same text, and not on one holding other text. Also,
//! remembering the text after each key copies nothing, and focusing a text
//! widget copies its text only for an on-screen keyboard that is on.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use crate::widgets::text_field_core::TextEditState;
use crate::{
    App, DrawCtx, Event, EventResult, Font, Key, Modifiers, Rect, Size, TextArea, TextRevision,
    Widget,
};

use super::TEST_FONT;

const SIZE: Size = Size {
    width: 400.0,
    height: 200.0,
};

fn buffer(text: &str) -> Rc<RefCell<TextEditState>> {
    Rc::new(RefCell::new(TextEditState {
        text: text.to_string(),
        ..TextEditState::default()
    }))
}

fn area(edit: &Rc<RefCell<TextEditState>>) -> Box<dyn Widget> {
    let font = Arc::new(Font::from_slice(TEST_FONT).expect("font"));
    Box::new(TextArea::new(font).with_edit_state(Rc::clone(edit)))
}

fn type_text(app: &mut App, s: &str) {
    for c in s.chars() {
        app.on_key_down(Key::Char(c), Modifiers::default());
    }
}

/// A container giving its one child its whole size, so the app can swap
/// the child.
struct Holder {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
}

impl Widget for Holder {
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
        for child in &mut self.children {
            child.layout(available);
            child.set_bounds(Rect::new(0.0, 0.0, available.width, available.height));
        }
        available
    }
    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _event: &Event) -> EventResult {
        EventResult::Ignored
    }
}

/// An app whose only widget is an area on `edit`, focused, the caret moved
/// to the start of "bob" and "bob" typed there.
fn typed_app(edit: &Rc<RefCell<TextEditState>>) -> App {
    let mut app = App::new(Box::new(Holder {
        bounds: Rect::default(),
        children: vec![area(edit)],
    }));
    app.layout(SIZE);
    app.on_key_down(Key::Tab, Modifiers::default());
    assert!(app.focused_path().is_some(), "the area takes focus");
    app.on_key_down(Key::Home, Modifiers::default());
    type_text(&mut app, "bob");
    app
}

#[test]
fn an_area_rebuilt_on_the_same_buffer_keeps_the_caret() {
    let edit = buffer(" tail");
    let mut app = typed_app(&edit);
    app.root_mut().children_mut()[0] = area(&edit);
    app.layout(SIZE);
    type_text(&mut app, "x");
    assert_eq!(edit.borrow().text, "bobx tail");
}

#[test]
fn an_area_rebuilt_on_another_buffer_with_the_same_text_keeps_the_caret() {
    let edit = buffer(" tail");
    let mut app = typed_app(&edit);
    let copy = buffer(&edit.borrow().text);
    app.root_mut().children_mut()[0] = area(&copy);
    app.layout(SIZE);
    type_text(&mut app, "x");
    assert_eq!(copy.borrow().text, "bobx tail");
}

#[test]
fn an_area_rebuilt_showing_other_text_keeps_its_own_caret() {
    let edit = buffer(" tail");
    let mut app = typed_app(&edit);
    let other = buffer("other");
    app.root_mut().children_mut()[0] = area(&other);
    app.layout(SIZE);
    type_text(&mut app, "x");
    assert_ne!(
        other.borrow().text,
        "bobxer",
        "the old caret (after \"bob\") is not carried to other text"
    );
}

/// A widget on a shared buffer that hands out a revision and counts how
/// often its text is copied.
struct Counting {
    bounds: Rect,
    edit: Rc<RefCell<TextEditState>>,
    copies: Rc<Cell<usize>>,
    children: Vec<Box<dyn Widget>>,
}

impl Widget for Counting {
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
        available
    }
    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}
    fn is_focusable(&self) -> bool {
        true
    }
    fn on_event(&mut self, event: &Event) -> EventResult {
        if let Event::KeyDown {
            key: Key::Char(c), ..
        } = event
        {
            let mut st = self.edit.borrow_mut();
            st.text.push(*c);
            st.note_text_change();
            return EventResult::Consumed;
        }
        EventResult::Ignored
    }
    fn text_input_value(&self) -> Option<String> {
        self.copies.set(self.copies.get() + 1);
        Some(self.edit.borrow().text.clone())
    }
    fn text_input_revision(&self) -> Option<TextRevision> {
        Some(TextRevision::new(Rc::clone(&self.edit)))
    }
    fn text_selection(&self) -> Option<crate::TextSelection> {
        let len = self.edit.borrow().text.len();
        Some(crate::TextSelection::new(len, len))
    }
}

#[test]
fn remembering_the_text_after_each_key_copies_nothing() {
    let copies = Rc::new(Cell::new(0));
    let mut app = App::new(Box::new(Counting {
        bounds: Rect::default(),
        edit: buffer(""),
        copies: Rc::clone(&copies),
        children: Vec::new(),
    }));
    app.layout(SIZE);
    app.on_key_down(Key::Tab, Modifiers::default());
    assert!(app.focused_path().is_some());
    let before = copies.get();
    type_text(&mut app, "many keys");
    assert_eq!(copies.get(), before, "no key copied the text");
}

#[test]
fn focusing_a_text_widget_copies_nothing_while_the_on_screen_keyboard_is_off() {
    // The text only feeds the on-screen keyboard's sentence-start guess:
    // with the keyboard off, focusing a 100 MB editor must not copy it.
    crate::widgets::on_screen_keyboard::set_enabled(false);
    let copies = Rc::new(Cell::new(0));
    let mut app = App::new(Box::new(Counting {
        bounds: Rect::default(),
        edit: buffer("a large text"),
        copies: Rc::clone(&copies),
        children: Vec::new(),
    }));
    app.layout(SIZE);
    app.on_key_down(Key::Tab, Modifiers::default());
    assert!(app.focused_path().is_some());
    app.layout(SIZE);
    assert_eq!(copies.get(), 0, "focusing copied the text");
}
