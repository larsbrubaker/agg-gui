//! Tests for [`ReorderList`](super::ReorderList) with a finger and inside a
//! scrolling page, through `App`'s touch and mouse entry points: a finger
//! drag on the handle strip reorders while one elsewhere scrolls the page,
//! a finger tap is a tap, a second finger puts the row back, and a drag held
//! at the bottom of the visible page scrolls it and lands where the row was
//! carried to. Frames run on the virtual UI clock (layout, then paint, as a
//! shell drives them). The `Tile` rows and report helpers come from
//! `reorder_list_tests.rs`.
//!
//! The page is a 300 x 200 `ScrollView` over a column holding the list: ten
//! 40 px rows with a 10 px gap, 490 px of content. Unscrolled, row `i`
//! spans screen y `50 i .. 50 i + 40`.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use super::tests::{order, reporting, Reports, Tile};
use super::*;
use crate::event::MouseButton;
use crate::tests::paint_recorder::PaintRecorder;
use crate::touch_state::{TouchDeviceId, TouchId};
use crate::widget::App;
use crate::widgets::{FlexColumn, ScrollView};

const VIEW: Size = Size {
    width: 300.0,
    height: 200.0,
};
const FRAME: Duration = Duration::from_millis(16);
const DEV: TouchDeviceId = TouchDeviceId(0);
const FINGER: TouchId = TouchId(1);
const SECOND: TouchId = TouchId(2);

struct Page {
    app: App,
    reports: Rc<Reports>,
    offset: Rc<Cell<f64>>,
    _clock: crate::clock::ClockGuard,
}

fn page() -> Page {
    crate::set_device_scale(1.0);
    crate::ux_scale::set_ux_scale(1.0);
    crate::touch_state::clear_last_touch_event_for_testing();
    crate::widgets::scroll_view::edge_scroll::end_edge_scroll();
    let clock = crate::clock::scoped_virtual(None);
    let reports = Rc::new(Reports::default());
    let rows = (0..10)
        .map(|i| Box::new(Tile::new(format!("R{i}"))) as Box<dyn Widget>)
        .collect();
    let list = reporting(ReorderList::new(rows).with_gap(10.0), &reports);
    let mut column = FlexColumn::new();
    column.push(Box::new(list), 0.0);
    let offset = Rc::new(Cell::new(0.0));
    let view = ScrollView::new(Box::new(column)).with_offset_cell(Rc::clone(&offset));
    let mut app = App::new(Box::new(view));
    app.layout(VIEW);
    Page {
        app,
        reports,
        offset,
        _clock: clock,
    }
}

fn list(app: &mut App) -> &mut ReorderList {
    app.root_mut().children_mut()[0].children_mut()[0]
        .as_any_mut()
        .and_then(|a| a.downcast_mut::<ReorderList>())
        .expect("the list")
}

fn frame(p: &mut Page) {
    crate::clock::advance(FRAME);
    p.app.layout(VIEW);
    p.app.paint(&mut PaintRecorder::new());
}

/// A finger lands at `(x, from_y)` and slides to `to_y` in 10 px steps,
/// staying down.
fn finger_slide(p: &mut Page, x: f64, from_y: f64, to_y: f64) {
    p.app.on_touch_start(DEV, FINGER, x, from_y, None);
    let step = if to_y > from_y { 10.0 } else { -10.0 };
    let mut y = from_y;
    while (to_y - y).abs() > 10.0 {
        y += step;
        p.app.on_touch_move(DEV, FINGER, x, y, None);
    }
    p.app.on_touch_move(DEV, FINGER, x, to_y, None);
}

fn lift(p: &mut Page) {
    p.app.on_touch_end(DEV, FINGER);
}

#[test]
fn a_finger_on_the_handle_reorders_and_the_page_stays_put() {
    let mut p = page();
    // On the handle strip (x < 48), grabbed 20 px down row 0.
    finger_slide(&mut p, 20.0, 20.0, 125.0);
    assert!(list(&mut p.app).is_dragging());
    lift(&mut p);
    assert_eq!(*p.reports.reorders.borrow(), vec![(0, 2)]);
    assert_eq!(order(list(&mut p.app))[..3], ["R1", "R2", "R0"]);
    assert_eq!(p.offset.get(), 0.0, "the page did not scroll");
}

#[test]
fn a_finger_off_the_handle_scrolls_the_page_not_the_list() {
    let mut p = page();
    finger_slide(&mut p, 200.0, 150.0, 50.0);
    assert!(!list(&mut p.app).is_dragging());
    assert_eq!(p.offset.get(), 100.0, "the page followed the finger");
    lift(&mut p);
    assert!(p.reports.reorders.borrow().is_empty());
    assert!(p.reports.taps.borrow().is_empty());
}

#[test]
fn a_finger_tap_is_a_tap() {
    let mut p = page();
    p.app.on_touch_start(DEV, FINGER, 200.0, 70.0, None);
    p.app.on_touch_move(DEV, FINGER, 203.0, 72.0, None);
    lift(&mut p);
    assert_eq!(*p.reports.taps.borrow(), vec![1]);
    assert!(p.reports.reorders.borrow().is_empty());
}

#[test]
fn a_second_finger_puts_the_row_back() {
    let mut p = page();
    finger_slide(&mut p, 20.0, 20.0, 125.0);
    p.app.on_touch_start(DEV, SECOND, 200.0, 100.0, None);
    assert!(!list(&mut p.app).is_dragging());
    p.app.on_touch_end(DEV, SECOND);
    lift(&mut p);
    assert!(p.reports.reorders.borrow().is_empty());
    assert_eq!(order(list(&mut p.app))[0], "R0");
}

/// Where row 0, grabbed 20 px down, lands with the pointer at screen y
/// `pointer_y` on a page scrolled by `offset`: the slot whose top is nearest
/// the row's top, within the list.
fn expected_landing(pointer_y: f64, offset: f64) -> usize {
    let top = (pointer_y + offset - 20.0).clamp(0.0, 450.0);
    ((top / 50.0).round() as usize).min(9)
}

#[test]
fn a_mouse_drag_held_at_the_bottom_edge_scrolls_the_page_and_lands_where_carried() {
    let mut p = page();
    p.app.on_mouse_move(100.0, 20.0);
    p.app
        .on_mouse_down(100.0, 20.0, MouseButton::Left, Modifiers::default());
    p.app.on_mouse_move(100.0, 30.0);
    p.app.on_mouse_move(100.0, 190.0);
    for _ in 0..12 {
        frame(&mut p);
    }
    let offset = p.offset.get();
    assert!(
        offset > 60.0,
        "the page scrolled under the held drag: {offset}"
    );
    // The lifted row stayed under the pointer as the content moved.
    let l = list(&mut p.app);
    let b = l.children()[0].bounds();
    let top = l.content_h - b.y - b.height;
    assert!(
        (top - (190.0 + offset - 20.0)).abs() < 1.0,
        "row top {top} with offset {offset}"
    );
    p.app
        .on_mouse_up(100.0, 190.0, MouseButton::Left, Modifiers::default());
    let expected = expected_landing(190.0, offset);
    assert!(expected > 3, "carried past the rows first in view");
    assert_eq!(*p.reports.reorders.borrow(), vec![(0, expected)]);
    // The scroll stops with the drag.
    let at_drop = p.offset.get();
    for _ in 0..10 {
        frame(&mut p);
    }
    assert_eq!(p.offset.get(), at_drop);
}

#[test]
fn a_finger_drag_on_the_handle_auto_scrolls_too() {
    let mut p = page();
    finger_slide(&mut p, 20.0, 20.0, 195.0);
    for _ in 0..8 {
        frame(&mut p);
    }
    let offset = p.offset.get();
    assert!(offset > 0.0, "the page scrolled: {offset}");
    lift(&mut p);
    let expected = expected_landing(195.0, offset);
    assert_eq!(*p.reports.reorders.borrow(), vec![(0, expected)]);
}

#[test]
fn a_real_mouse_middle_drag_on_the_handle_pans_the_page() {
    let mut p = page();
    p.app.on_mouse_move(20.0, 150.0);
    p.app
        .on_mouse_down(20.0, 150.0, MouseButton::Middle, Modifiers::default());
    p.app.on_mouse_move(20.0, 50.0);
    assert!(!list(&mut p.app).is_dragging());
    p.app
        .on_mouse_up(20.0, 50.0, MouseButton::Middle, Modifiers::default());
    assert_eq!(p.offset.get(), 100.0, "the page panned");
    assert!(p.reports.reorders.borrow().is_empty());
}

#[test]
fn a_list_dropped_mid_drag_stops_the_auto_scroll() {
    let mut p = page();
    p.app.on_mouse_move(100.0, 20.0);
    p.app
        .on_mouse_down(100.0, 20.0, MouseButton::Left, Modifiers::default());
    p.app.on_mouse_move(100.0, 30.0);
    p.app.on_mouse_move(100.0, 190.0);
    frame(&mut p);
    assert!(p.offset.get() > 0.0, "auto-scroll started");
    // The caller rebuilds the page without the list.
    p.app.root_mut().children_mut()[0].children_mut().clear();
    assert!(crate::widgets::scroll_view::edge_scroll::edge_scroll_request().is_none());
    frame(&mut p);
    let after = p.offset.get();
    for _ in 0..10 {
        frame(&mut p);
    }
    assert_eq!(p.offset.get(), after, "nothing keeps scrolling");
    p.app
        .on_mouse_up(100.0, 190.0, MouseButton::Left, Modifiers::default());
}
