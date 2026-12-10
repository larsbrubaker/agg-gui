//! Tests for [`ReorderList`](super::ReorderList) with the mouse and the
//! keyboard, through `App`'s entry points: drags down and up reorder and
//! report `(from, to)`, a click is a tap, a `Button` inside a row keeps its
//! clicks, a lost capture or Escape puts the row back, the other rows slide
//! rather than jump, and Alt+Up / Alt+Down move the focused row. The pure
//! slot maths is tested at the end. Finger gestures and auto-scroll are in
//! `reorder_list_touch_tests.rs`.
//!
//! The list is the only child of a top-anchored column, so a row's depth
//! below the list's top is its Y-down screen position: with 40 px rows and
//! a 10 px gap, row `i` spans screen y `50 i .. 50 i + 40`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::event::MouseButton;
use crate::tests::paint_recorder::PaintRecorder;
use crate::text::Font;
use crate::widget::App;
use crate::widgets::{Button, FlexColumn};

const FONT_BYTES: &[u8] = include_bytes!("../../../demo/assets/CascadiaCode.ttf");
const ROW_H: f64 = 40.0;
const GAP: f64 = 10.0;
const VIEW: Size = Size {
    width: 300.0,
    height: 300.0,
};
const FRAME: Duration = Duration::from_millis(16);

/// A fixed-height row named for the tests, optionally with a control at
/// its right end.
pub(super) struct Tile {
    name: String,
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
}

impl Tile {
    pub(super) fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            bounds: Rect::default(),
            children: Vec::new(),
        }
    }

    fn with_control(mut self, control: Box<dyn Widget>) -> Self {
        self.children.push(control);
        self
    }
}

impl Widget for Tile {
    fn type_name(&self) -> &'static str {
        "Tile"
    }
    fn id(&self) -> Option<&str> {
        Some(&self.name)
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
        for c in &mut self.children {
            c.layout(Size::new(60.0, ROW_H));
            c.set_bounds(Rect::new(available.width - 60.0, 0.0, 60.0, ROW_H));
        }
        Size::new(available.width, ROW_H)
    }
    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _event: &Event) -> EventResult {
        EventResult::Ignored
    }
}

/// What the list reported.
#[derive(Default)]
pub(super) struct Reports {
    pub(super) reorders: RefCell<Vec<(usize, usize)>>,
    pub(super) taps: RefCell<Vec<usize>>,
}

/// The list wired to `reports`.
pub(super) fn reporting(list: ReorderList, reports: &Rc<Reports>) -> ReorderList {
    let (r1, r2) = (Rc::clone(reports), Rc::clone(reports));
    list.on_reorder(move |from, to| r1.reorders.borrow_mut().push((from, to)))
        .on_tap(move |i| r2.taps.borrow_mut().push(i))
}

/// The list's row names, top to bottom.
pub(super) fn order(list: &ReorderList) -> Vec<String> {
    (0..list.row_count())
        .map(|i| list.row(i).and_then(|r| r.id()).unwrap_or("?").to_string())
        .collect()
}

struct Rig {
    app: App,
    reports: Rc<Reports>,
    _clock: crate::clock::ClockGuard,
}

fn rig_with(rows: Vec<Box<dyn Widget>>, tweak: impl FnOnce(ReorderList) -> ReorderList) -> Rig {
    crate::set_device_scale(1.0);
    crate::ux_scale::set_ux_scale(1.0);
    crate::touch_state::clear_last_touch_event_for_testing();
    let clock = crate::clock::scoped_virtual(None);
    let reports = Rc::new(Reports::default());
    let list = reporting(tweak(ReorderList::new(rows).with_gap(GAP)), &reports);
    let mut column = FlexColumn::new();
    column.push(Box::new(list), 0.0);
    let mut app = App::new(Box::new(column));
    app.layout(VIEW);
    Rig {
        app,
        reports,
        _clock: clock,
    }
}

fn tiles(names: &[&str]) -> Vec<Box<dyn Widget>> {
    names
        .iter()
        .map(|n| Box::new(Tile::new(*n)) as Box<dyn Widget>)
        .collect()
}

fn rig() -> Rig {
    rig_with(tiles(&["A", "B", "C", "D"]), |l| l)
}

fn list(app: &mut App) -> &mut ReorderList {
    app.root_mut().children_mut()[0]
        .as_any_mut()
        .and_then(|a| a.downcast_mut::<ReorderList>())
        .expect("the list")
}

fn frame(r: &mut Rig) {
    crate::clock::advance(FRAME);
    r.app.layout(VIEW);
    r.app.paint(&mut PaintRecorder::new());
}

/// Row `i`'s shown top, down from the list's top.
fn shown_top(r: &mut Rig, i: usize) -> f64 {
    let l = list(&mut r.app);
    let b = l.children()[i].bounds();
    l.content_h - b.y - b.height
}

fn down(r: &mut Rig, x: f64, y: f64) {
    r.app.on_mouse_move(x, y);
    r.app
        .on_mouse_down(x, y, MouseButton::Left, Modifiers::default());
}

fn up(r: &mut Rig, x: f64, y: f64) {
    r.app
        .on_mouse_up(x, y, MouseButton::Left, Modifiers::default());
}

/// Press at `(x, from_y)`, pass the threshold, move to `to_y`.
fn drag(r: &mut Rig, x: f64, from_y: f64, to_y: f64) {
    down(r, x, from_y);
    let step = if to_y > from_y { 10.0 } else { -10.0 };
    r.app.on_mouse_move(x, from_y + step);
    r.app.on_mouse_move(x, to_y);
}

#[test]
fn dragging_the_first_row_below_the_third_reorders_and_reports_it() {
    let mut r = rig();
    // Grabbed 20 px down; the row's top follows to 105, nearest slot 2.
    drag(&mut r, 100.0, 20.0, 125.0);
    assert!(list(&mut r.app).is_dragging());
    up(&mut r, 100.0, 125.0);
    assert_eq!(*r.reports.reorders.borrow(), vec![(0, 2)]);
    assert!(r.reports.taps.borrow().is_empty());
    assert_eq!(order(list(&mut r.app)), ["B", "C", "A", "D"]);
    for _ in 0..30 {
        frame(&mut r);
    }
    assert_eq!(shown_top(&mut r, 2), 100.0, "A settles in its new slot");
    assert_eq!(shown_top(&mut r, 0), 0.0);
}

#[test]
fn dragging_the_last_row_to_the_top_reorders_up() {
    let mut r = rig();
    drag(&mut r, 100.0, 170.0, 20.0);
    up(&mut r, 100.0, 20.0);
    assert_eq!(*r.reports.reorders.borrow(), vec![(3, 0)]);
    assert_eq!(order(list(&mut r.app)), ["D", "A", "B", "C"]);
}

#[test]
fn a_drop_back_in_its_own_slot_reports_nothing() {
    let mut r = rig();
    drag(&mut r, 100.0, 70.0, 80.0);
    up(&mut r, 100.0, 80.0);
    assert!(r.reports.reorders.borrow().is_empty());
    assert_eq!(order(list(&mut r.app)), ["A", "B", "C", "D"]);
}

#[test]
fn a_click_is_a_tap_and_not_a_reorder() {
    let mut r = rig();
    down(&mut r, 100.0, 70.0);
    r.app.on_mouse_move(102.0, 71.0); // within the threshold
    up(&mut r, 102.0, 71.0);
    assert_eq!(*r.reports.taps.borrow(), vec![1]);
    assert!(r.reports.reorders.borrow().is_empty());
    assert!(!list(&mut r.app).is_dragging());
}

#[test]
fn a_button_inside_a_row_keeps_its_click() {
    let clicks = Rc::new(Cell::new(0));
    let c = Rc::clone(&clicks);
    let font = Arc::new(Font::from_slice(FONT_BYTES).expect("font"));
    let button = Button::new("x", font).on_click(move || c.set(c.get() + 1));
    let rows: Vec<Box<dyn Widget>> = vec![
        Box::new(Tile::new("A")),
        Box::new(Tile::new("B").with_control(Box::new(button))),
        Box::new(Tile::new("C")),
    ];
    let mut r = rig_with(rows, |l| l);
    // The button covers x 240..300 of row 1 (screen y 50..90).
    down(&mut r, 270.0, 70.0);
    up(&mut r, 270.0, 70.0);
    assert_eq!(clicks.get(), 1, "the button clicked");
    assert!(r.reports.taps.borrow().is_empty(), "the row was not tapped");
    // A drag that starts on the button is the button's, not a reorder.
    drag(&mut r, 270.0, 70.0, 160.0);
    up(&mut r, 270.0, 160.0);
    assert!(r.reports.reorders.borrow().is_empty());
    assert_eq!(order(list(&mut r.app)), ["A", "B", "C"]);
}

#[test]
fn a_handle_width_limits_mouse_drags_to_the_handle() {
    let mut r = rig_with(tiles(&["A", "B", "C", "D"]), |l| l.with_handle_width(30.0));
    drag(&mut r, 100.0, 20.0, 125.0);
    assert!(!list(&mut r.app).is_dragging(), "off the handle");
    up(&mut r, 100.0, 125.0);
    drag(&mut r, 15.0, 20.0, 125.0);
    assert!(list(&mut r.app).is_dragging(), "on the handle");
    up(&mut r, 15.0, 125.0);
    assert_eq!(*r.reports.reorders.borrow(), vec![(0, 2)]);
}

#[test]
fn escape_puts_the_row_back() {
    let mut r = rig();
    drag(&mut r, 100.0, 20.0, 125.0);
    r.app.on_key_down(Key::Escape, Modifiers::default());
    assert!(!list(&mut r.app).is_dragging());
    up(&mut r, 100.0, 125.0);
    assert!(r.reports.reorders.borrow().is_empty());
    assert!(r.reports.taps.borrow().is_empty());
    assert_eq!(order(list(&mut r.app)), ["A", "B", "C", "D"]);
    for _ in 0..30 {
        frame(&mut r);
    }
    assert_eq!(shown_top(&mut r, 0), 0.0, "the row slid home");
}

#[test]
fn a_lost_capture_puts_the_row_back() {
    let mut r = rig();
    drag(&mut r, 100.0, 20.0, 125.0);
    r.app.on_window_deactivated();
    assert!(!list(&mut r.app).is_dragging());
    assert!(r.reports.reorders.borrow().is_empty());
    assert_eq!(order(list(&mut r.app)), ["A", "B", "C", "D"]);
}

#[test]
fn the_other_rows_slide_out_of_the_way() {
    let mut r = rig();
    frame(&mut r);
    // A lifted past B: B's slot is now 0, and it eases there.
    drag(&mut r, 100.0, 20.0, 75.0);
    frame(&mut r);
    let first = shown_top(&mut r, 1);
    assert!(first < 50.0 && first > 0.0, "B is on its way: {first}");
    assert_eq!(shown_top(&mut r, 0), 55.0, "A stays under the pointer");
    for _ in 0..30 {
        frame(&mut r);
    }
    assert_eq!(shown_top(&mut r, 1), 0.0, "B arrived");
    up(&mut r, 100.0, 75.0);
    assert_eq!(*r.reports.reorders.borrow(), vec![(0, 1)]);
}

#[test]
fn alt_arrows_move_the_focused_row() {
    let font = Arc::new(Font::from_slice(FONT_BYTES).expect("font"));
    let rows: Vec<Box<dyn Widget>> = vec![
        Box::new(Tile::new("A")),
        Box::new(Tile::new("B").with_control(Box::new(Button::new("x", font)))),
        Box::new(Tile::new("C")),
    ];
    let mut r = rig_with(rows, |l| l);
    down(&mut r, 270.0, 70.0);
    up(&mut r, 270.0, 70.0);
    assert!(r.app.has_focus(), "the button took focus");
    let alt = Modifiers {
        alt: true,
        ..Modifiers::default()
    };
    r.app.on_key_down(Key::ArrowUp, alt);
    assert_eq!(*r.reports.reorders.borrow(), vec![(1, 0)]);
    assert_eq!(order(list(&mut r.app)), ["B", "A", "C"]);
    frame(&mut r);
    // Focus followed the row; it moves on down twice.
    r.app.on_key_down(Key::ArrowDown, alt);
    r.app.on_key_down(Key::ArrowDown, alt);
    assert_eq!(*r.reports.reorders.borrow(), vec![(1, 0), (0, 1), (1, 2)]);
    assert_eq!(order(list(&mut r.app)), ["A", "C", "B"]);
}

#[test]
fn the_landing_slot_is_the_one_whose_top_is_nearest() {
    let h = [40.0, 40.0, 40.0, 40.0];
    assert_eq!(landing_index(&h, 10.0, 0, 0.0), 0);
    assert_eq!(landing_index(&h, 10.0, 0, 24.0), 0);
    assert_eq!(landing_index(&h, 10.0, 0, 26.0), 1);
    assert_eq!(landing_index(&h, 10.0, 0, 150.0), 3);
    assert_eq!(landing_index(&h, 10.0, 3, 0.0), 0);
    // Uneven rows: slots after a tall row start further down.
    let uneven = [100.0, 20.0, 20.0];
    assert_eq!(landing_index(&uneven, 0.0, 2, 90.0), 1);
    assert_eq!(landing_index(&uneven, 0.0, 2, 40.0), 0);
}

#[test]
fn the_rows_open_a_gap_at_the_landing_slot() {
    let h = [40.0, 40.0, 40.0];
    assert_eq!(starts_with_gap_at(&h, 10.0, 0, 0), vec![0.0, 50.0, 100.0]);
    assert_eq!(starts_with_gap_at(&h, 10.0, 0, 2), vec![100.0, 0.0, 50.0]);
    assert_eq!(starts_with_gap_at(&h, 10.0, 2, 0), vec![50.0, 100.0, 0.0]);
    assert_eq!(starts_with_gap_at(&h, 10.0, 1, 2), vec![0.0, 100.0, 50.0]);
}

/// Rows named `names`, each with a focusable button at its right end.
fn button_tiles(names: &[&str]) -> Vec<Box<dyn Widget>> {
    let font = Arc::new(Font::from_slice(FONT_BYTES).expect("font"));
    names
        .iter()
        .map(|n| {
            let button = Button::new("x", Arc::clone(&font));
            Box::new(Tile::new(*n).with_control(Box::new(button))) as Box<dyn Widget>
        })
        .collect()
}

fn alt() -> Modifiers {
    Modifiers {
        alt: true,
        ..Modifiers::default()
    }
}

#[test]
fn rows_removed_before_the_drop_cancel_it_rather_than_panic() {
    let mut r = rig();
    // A lifted to slot 3, then the caller drops two rows before any layout.
    drag(&mut r, 100.0, 20.0, 170.0);
    list(&mut r.app).children_mut().truncate(2);
    up(&mut r, 100.0, 170.0);
    assert!(r.reports.reorders.borrow().is_empty());
    assert_eq!(order(list(&mut r.app)), ["A", "B"]);
    for _ in 0..30 {
        frame(&mut r);
    }
    assert_eq!(shown_top(&mut r, 0), 0.0);
    assert_eq!(shown_top(&mut r, 1), 50.0);
}

#[test]
fn rows_removed_mid_drag_with_a_layout_between_keep_the_drag_in_range() {
    let mut r = rig();
    drag(&mut r, 100.0, 20.0, 170.0);
    list(&mut r.app).children_mut().truncate(2);
    frame(&mut r);
    up(&mut r, 100.0, 170.0);
    // The drop lands within the two rows that are left.
    let reports = r.reports.reorders.borrow().clone();
    assert!(reports.iter().all(|&(f, t)| f < 2 && t < 2), "{reports:?}");
    assert_eq!(list(&mut r.app).row_count(), 2);
}

#[test]
fn a_key_a_row_control_took_leaves_no_row_behind_for_a_later_key() {
    let mut r = rig_with(button_tiles(&["A", "B", "C"]), |l| l);
    down(&mut r, 270.0, 70.0);
    up(&mut r, 270.0, 70.0);
    // The button in row 1 consumes Space on its way through the list.
    r.app.on_key_down(Key::Char(' '), Modifiers::default());
    // An Alt+Up delivered to the list itself, not through a row.
    let key = Event::KeyDown {
        key: Key::ArrowUp,
        modifiers: alt(),
    };
    crate::widget::dispatch_event_dyn(r.app.root_mut(), &[0], &key, Point::ORIGIN);
    assert!(r.reports.reorders.borrow().is_empty());
    assert_eq!(order(list(&mut r.app)), ["A", "B", "C"]);
}

#[test]
fn alt_arrows_stop_at_the_ends() {
    let mut r = rig_with(button_tiles(&["A", "B", "C"]), |l| l);
    down(&mut r, 270.0, 20.0);
    up(&mut r, 270.0, 20.0);
    r.app.on_key_down(Key::ArrowUp, alt());
    down(&mut r, 270.0, 120.0);
    up(&mut r, 270.0, 120.0);
    r.app.on_key_down(Key::ArrowDown, alt());
    assert!(r.reports.reorders.borrow().is_empty());
    assert_eq!(order(list(&mut r.app)), ["A", "B", "C"]);
}

#[test]
fn an_empty_list_takes_nothing() {
    let mut r = rig_with(Vec::new(), |l| l);
    assert_eq!(list(&mut r.app).bounds().height, 0.0);
    drag(&mut r, 100.0, 20.0, 125.0);
    up(&mut r, 100.0, 125.0);
    r.app.on_key_down(Key::ArrowUp, alt());
    frame(&mut r);
    assert!(r.reports.reorders.borrow().is_empty());
    assert!(r.reports.taps.borrow().is_empty());
}

#[test]
fn a_single_row_drags_but_never_reorders() {
    let mut r = rig_with(tiles(&["A"]), |l| l);
    drag(&mut r, 100.0, 20.0, 125.0);
    assert!(list(&mut r.app).is_dragging());
    frame(&mut r);
    up(&mut r, 100.0, 125.0);
    assert!(r.reports.reorders.borrow().is_empty());
    for _ in 0..30 {
        frame(&mut r);
    }
    assert_eq!(shown_top(&mut r, 0), 0.0);
    down(&mut r, 100.0, 20.0);
    up(&mut r, 100.0, 20.0);
    assert_eq!(*r.reports.taps.borrow(), vec![0]);
}
