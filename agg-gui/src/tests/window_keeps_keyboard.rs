//! `Window::with_keeps_focus_on_press`: a press on the window's own frame (its
//! title bar and the buttons there, its resize edges) leaves keyboard focus
//! where it was, in the window or outside it, driven through the real `App`
//! pointer path. Off, as it is by default, such a press clears focus like a
//! press on anything else that takes none.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use super::*;
use crate::event::{Key, Modifiers, MouseButton};
use crate::geometry::{Point, Rect};
use crate::text::Font;
use crate::widgets::window::Window;
use crate::Stack;

const VP: Size = Size::new(600.0, 400.0);
const START: Rect = Rect::new(200.0, 100.0, 300.0, 200.0);

/// A text field beside a window holding another one.
struct Desk {
    app: App,
    beside: Rc<RefCell<String>>,
    inside: Rc<RefCell<String>>,
    button_clicks: Rc<Cell<u32>>,
    closed: Rc<Cell<bool>>,
}

impl Desk {
    fn new(keeps: Option<bool>) -> Self {
        let font = Arc::new(Font::from_slice(TEST_FONT).expect("test font"));
        let texts = [(); 2].map(|()| Rc::new(RefCell::new(String::new())));
        let field = |text: &Rc<RefCell<String>>| {
            let text = Rc::clone(text);
            TextField::new(Arc::clone(&font)).on_change(move |now| *text.borrow_mut() = now.into())
        };
        let button_clicks = Rc::new(Cell::new(0));
        let clicks = Rc::clone(&button_clicks);
        let button = Button::new("T", Arc::clone(&font))
            .with_font_size(11.0)
            .with_compact()
            .on_click(move || clicks.set(clicks.get() + 1));
        let closed = Rc::new(Cell::new(false));
        let close = Rc::clone(&closed);
        let content = FlexColumn::new().add(Box::new(field(&texts[1])));
        let mut window = Window::new("Tools", Arc::clone(&font), Box::new(content))
            .with_bounds(START)
            // two quick presses on the title bar stay two presses
            .with_maximizable(false)
            .with_title_bar_button(Box::new(button))
            .on_close(move |_| close.set(true));
        if let Some(keeps) = keeps {
            window = window.with_keeps_focus_on_press(keeps);
        }
        let beside = FlexColumn::new().add(Box::new(field(&texts[0])));
        let mut app = App::new(Box::new(
            Stack::new().add(Box::new(beside)).add(Box::new(window)),
        ));
        app.layout(VP);
        let [beside, inside] = texts;
        Desk {
            app,
            beside,
            inside,
            button_clicks,
            closed,
        }
    }

    fn window(&self) -> &Window {
        self.app.root().children()[1]
            .as_any()
            .and_then(|any| any.downcast_ref::<Window>())
            .expect("the window")
    }

    /// A left press at `from`, a drag to `to` and the release there.
    fn drag(&mut self, from: Point, to: Point) {
        let (left, none) = (MouseButton::Left, Modifiers::default());
        self.app.on_mouse_move(from.x, VP.height - from.y);
        self.app
            .on_mouse_down(from.x, VP.height - from.y, left, none);
        self.app.layout(VP);
        self.app.on_mouse_move(to.x, VP.height - to.y);
        self.app.on_mouse_up(to.x, VP.height - to.y, left, none);
        self.app.layout(VP);
    }

    fn click(&mut self, at: Point) {
        self.drag(at, at);
    }

    /// Clicks the field beside the window, or the one in it, at its top left.
    fn focus_field(&mut self, inside: bool) {
        let b = self.window().bounds();
        let at = if inside {
            Point::new(b.x + 20.0, b.y + b.height - 40.0)
        } else {
            Point::new(20.0, VP.height - 10.0)
        };
        self.click(at);
        assert_eq!(self.app.focused_widget_type_name(), Some("TextField"));
    }

    /// Types "a": the texts of the field beside the window and the one in it.
    fn type_a(&mut self) -> (String, String) {
        self.app.on_key_down(Key::Char('a'), Modifiers::default());
        let texts = (self.beside.borrow().clone(), self.inside.borrow().clone());
        self.beside.borrow_mut().clear();
        self.inside.borrow_mut().clear();
        texts
    }
}

/// A place on the title bar with no button.
fn title_bar(desk: &Desk) -> Point {
    let b = desk.window().bounds();
    Point::new(b.x + 100.0, b.y + b.height - 14.0)
}

#[test]
fn a_press_on_the_frame_leaves_the_keyboard_where_it_was() {
    for inside in [false, true] {
        let mut desk = Desk::new(Some(true));
        desk.focus_field(inside);
        let focused = desk.app.focused_path().map(<[usize]>::to_vec);
        let expected = if inside { ("", "a") } else { ("a", "") };
        let expected = (expected.0.to_string(), expected.1.to_string());

        let at = title_bar(&desk);
        desk.click(at);
        assert_eq!(desk.app.focused_path(), focused.as_deref(), "a click");

        desk.drag(at, Point::new(at.x - 30.0, at.y + 20.0));
        let moved = desk.window().bounds();
        assert_eq!((moved.x, moved.y), (START.x - 30.0, START.y + 20.0));
        assert_eq!(desk.app.focused_path(), focused.as_deref(), "a move");

        let edge = Point::new(moved.x + moved.width - 2.0, moved.y + 80.0);
        desk.drag(edge, Point::new(edge.x + 40.0, edge.y));
        assert!(desk.window().bounds().width > START.width);
        assert_eq!(desk.app.focused_path(), focused.as_deref(), "a resize");

        let b = desk.window().bounds();
        let button = desk.window().title_bar_button_rect(0).expect("a button");
        desk.click(Point::new(
            b.x + button.x + button.width / 2.0,
            b.y + button.y + button.height / 2.0,
        ));
        assert_eq!(desk.button_clicks.get(), 1);
        assert_eq!(desk.app.focused_path(), focused.as_deref(), "a button");

        assert_eq!(desk.type_a(), expected, "a key still reaches the field");
    }
}

/// The frame only leaves focus alone: it brings none to a window when nobody
/// had it, and a field in the window takes it from one outside as ever.
#[test]
fn a_press_on_the_frame_gives_the_keyboard_to_nobody() {
    let mut desk = Desk::new(Some(true));
    let at = title_bar(&desk);
    desk.click(at);
    assert_eq!(desk.app.focused_path(), None);

    desk.focus_field(false);
    desk.focus_field(true);
    assert_eq!(desk.type_a(), (String::new(), "a".to_string()));
}

#[test]
fn the_close_button_still_closes_the_window() {
    let mut desk = Desk::new(Some(true));
    desk.focus_field(false);
    let b = desk.window().bounds();
    desk.click(Point::new(b.x + b.width - 14.0, b.y + b.height - 14.0));
    assert!(desk.closed.get());
    assert_eq!(desk.type_a(), ("a".to_string(), String::new()));
}

#[test]
fn without_the_option_a_press_on_the_frame_clears_focus() {
    for keeps in [None, Some(false)] {
        for inside in [false, true] {
            let mut desk = Desk::new(keeps);
            desk.focus_field(inside);
            let at = title_bar(&desk);
            desk.click(at);
            assert_eq!(desk.app.focused_path(), None, "{keeps:?}");
            assert_eq!(desk.type_a(), (String::new(), String::new()));
        }
    }
}
