//! A rebuilt list whose new rows stand at the old rows' heap addresses, in
//! another order: focus, hover, capture and anchors stay with the place, and
//! don't go to the row that got the address.
//!
//! An app that drops a list and builds it again often gets the freed addresses
//! back in another order. Whether it does is up to the allocator, so
//! [`rebuild`] writes each new row into the box of an old one instead, which
//! leaves the tree as such a reuse does, every time. The rows have no
//! `WidgetBase`, as most widgets of an app don't; what is in them has one.
//!
//! The other half is what must go on working: a row that moves is followed,
//! also when part of it was made anew (`capture_reorder.rs` has rows that hold
//! nothing).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use crate::text::Font;
use crate::widgets::{Button, TextField};
use crate::{
    observe_events, under_mouse_state_of, App, DrawCtx, Event, EventResult, Key, Modifiers,
    MouseButton, Rect, Size, UnderMouseState, Widget, WidgetAnchor, WidgetBase, WidgetId,
};

const SIZE: Size = Size {
    width: 300.0,
    height: 250.0,
};
const ROW: f64 = 50.0;
const NONE: Modifiers = Modifiers {
    shift: false,
    ctrl: false,
    alt: false,
    meta: false,
};

/// Every order of five boxes that a list may get back turned by some places,
/// and the reverse, which an allocator that hands out the last freed gives.
fn orders() -> Vec<[usize; 5]> {
    let mut orders: Vec<_> = (1..5)
        .map(|by| std::array::from_fn(|n| (n + by) % 5))
        .collect();
    orders.push([4, 3, 2, 1, 0]);
    orders
}

/// A plain container without a `WidgetBase`, its children top down.
#[derive(Default)]
struct Plain {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
}

impl Plain {
    fn of(children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            children,
            ..Self::default()
        }
    }
}

impl Widget for Plain {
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
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
    fn layout(&mut self, available: Size) -> Size {
        let row = Size::new(available.width, ROW.min(available.height));
        let count = self.children.len() as f64;
        for (n, child) in self.children.iter_mut().enumerate() {
            child.layout(row);
            let y = available.height - ROW * (n as f64 + 1.0);
            child.set_bounds(Rect::new(0.0, y.max(0.0), row.width, row.height));
        }
        Size::new(available.width, available.height.min(ROW * count.max(1.0)))
    }
    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _event: &Event) -> EventResult {
        EventResult::Ignored
    }
}

type Log = Rc<RefCell<Vec<String>>>;

/// A focusable widget with a `WidgetBase` that logs `"<name> <event>"` for the
/// pointer's events.
struct Leaf {
    name: String,
    bounds: Rect,
    base: WidgetBase,
    log: Log,
    children: Vec<Box<dyn Widget>>,
    answers_with_its_childs_base: bool,
}

impl Widget for Leaf {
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
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
    fn widget_base(&self) -> Option<&WidgetBase> {
        match self.children.first() {
            Some(child) if self.answers_with_its_childs_base => child.widget_base(),
            _ => Some(&self.base),
        }
    }
    fn widget_base_mut(&mut self) -> Option<&mut WidgetBase> {
        Some(&mut self.base)
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn layout(&mut self, available: Size) -> Size {
        available
    }
    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}
    fn on_event(&mut self, event: &Event) -> EventResult {
        let kind = match event {
            Event::MouseDown { .. } => "down",
            Event::MouseUp { .. } => "up",
            Event::MouseEnter => "enter",
            Event::MouseLeave => "leave",
            Event::MouseMove { pos } if pos.x < 0.0 => "clear",
            _ => return EventResult::Ignored,
        };
        self.log.borrow_mut().push(format!("{} {kind}", self.name));
        EventResult::Consumed
    }
}

fn leaf(name: &str, log: &Log) -> Leaf {
    Leaf {
        name: name.to_owned(),
        bounds: Rect::default(),
        base: WidgetBase::new(),
        log: Rc::clone(log),
        children: Vec::new(),
        answers_with_its_childs_base: false,
    }
}

/// A row holding one leaf.
fn row(name: &str, log: &Log) -> Plain {
    Plain::of(vec![Box::new(leaf(name, log))])
}

fn rows(age: &str, log: &Log) -> Vec<Plain> {
    let name = |n| format!("{age} {n}");
    (0..5).map(|n| row(&name(n), log)).collect()
}

fn app_of(rows: Vec<Plain>) -> App {
    let boxed = |row| Box::new(row) as Box<dyn Widget>;
    let mut app = App::new(Box::new(Plain::of(rows.into_iter().map(boxed).collect())));
    app.layout(SIZE);
    app
}

/// Drops every child of the root and puts `new` there: row `n` at the address
/// the old row `order[n]` had.
fn rebuild<W: Widget + 'static>(app: &mut App, new: Vec<W>, order: &[usize]) {
    let children = app.root_mut().children_mut();
    let mut old: Vec<_> = children.drain(..).map(Some).collect();
    for (row, &from) in new.into_iter().zip(order) {
        let mut at = old[from].take().expect("each box once");
        let place = at.as_any_mut().and_then(|any| any.downcast_mut::<W>());
        *place.expect("a box of the same type") = row;
        children.push(at);
    }
}

/// The middle of row `n`, from the window's top left.
fn middle(n: usize) -> (f64, f64) {
    (20.0, ROW * (n as f64 + 0.5))
}

fn font() -> Arc<Font> {
    Arc::new(Font::from_slice(super::TEST_FONT).expect("font"))
}

#[test]
fn enter_presses_the_button_in_the_focused_row_of_a_rebuilt_list() {
    let font = font();
    // Also where the button comes after more plain widgets than are looked at.
    let cases = [0, 20].map(|ahead| orders().into_iter().map(move |order| (ahead, order)));
    for (ahead, order) in cases.into_iter().flatten() {
        let pressed = Rc::new(Cell::new(None));
        let make = || {
            let button = |n| {
                let pressed = Rc::clone(&pressed);
                let button = Button::new("Remove", Arc::clone(&font));
                let plain = |_| Box::new(Plain::default()) as Box<dyn Widget>;
                let mut row: Vec<_> = (0..ahead).map(plain).collect();
                row.push(Box::new(button.on_click(move || pressed.set(Some(n)))));
                Plain::of(row)
            };
            (0..5).map(button).collect::<Vec<_>>()
        };
        let mut app = app_of(make());
        for _ in 0..3 {
            app.on_key_down(Key::Tab, NONE);
        }
        assert_eq!(app.focused_path(), Some(&[2, ahead][..]));
        rebuild(&mut app, make(), &order);
        app.layout(SIZE);
        app.on_key_down(Key::Enter, NONE);
        app.on_key_up(Key::Enter, NONE);
        assert_eq!(pressed.get(), Some(2), "{ahead} {order:?}");
    }
}

#[test]
fn a_rebuilt_field_keeps_the_keyboard_when_its_neighbour_gets_its_address() {
    let field = || Plain::of(vec![Box::new(TextField::new(font()))]);
    let mut app = app_of(vec![Plain::default(), field()]);
    app.on_key_down(Key::Tab, NONE);
    assert_eq!(app.focused_path(), Some(&[1, 0][..]));
    rebuild(&mut app, vec![Plain::default(), field()], &[1, 0]);
    app.on_key_down(Key::Char('a'), NONE);
    assert_eq!(app.focused_path(), Some(&[1, 0][..]));
    let typed = app.root().children()[1].children()[0].text_input_value();
    assert_eq!(typed.as_deref(), Some("a"));
}

#[test]
fn no_row_that_was_never_entered_is_left() {
    for order in orders() {
        let log = Log::default();
        let mut app = app_of(rows("old", &log));
        let (x, y) = middle(2);
        app.on_mouse_move(x, y);
        rebuild(&mut app, rows("new", &log), &order);
        app.layout(SIZE);
        log.borrow_mut().clear();
        app.on_mouse_leave();
        let log = log.borrow();
        assert!(
            log.iter().all(|event| event.starts_with("new 2")),
            "{order:?}: {log:?}"
        );
    }
}

#[test]
fn a_release_never_goes_to_the_row_that_got_the_pressed_ones_address() {
    for order in orders() {
        let log = Log::default();
        let mut app = app_of(rows("old", &log));
        let (x, y) = middle(2);
        app.on_mouse_move(x, y);
        app.on_mouse_down(x, y, MouseButton::Left, NONE);
        assert_eq!(app.captured_path(), Some(&[2, 0][..]));
        rebuild(&mut app, rows("new", &log), &order);
        app.layout(SIZE);
        app.on_mouse_up(x, y, MouseButton::Left, NONE);
        let log = log.borrow();
        let ups: Vec<_> = log.iter().filter(|event| event.ends_with(" up")).collect();
        assert_eq!(ups, ["new 2 up"], "{order:?}");
    }
}

#[test]
fn an_anchor_reports_a_row_gone_whose_address_another_got() {
    for order in orders() {
        let log = Log::default();
        let mut app = app_of(rows("old", &log));
        for path in [&[2][..], &[2, 0]] {
            let anchor = WidgetAnchor::new(app.root(), path).expect("a row");
            rebuild(&mut app, rows("new", &log), &order);
            // Nothing tells a plain row from the one it replaced where it was.
            let row_in_its_place = path == [2] && order[2] == 2;
            let there = row_in_its_place.then(|| path.to_vec());
            assert_eq!(anchor.resolve(app.root()), there, "{path:?} {order:?}");
        }
    }
}

/// A plain row is known by what is in it, some way down and not by the first
/// widget there alone; and one that held nothing known is not one that does.
#[test]
fn a_plain_row_elsewhere_is_told_by_what_is_in_it() {
    let log = Log::default();
    let plain = || Box::new(Plain::default()) as Box<dyn Widget>;
    let labelled = |name: &str| {
        let label = Box::new(leaf(&format!("{name} label"), &log));
        Plain::of(vec![plain(), label, Box::new(leaf(name, &log))])
    };
    let make = |make: &dyn Fn() -> Plain| (0..5).map(|_| make()).collect::<Vec<_>>();
    let was_followed = |old: &dyn Fn() -> Plain, new: &dyn Fn() -> Plain| {
        let mut app = app_of(make(old));
        let anchor = WidgetAnchor::new(app.root(), &[2]).expect("a row");
        rebuild(&mut app, make(new), &[1, 2, 3, 4, 0]);
        anchor.resolve(app.root()).is_some()
    };
    assert!(!was_followed(&|| labelled("old"), &|| labelled("new")));
    assert!(!was_followed(&Plain::default, &|| labelled("new")));

    // The same row, with the first of the two in it made anew.
    let mut app = app_of(make(&|| labelled("a")));
    let mut anchor = WidgetAnchor::new(app.root(), &[2]).expect("a row");
    let renew = |app: &mut App, row: usize, part: usize| {
        let row = &mut app.root_mut().children_mut()[row];
        row.children_mut()[part] = Box::new(leaf("new", &log));
    };
    renew(&mut app, 2, 1);
    app.root_mut().children_mut().rotate_left(1);
    assert_eq!(anchor.resolve(app.root()), Some(vec![1]));
    // Refreshed, it is known by what is in it now, when nothing it held at
    // first is left.
    assert_eq!(anchor.refresh(app.root()), Some(&[1][..]));
    renew(&mut app, 1, 2);
    app.root_mut().children_mut().rotate_left(1);
    assert_eq!(anchor.resolve(app.root()), Some(vec![0]));
}

/// A widget that is the first field of another has its address.
#[test]
fn a_widget_in_another_ones_place_in_memory_is_told_by_its_size() {
    #[repr(C)]
    struct Outer {
        inner: Plain,
        more: u64,
    }
    impl Widget for Outer {
        fn bounds(&self) -> Rect {
            self.inner.bounds()
        }
        fn set_bounds(&mut self, b: Rect) {
            self.inner.set_bounds(b);
        }
        fn children(&self) -> &[Box<dyn Widget>] {
            self.inner.children()
        }
        fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
            self.inner.children_mut()
        }
        fn layout(&mut self, available: Size) -> Size {
            self.inner.layout(available)
        }
        fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}
        fn on_event(&mut self, _event: &Event) -> EventResult {
            EventResult::Ignored
        }
    }
    let outer = Outer {
        inner: Plain::default(),
        more: 0,
    };
    assert_eq!(outer.more, 0);
    assert!(std::ptr::addr_eq(&outer, &outer.inner));
    assert_ne!(WidgetId::of(&outer), WidgetId::of(&outer.inner));
}

/// Widgets with a `WidgetBase` are told apart even at the same place.
#[test]
fn an_id_is_not_that_of_a_later_widget_at_its_address() {
    let log = Log::default();
    let mut app = App::new(Box::new(Plain::of(vec![Box::new(leaf("old", &log))])));
    app.layout(SIZE);
    app.on_mouse_move(20.0, 20.0);
    let old = WidgetId::of(app.root().children()[0].as_ref());
    assert_eq!(under_mouse_state_of(old), UnderMouseState::FirstUnderMouse);
    let heard = Rc::new(Cell::new(0));
    let count = Rc::clone(&heard);
    let _observer = observe_events(old, move |_| count.set(count.get() + 1));
    app.on_mouse_move(21.0, 20.0);
    assert!(heard.replace(0) > 0);

    rebuild(&mut app, vec![leaf("new", &log)], &[0]);
    app.layout(SIZE);
    let new = WidgetId::of(app.root().children()[0].as_ref());
    assert_ne!(old, new);
    assert_eq!(under_mouse_state_of(new), UnderMouseState::NotUnderMouse);
    app.on_mouse_move(22.0, 20.0);
    assert_eq!(heard.get(), 0, "the observer watched the old one");
    assert_eq!(under_mouse_state_of(new), UnderMouseState::FirstUnderMouse);
    let anchor = WidgetAnchor::new(app.root(), &[0]).expect("the leaf");
    rebuild(&mut app, vec![leaf("newer", &log)], &[0]);
    assert_eq!(anchor.resolve(app.root()), None);
}

/// A list that takes a row out can keep it at the end, emptied, for a frame, so
/// that the keyboard goes with it and not to the row now in its place.
#[test]
fn a_row_emptied_as_it_goes_takes_the_keyboard_with_it() {
    let log = Log::default();
    let mut app = app_of(rows("old", &log));
    app.on_key_down(Key::Tab, NONE);
    assert_eq!(app.focused_path(), Some(&[0, 0][..]));
    let rows = app.root_mut().children_mut();
    rows[0].children_mut().clear();
    rows.rotate_left(1);
    app.layout(SIZE);
    assert_eq!(app.focused_path(), None);
}

/// A wrapper may answer with its child's `WidgetBase`; a new child does not make
/// it another widget.
#[test]
fn a_wrapper_stays_the_same_when_its_child_is_new() {
    let log = Log::default();
    let mut wrapper = Leaf {
        children: vec![Box::new(leaf("old", &log))],
        ..leaf("wrapper", &log)
    };
    wrapper.answers_with_its_childs_base = true;
    let before = WidgetId::of(&wrapper);
    wrapper.children[0] = Box::new(leaf("new", &log));
    assert_eq!(WidgetId::of(&wrapper), before);
}

#[test]
fn a_row_that_moves_with_part_of_it_new_is_followed() {
    let log = Log::default();
    // The label first, then what has the focus.
    let row = |name: &str| {
        let label = leaf(&format!("{name} label"), &log);
        Plain::of(vec![Box::new(label), Box::new(leaf(name, &log))])
    };
    let focus_of = |new: usize, kept: usize| {
        let mut app = app_of(vec![row("a"), row("b"), row("c")]);
        for _ in 0..=kept {
            app.on_key_down(Key::Tab, NONE);
        }
        assert_eq!(app.focused_path(), Some(&[0, kept][..]));
        let rows = app.root_mut().children_mut();
        rows[0].children_mut()[new] = Box::new(leaf("new", &log));
        rows.rotate_left(1);
        app.layout(SIZE);
        app.focused_path().map(<[usize]>::to_vec)
    };
    assert_eq!(focus_of(0, 1), Some(vec![2, 1]), "the button is the same");
    assert_eq!(focus_of(1, 0), Some(vec![2, 0]), "the label is the same");

    // Also when what is in it was made anew before, with a frame in between.
    let mut app = app_of(vec![row("a"), row("b"), row("c")]);
    let (x, y) = middle(0);
    let captured_after_layout = |app: &mut App| {
        app.layout(SIZE);
        app.captured_path().map(<[usize]>::to_vec)
    };
    app.on_mouse_move(x, y);
    app.on_mouse_down(x, y, MouseButton::Left, NONE);
    let captured = captured_after_layout(&mut app).expect("the press is held");
    let contents = app.root_mut().children_mut()[0].children_mut();
    for child in contents {
        *child = Box::new(leaf("new", &log));
    }
    assert_eq!(captured_after_layout(&mut app).as_ref(), Some(&captured));
    app.root_mut().children_mut().rotate_left(1);
    let moved = [&[2], &captured[1..]].concat();
    assert_eq!(captured_after_layout(&mut app), Some(moved));
}
