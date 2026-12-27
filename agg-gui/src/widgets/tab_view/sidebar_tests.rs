//! A [`TabView`](super::TabView)'s sidebar while it is hidden, through
//! [`App`]'s entry points: what is in it still hears how the focus, the hover
//! and a press ended, and takes part in nothing else. That a screen reader and
//! the Tab key pass it by is in `widgets/access_tests/tab_view.rs`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use super::*;
use crate::event::{Key, Modifiers};
use crate::widget::{find_widget_by_id, App};
use crate::widgets::{Slider, Spacer, TextField};

const FONT_BYTES: &[u8] = include_bytes!("../../../../demo/assets/CascadiaCode.ttf");
const VIEW: Size = Size {
    width: 800.0,
    height: 400.0,
};
/// In the middle of the sidebar, which takes the 320 at the right.
const INSIDE: Point = Point { x: 640.0, y: 200.0 };

fn font() -> Arc<Font> {
    Arc::new(Font::from_slice(FONT_BYTES).expect("font"))
}

/// A view with `sidebar` on show, and the cell that shows it. The action
/// button hides it.
fn app_with(sidebar: impl Widget + 'static) -> (App, Rc<Cell<bool>>) {
    let show = Rc::new(Cell::new(true));
    let toggle = Rc::clone(&show);
    let view = TabView::new(font())
        .add_tab("Page", Box::new(Spacer::new()))
        .with_sidebar(Box::new(sidebar), Rc::clone(&show))
        .with_action_button("Side", move || toggle.set(!toggle.get()));
    let mut app = App::new(Box::new(view));
    app.layout(VIEW);
    (app, show)
}

fn press(app: &mut App, at: Point) {
    app.on_mouse_down(at.x, at.y, MouseButton::Left, Modifiers::default());
}

fn release(app: &mut App, at: Point) {
    app.on_mouse_up(at.x, at.y, MouseButton::Left, Modifiers::default());
}

/// Fills what it is given and notes what it hears.
struct Listener {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    heard: Heard,
    keys: Rc<Cell<u32>>,
}

impl Widget for Listener {
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, bounds: Rect) {
        self.bounds = bounds;
    }
    fn children(&self) -> &[Box<dyn Widget>] {
        &self.children
    }
    fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
        &mut self.children
    }
    fn layout(&mut self, _available: Size) -> Size {
        // Less than it is given: the view does not go by this.
        Size::new(10.0, 10.0)
    }
    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}
    fn on_event(&mut self, event: &Event) -> EventResult {
        self.heard.borrow_mut().push(format!("{event:?}"));
        EventResult::Consumed
    }
    fn on_unconsumed_key(&mut self, _key: &Key, _modifiers: Modifiers) -> EventResult {
        self.keys.set(self.keys.get() + 1);
        EventResult::Ignored
    }
    fn needs_draw(&self) -> bool {
        true
    }
    fn id(&self) -> Option<&str> {
        Some("listener")
    }
}

type Heard = Rc<RefCell<Vec<String>>>;

fn listener() -> (Listener, Heard, Rc<Cell<u32>>) {
    let (heard, keys) = (Heard::default(), Rc::new(Cell::new(0)));
    let listener = Listener {
        bounds: Rect::default(),
        children: Vec::new(),
        heard: Rc::clone(&heard),
        keys: Rc::clone(&keys),
    };
    (listener, heard, keys)
}

#[test]
fn a_field_hidden_while_it_is_typed_in_ends_its_edit_once() {
    for by_button in [true, false] {
        let told = Rc::new(RefCell::new(Vec::new()));
        let log = Rc::clone(&told);
        let field = TextField::new(font())
            .on_edit_complete(move |text: &str| log.borrow_mut().push(text.to_owned()));
        let (mut app, show) = app_with(field);
        press(&mut app, INSIDE);
        release(&mut app, INSIDE);
        app.on_key_down(Key::Char('a'), Modifiers::default());
        app.on_key_down(Key::Char('b'), Modifiers::default());
        assert!(app.has_focus() && told.borrow().is_empty());
        if by_button {
            let button = Point::new(780.0, 10.0);
            press(&mut app, button);
            release(&mut app, button);
            assert!(!show.get());
        } else {
            show.set(false);
        }
        app.layout(VIEW);
        assert_eq!(*told.borrow(), ["ab"], "by the button: {by_button}");
        assert!(!app.has_focus());
        show.set(true);
        app.layout(VIEW);
        assert!(!app.has_focus());
        let blinks = app.root().next_draw_deadline().is_some();
        assert!(!blinks, "a caret is left in the field");
        assert_eq!(told.borrow().len(), 1);
    }
}

#[test]
fn a_widget_hidden_under_the_pointer_hears_that_it_left() {
    let (listener, heard, _) = listener();
    let (mut app, show) = app_with(listener);
    app.on_mouse_move(INSIDE.x, INSIDE.y);
    assert!(heard.borrow().contains(&"MouseEnter".to_owned()));
    heard.borrow_mut().clear();
    show.set(false);
    app.layout(VIEW);
    app.on_mouse_move(INSIDE.x + 1.0, INSIDE.y);
    assert!(heard.borrow().contains(&"MouseLeave".to_owned()));
    let count = heard.borrow().len();
    app.on_mouse_move(INSIDE.x + 2.0, INSIDE.y);
    assert_eq!(heard.borrow().len(), count, "it is not there any more");
}

#[test]
fn a_slider_hidden_while_it_is_dragged_hears_the_release() {
    let value = Rc::new(Cell::new(0.0));
    let set = Rc::clone(&value);
    let slider = Slider::new(0.0, 0.0, 100.0, font()).on_change(move |v| set.set(v));
    let (mut app, show) = app_with(slider);
    // Where the slider lies in the height it is given is its own affair.
    let y = (0..40)
        .map(|i| 45.0 + i as f64 * 8.0)
        .find(|&y| {
            press(&mut app, Point::new(INSIDE.x, y));
            value.get() > 0.0
        })
        .expect("the slider is pressed somewhere");
    show.set(false);
    app.layout(VIEW);
    release(&mut app, Point::new(INSIDE.x, y));
    show.set(true);
    app.layout(VIEW);
    let left_at = value.get();
    app.on_mouse_move(INSIDE.x + 60.0, y);
    assert_eq!(value.get(), left_at, "it follows a pointer that is up");
}

#[test]
fn a_hidden_sidebar_stays_in_its_place_and_asks_for_nothing() {
    let (listener, _, keys) = listener();
    let (mut app, show) = app_with(listener);
    let key = |app: &mut App| app.on_key_down(Key::Char('x'), Modifiers::default());
    let bounds = |app: &App| {
        let found = find_widget_by_id(app.root(), "listener").expect("found by its id");
        found.bounds()
    };
    assert!(app.root().needs_draw());
    key(&mut app);
    assert_eq!(keys.get(), 1);
    let shown = bounds(&app);
    let content_h = VIEW.height - 36.0;
    assert_eq!((shown.width, shown.height), (320.0, content_h), "filled");
    show.set(false);
    app.layout(VIEW);
    assert_eq!(app.root().children().len(), 2);
    assert!(!app.root().children()[1].is_visible());
    assert!(bounds(&app).width == 0.0);
    assert!(!app.root().needs_draw(), "nothing to draw");
    key(&mut app);
    assert_eq!(keys.get(), 1, "a key nobody took");
}

#[test]
fn what_a_sidebar_paints_past_its_edge_is_cut_by_the_view_alone() {
    let (mut app, _) = app_with(listener().0);
    // Laid out again at another size: the view's edge is where it is now.
    for width in [VIEW.width, 600.0] {
        let view = Size::new(width, VIEW.height);
        app.layout(view);
        let clip = |path: &[usize]| {
            let place = crate::widget::paint_geometry::paint_placement(app.root(), path, view);
            place.expect("in the tree").clip
        };
        assert_eq!(clip(&[1, 0]), Rect::new(0.0, 0.0, width, VIEW.height));
        assert_eq!(clip(&[1, 0]), clip(&[0]), "as the page beside it");
    }
}
