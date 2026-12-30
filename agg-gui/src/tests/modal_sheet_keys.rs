//! Keys nothing focused took, under a showing [`ModalSheet`]: the sheet
//! offers them to its own content's `on_unconsumed_key` (a dialog page's
//! F5) before its default / cancel actions, and nothing behind the sheet
//! hears them; a passthrough sheet leaves the offer to the app's tree-wide
//! pass, so its content hears a key once. A field that puts back typed text
//! on Escape still passes the key on, so one Escape closes the sheet.

use super::*;
use crate::widgets::ModalSheet;
use crate::{DrawCtx, Event, EventResult, Rect, Stack};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use crate::text::Font;

fn font() -> Arc<Font> {
    Arc::new(Font::from_slice(TEST_FONT).unwrap())
}

/// A widget that records every key offered to its `on_unconsumed_key` and
/// takes the one it is told to take.
struct KeyListener {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    heard: Rc<RefCell<Vec<Key>>>,
    takes: Option<Key>,
}

impl KeyListener {
    fn new(heard: &Rc<RefCell<Vec<Key>>>, takes: Option<Key>) -> Self {
        Self {
            bounds: Rect::default(),
            children: Vec::new(),
            heard: Rc::clone(heard),
            takes,
        }
    }

    /// The listener holding `child`, as a page holds its fields.
    fn holding(mut self, child: Box<dyn Widget>) -> Self {
        self.children.push(child);
        self
    }
}

impl Widget for KeyListener {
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
            let size = child.layout(Size::new(available.width, 30.0));
            child.set_bounds(Rect::new(0.0, 0.0, size.width, size.height));
        }
        available
    }
    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _event: &Event) -> EventResult {
        EventResult::Ignored
    }
    fn on_unconsumed_key(&mut self, key: &Key, _modifiers: Modifiers) -> EventResult {
        self.heard.borrow_mut().push(key.clone());
        if self.takes.as_ref() == Some(key) {
            EventResult::Consumed
        } else {
            EventResult::Ignored
        }
    }
}

/// What the app behind the sheet heard: its own unconsumed-key listener and
/// the global key handler.
struct Behind {
    heard: Rc<RefCell<Vec<Key>>>,
    global: Rc<RefCell<Vec<Key>>>,
}

/// `Stack[ a listener behind, sheet ]`, laid out, with a global key handler.
fn app_with(sheet: ModalSheet) -> (App, Behind) {
    let behind = Behind {
        heard: Rc::new(RefCell::new(Vec::new())),
        global: Rc::new(RefCell::new(Vec::new())),
    };
    let stack = Stack::new()
        .add(Box::new(KeyListener::new(&behind.heard, None)))
        .add(Box::new(sheet));
    let mut app = App::new(Box::new(stack));
    let sink = Rc::clone(&behind.global);
    app.set_global_key_handler(move |key, _| {
        sink.borrow_mut().push(key);
        true
    });
    app.layout(Size::new(400.0, 400.0));
    (app, behind)
}

fn press(app: &mut App, key: Key) {
    app.on_key_down(key, Modifiers::default());
}

#[test]
fn a_sheets_content_hears_a_key_with_nothing_focused_and_nothing_behind_does() {
    let heard = Rc::new(RefCell::new(Vec::new()));
    let visible = Rc::new(Cell::new(true));
    let sheet = ModalSheet::new(
        Rc::clone(&visible),
        Box::new(KeyListener::new(&heard, None)),
    );
    let (mut app, behind) = app_with(sheet);
    assert!(app.focused_widget_type_name().is_none());

    press(&mut app, Key::F(5));
    press(&mut app, Key::Char('x'));
    assert_eq!(*heard.borrow(), vec![Key::F(5), Key::Char('x')]);
    assert!(behind.heard.borrow().is_empty(), "nothing behind hears it");
    assert!(behind.global.borrow().is_empty(), "nor the global handler");
    assert!(visible.get());
}

#[test]
fn a_sheets_content_hears_a_key_its_focused_field_left_alone() {
    let heard = Rc::new(RefCell::new(Vec::new()));
    let field = TextField::new(font()).with_focus_id(41);
    let page = KeyListener::new(&heard, None).holding(Box::new(field));
    let sheet = ModalSheet::new(Rc::new(Cell::new(true)), Box::new(page));
    let (mut app, behind) = app_with(sheet);
    crate::focus::request_focus(41);
    app.layout(Size::new(400.0, 400.0));
    assert_eq!(app.focused_widget_type_name(), Some("TextField"));

    press(&mut app, Key::F(5));
    assert_eq!(*heard.borrow(), vec![Key::F(5)], "offered once");
    assert!(behind.heard.borrow().is_empty());
    assert!(behind.global.borrow().is_empty());
}

#[test]
fn a_key_the_content_takes_comes_before_the_sheets_escape() {
    let heard = Rc::new(RefCell::new(Vec::new()));
    let visible = Rc::new(Cell::new(true));
    let sheet = ModalSheet::new(
        Rc::clone(&visible),
        Box::new(KeyListener::new(&heard, Some(Key::Escape))),
    );
    let (mut app, behind) = app_with(sheet);

    press(&mut app, Key::Escape);
    assert_eq!(*heard.borrow(), vec![Key::Escape]);
    assert!(visible.get(), "the content took Escape: the sheet stays");
    assert!(behind.global.borrow().is_empty());
}

#[test]
fn escape_the_content_leaves_alone_still_closes_the_sheet() {
    let heard = Rc::new(RefCell::new(Vec::new()));
    let visible = Rc::new(Cell::new(true));
    let sheet = ModalSheet::new(
        Rc::clone(&visible),
        Box::new(KeyListener::new(&heard, None)),
    );
    let (mut app, behind) = app_with(sheet);

    press(&mut app, Key::Escape);
    assert_eq!(*heard.borrow(), vec![Key::Escape]);
    assert!(!visible.get(), "closed");
    assert!(behind.heard.borrow().is_empty());
    assert!(behind.global.borrow().is_empty());
}

/// Typing in the sheet's field and pressing Escape once still closes the
/// sheet: the field puts its text back and passes the key on.
#[test]
fn one_escape_after_typing_in_a_field_closes_the_sheet() {
    let heard = Rc::new(RefCell::new(Vec::new()));
    let visible = Rc::new(Cell::new(true));
    let text = Rc::new(RefCell::new(String::new()));
    let field = TextField::new(font())
        .with_focus_id(42)
        .with_text_cell(Rc::clone(&text));
    let page = KeyListener::new(&heard, None).holding(Box::new(field));
    let sheet = ModalSheet::new(Rc::clone(&visible), Box::new(page));
    let (mut app, behind) = app_with(sheet);
    crate::focus::request_focus(42);
    app.layout(Size::new(400.0, 400.0));
    assert_eq!(app.focused_widget_type_name(), Some("TextField"));

    press(&mut app, Key::Char('x'));
    assert_eq!(*text.borrow(), "x");
    press(&mut app, Key::Escape);
    assert_eq!(*text.borrow(), "", "the typing was put back");
    assert!(!visible.get(), "one Escape closed the sheet");
    assert!(behind.heard.borrow().is_empty());
    assert!(behind.global.borrow().is_empty());
}

#[test]
fn a_passthrough_sheets_content_hears_a_key_once_and_the_app_behind_hears_it() {
    let heard = Rc::new(RefCell::new(Vec::new()));
    let sheet = ModalSheet::new(
        Rc::new(Cell::new(true)),
        Box::new(KeyListener::new(&heard, None)),
    )
    .with_key_passthrough(true);
    let (mut app, behind) = app_with(sheet);

    press(&mut app, Key::F(5));
    assert_eq!(*heard.borrow(), vec![Key::F(5)], "offered once");
    assert_eq!(*behind.heard.borrow(), vec![Key::F(5)]);
    assert_eq!(*behind.global.borrow(), vec![Key::F(5)]);
}

/// Under a showing sheet nothing behind it hears keys, so the global handler
/// is not offered Ctrl+Tab either: it traverses focus as always.
#[test]
fn a_sheet_keeps_ctrl_tab_from_the_global_handler() {
    let heard = Rc::new(RefCell::new(Vec::new()));
    let sheet = ModalSheet::new(
        Rc::new(Cell::new(true)),
        Box::new(KeyListener::new(&heard, None)),
    );
    let (mut app, behind) = app_with(sheet);

    let ctrl = Modifiers {
        ctrl: true,
        ..Default::default()
    };
    app.on_key_down(Key::Tab, ctrl);
    assert!(
        behind.global.borrow().is_empty(),
        "the global handler is not offered it"
    );
    assert!(heard.borrow().is_empty(), "nor is the sheet's content");
}

/// Tab moves between a showing sheet's own widgets and wraps at its last one:
/// the sheet does not swallow it, and nothing behind the sheet gets focus.
/// Ctrl+Tab, which skips the widgets, stays inside too.
#[test]
fn tab_goes_round_the_sheets_own_fields() {
    use crate::widgets::TextField;
    use crate::FlexColumn;

    for ctrl in [false, true] {
        let texts: Vec<Rc<RefCell<String>>> = (0..3).map(|_| Rc::default()).collect();
        let field = |i: usize| -> Box<dyn Widget> {
            let field = TextField::new(font()).with_text_cell(Rc::clone(&texts[i]));
            Box::new(field.with_focus_id(50 + i as u64))
        };
        let content = FlexColumn::new().add(field(1)).add(field(2));
        let sheet = ModalSheet::new(Rc::new(Cell::new(true)), Box::new(content));
        let root = Stack::new().add(field(0)).add(Box::new(sheet));
        let mut app = App::new(Box::new(root));
        crate::focus::request_focus(51);
        app.layout(Size::new(400.0, 300.0));

        let tab = |app: &mut App, shift: bool| {
            let mods = Modifiers {
                ctrl,
                shift,
                ..Default::default()
            };
            app.on_key_down(Key::Tab, mods);
            app.layout(Size::new(400.0, 300.0));
        };
        for key in ['a', 'b', 'c'] {
            app.on_key_down(Key::Char(key), Modifiers::default());
            tab(&mut app, false);
        }
        tab(&mut app, true);
        app.on_key_down(Key::Char('d'), Modifiers::default());
        app.layout(Size::new(400.0, 300.0));

        let said: Vec<String> = texts.iter().map(|t| t.borrow().clone()).collect();
        assert_eq!(said, ["", "acd", "b"], "ctrl: {ctrl}");
    }
}
