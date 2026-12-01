//! Tests for the edge auto-scroll (`edge_scroll.rs`) through `App`: a probe
//! inside a `ScrollView` stands in for a dragging widget, asking for the
//! auto-scroll while its press is held, and frames run on the virtual UI
//! clock the way a shell drives them (layout, then paint).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use super::*;
use crate::event::{EventResult, Modifiers, MouseButton};
use crate::geometry::{Rect, Size};
use crate::tests::paint_recorder::PaintRecorder;
use crate::widget::{App, Widget};
use crate::DrawCtx;

const W: f64 = 200.0;
const H: f64 = 100.0;
const CONTENT: f64 = 1000.0;
const FRAME: Duration = Duration::from_millis(16);

/// What the probe heard: the local pointer of every move during its press.
#[derive(Default)]
struct Heard {
    moves: RefCell<Vec<Point>>,
}

/// A tall pad that asks for the edge auto-scroll while it is pressed (when
/// `asks`), as a dragging widget does.
struct Probe {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    pressed: bool,
    asks: bool,
    heard: Rc<Heard>,
}

impl Widget for Probe {
    fn type_name(&self) -> &'static str {
        "Probe"
    }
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
        Size::new(available.width, CONTENT)
    }
    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}
    fn on_event(&mut self, event: &Event) -> EventResult {
        match event {
            Event::MouseDown {
                button: MouseButton::Left,
                ..
            } => {
                self.pressed = true;
                if self.asks {
                    request_edge_scroll(EdgeScroll::default());
                }
                EventResult::Consumed
            }
            Event::MouseMove { pos } if self.pressed => {
                self.heard.moves.borrow_mut().push(*pos);
                if self.asks {
                    request_edge_scroll(EdgeScroll::default());
                }
                EventResult::Consumed
            }
            Event::MouseUp { .. } => {
                self.pressed = false;
                end_edge_scroll();
                EventResult::Consumed
            }
            _ => EventResult::Ignored,
        }
    }
}

fn probe(asks: bool, heard: &Rc<Heard>) -> Box<dyn Widget> {
    Box::new(Probe {
        bounds: Rect::default(),
        children: Vec::new(),
        pressed: false,
        asks,
        heard: Rc::clone(heard),
    })
}

/// Content `H + 400` tall whose one child fills the top `H`.
struct TopOf {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
}

impl Widget for TopOf {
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
        let total = H + 400.0;
        for c in &mut self.children {
            c.layout(Size::new(available.width, H));
            c.set_bounds(Rect::new(0.0, total - H, available.width, H));
        }
        Size::new(available.width, total)
    }
    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _event: &Event) -> EventResult {
        EventResult::Ignored
    }
}

struct Rig {
    app: App,
    offset: Rc<Cell<f64>>,
    heard: Rc<Heard>,
    _clock: crate::clock::ClockGuard,
}

fn rig(asks: bool) -> Rig {
    end_edge_scroll();
    crate::set_device_scale(1.0);
    crate::ux_scale::set_ux_scale(1.0);
    let clock = crate::clock::scoped_virtual(None);
    let heard = Rc::new(Heard::default());
    let offset = Rc::new(Cell::new(0.0));
    let view = ScrollView::new(probe(asks, &heard)).with_offset_cell(Rc::clone(&offset));
    let mut app = App::new(Box::new(view));
    app.layout(Size::new(W, H));
    Rig {
        app,
        offset,
        heard,
        _clock: clock,
    }
}

/// One 60 Hz frame: the clock moves on, the app lays out and paints.
fn frame(r: &mut Rig) {
    crate::clock::advance(FRAME);
    r.app.layout(Size::new(W, H));
    r.app.paint(&mut PaintRecorder::new());
}

fn frames(r: &mut Rig, n: u32) {
    for _ in 0..n {
        frame(r);
    }
}

/// Press at screen `(x, y)` (Y-down) and move to `(x, to_y)`.
fn press_and_move(r: &mut Rig, x: f64, y: f64, to_y: f64) {
    r.app.on_mouse_move(x, y);
    r.app
        .on_mouse_down(x, y, MouseButton::Left, Modifiers::default());
    r.app.on_mouse_move(x, to_y);
}

fn release(r: &mut Rig, x: f64, y: f64) {
    r.app
        .on_mouse_up(x, y, MouseButton::Left, Modifiers::default());
}

#[test]
fn a_drag_held_at_the_bottom_edge_keeps_scrolling_and_the_drag_hears_the_new_pointer() {
    let mut r = rig(true);
    press_and_move(&mut r, 50.0, 50.0, 98.0);
    let heard_before = r.heard.moves.borrow().len();
    let local_before = *r.heard.moves.borrow().last().expect("a move");
    frames(&mut r, 10);
    let scrolled = r.offset.get();
    assert!(
        scrolled > 50.0,
        "the view scrolled toward its end: {scrolled}"
    );
    // The pointer rested; the drag still heard each step, at the place the
    // scroll put under it (lower in the content's Y-up space).
    let moves = r.heard.moves.borrow();
    assert!(moves.len() > heard_before, "refreshed moves reach the drag");
    let local_after = *moves.last().expect("a move");
    assert!(
        (local_before.y - local_after.y - scrolled).abs() < 1.0,
        "the drag sees the content moved by the scroll: {local_before:?} -> {local_after:?}, scrolled {scrolled}"
    );
}

#[test]
fn deeper_into_the_zone_scrolls_faster() {
    let mut shallow = rig(true);
    press_and_move(&mut shallow, 50.0, 50.0, 70.0); // 10 px into the 40 px zone
    frames(&mut shallow, 10);
    let slow = shallow.offset.get();
    drop(shallow);

    let mut deep = rig(true);
    press_and_move(&mut deep, 50.0, 50.0, 95.0); // 35 px in
    frames(&mut deep, 10);
    let fast = deep.offset.get();
    assert!(slow > 0.0, "a shallow hold still scrolls: {slow}");
    assert!(fast > slow * 2.0, "deeper is faster: {slow} vs {fast}");
}

#[test]
fn the_top_edge_scrolls_back_toward_the_start() {
    let mut r = rig(true);
    press_and_move(&mut r, 50.0, 50.0, 98.0);
    frames(&mut r, 20);
    let low = r.offset.get();
    r.app.on_mouse_move(50.0, 2.0);
    frames(&mut r, 5);
    assert!(r.offset.get() < low, "{} < {low}", r.offset.get());
}

#[test]
fn nothing_scrolls_without_a_request_or_after_the_drag_ends() {
    let mut r = rig(false);
    press_and_move(&mut r, 50.0, 50.0, 98.0);
    frames(&mut r, 10);
    assert_eq!(r.offset.get(), 0.0, "a press that did not ask");
    release(&mut r, 50.0, 98.0);

    let mut r = rig(true);
    press_and_move(&mut r, 50.0, 50.0, 98.0);
    frames(&mut r, 3);
    release(&mut r, 50.0, 98.0);
    let at_release = r.offset.get();
    frames(&mut r, 10);
    assert_eq!(r.offset.get(), at_release, "the scroll stops with the drag");
}

#[test]
fn the_middle_of_the_view_does_not_scroll() {
    let mut r = rig(true);
    press_and_move(&mut r, 50.0, 40.0, 55.0);
    frames(&mut r, 10);
    assert_eq!(r.offset.get(), 0.0);
}

#[test]
fn only_the_innermost_view_that_can_scroll_takes_it() {
    end_edge_scroll();
    crate::set_device_scale(1.0);
    crate::ux_scale::set_ux_scale(1.0);
    let _clock = crate::clock::scoped_virtual(None);
    let heard = Rc::new(Heard::default());
    let inner_offset = Rc::new(Cell::new(0.0));
    let outer_offset = Rc::new(Cell::new(0.0));
    // The inner view is as tall as the window and scrolls a tall probe; the
    // outer view holds it at the top of content taller than the window.
    let inner = ScrollView::new(probe(true, &heard)).with_offset_cell(Rc::clone(&inner_offset));
    let column = TopOf {
        bounds: Rect::default(),
        children: vec![Box::new(inner)],
    };
    let outer = ScrollView::new(Box::new(column)).with_offset_cell(Rc::clone(&outer_offset));
    let mut app = App::new(Box::new(outer));
    app.layout(Size::new(W, H));
    app.on_mouse_move(50.0, 50.0);
    app.on_mouse_down(50.0, 50.0, MouseButton::Left, Modifiers::default());
    app.on_mouse_move(50.0, 98.0);
    for _ in 0..10 {
        crate::clock::advance(FRAME);
        app.layout(Size::new(W, H));
        app.paint(&mut PaintRecorder::new());
    }
    assert!(inner_offset.get() > 0.0, "the inner view scrolled");
    assert_eq!(outer_offset.get(), 0.0, "the outer view left it alone");
    app.on_mouse_up(50.0, 98.0, MouseButton::Left, Modifiers::default());
}

/// Two children side by side, each filling half the width.
struct Side {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
}

impl Widget for Side {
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
        let half = available.width / 2.0;
        for (i, c) in self.children.iter_mut().enumerate() {
            c.layout(Size::new(half, available.height));
            c.set_bounds(Rect::new(half * i as f64, 0.0, half, available.height));
        }
        available
    }
    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _event: &Event) -> EventResult {
        EventResult::Ignored
    }
}

/// An app of `left` and `right` side by side, laid out at `W x H`.
fn side_by_side(left: Box<dyn Widget>, right: Box<dyn Widget>) -> App {
    end_edge_scroll();
    crate::set_device_scale(1.0);
    crate::ux_scale::set_ux_scale(1.0);
    let mut app = App::new(Box::new(Side {
        bounds: Rect::default(),
        children: vec![left, right],
    }));
    app.layout(Size::new(W, H));
    app
}

/// The pointer rests in `(hover_x, hover_y)`, then a drag starts at the
/// middle of the right half and is held there for ten frames.
fn hover_then_drag_on_the_right(app: &mut App, hover: (f64, f64)) {
    app.on_mouse_move(hover.0, hover.1);
    app.on_mouse_move(150.0, 50.0);
    app.on_mouse_down(150.0, 50.0, MouseButton::Left, Modifiers::default());
    app.on_mouse_move(150.0, 52.0);
    for _ in 0..10 {
        crate::clock::advance(FRAME);
        app.layout(Size::new(W, H));
        app.paint(&mut PaintRecorder::new());
    }
}

#[test]
fn a_sideways_view_the_pointer_left_does_not_scroll_for_a_drag_beside_it() {
    let _clock = crate::clock::scoped_virtual(None);
    let quiet = Rc::new(Heard::default());
    let heard = Rc::new(Heard::default());
    // Scrolled partway, so a stray scroll either way shows.
    let sideways = Rc::new(Cell::new(500.0));
    let page = Rc::new(Cell::new(0.0));
    let left = ScrollView::new(probe(false, &quiet))
        .horizontal(true)
        .vertical(false)
        .with_h_offset_cell(Rc::clone(&sideways));
    let right = ScrollView::new(probe(true, &heard)).with_offset_cell(Rc::clone(&page));
    let mut app = side_by_side(Box::new(left), Box::new(right));
    // Last seen inside the sideways view's right-edge zone.
    hover_then_drag_on_the_right(&mut app, (95.0, 50.0));
    assert_eq!(
        sideways.get(),
        500.0,
        "the view off the drag's path stays put"
    );
    assert_eq!(page.get(), 0.0, "the drag rests mid-page");
    app.on_mouse_up(150.0, 52.0, MouseButton::Left, Modifiers::default());
}

#[test]
fn a_view_the_pointer_left_does_not_scroll_for_a_drag_in_no_view() {
    let _clock = crate::clock::scoped_virtual(None);
    let quiet = Rc::new(Heard::default());
    let heard = Rc::new(Heard::default());
    // Scrolled partway, so a stray scroll either way shows.
    let offset = Rc::new(Cell::new(300.0));
    let left = ScrollView::new(probe(false, &quiet)).with_offset_cell(Rc::clone(&offset));
    let mut app = side_by_side(Box::new(left), probe(true, &heard));
    // Last seen inside the view's bottom-edge zone.
    hover_then_drag_on_the_right(&mut app, (50.0, 95.0));
    assert_eq!(
        offset.get(),
        300.0,
        "the view off the drag's path stays put"
    );
    app.on_mouse_up(150.0, 52.0, MouseButton::Left, Modifiers::default());
}
