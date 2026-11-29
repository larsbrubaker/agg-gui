//! A finger's tap clicks where the finger went down, not where it lifted.
//! A fingertip rolls a few pixels between landing and lifting, so a tap
//! that lands just inside a small target and lifts just outside it must
//! still press that target, and must not press the neighbour the finger
//! rolled onto (`touch_emulation.rs` explains the rule). Drives [`App`]'s
//! touch entry points the way the touch shells do, with the shared
//! fixtures of the finger-panning tests.

use std::rc::Rc;

use super::touch_pan_fixtures::{reset, Board, Counts, Finger, Probe};
use crate::{App, Rect, Size};

const WINDOW: f64 = 400.0;
const FINGERS: Finger = Finger { height: WINDOW };

struct View {
    app: App,
    /// The 24 x 24 target at (20..44, 300..324), Y-up.
    target: Rc<Counts>,
    /// Its neighbour on the right, at (44..68, 300..324).
    neighbour: Rc<Counts>,
}

fn make() -> View {
    reset(1.0);
    let target = Rc::new(Counts::default());
    let neighbour = Rc::new(Counts::default());
    let root = Board::new(WINDOW, WINDOW)
        .place(
            Rect::new(20.0, 300.0, 24.0, 24.0),
            Box::new(Probe::new(Rc::clone(&target))),
        )
        .place(
            Rect::new(44.0, 300.0, 24.0, 24.0),
            Box::new(Probe::new(Rc::clone(&neighbour))),
        );
    let mut app = App::new(Box::new(root));
    app.layout(Size::new(WINDOW, WINDOW));
    View {
        app,
        target,
        neighbour,
    }
}

#[test]
fn a_tap_that_lands_inside_a_target_and_rolls_off_it_clicks_the_target() {
    let mut v = make();
    // Lands 1.5 px inside the target's right edge, lifts 2 px past it.
    FINGERS.drag(&mut v.app, (42.5, 310.0), (46.0, 310.0));
    assert_eq!(v.target.presses.get(), 1);
    assert_eq!(v.target.clicks.get(), 1);
    assert_eq!(v.neighbour.presses.get(), 0);
    assert_eq!(v.neighbour.clicks.get(), 0);
}

#[test]
fn a_tap_that_lands_beside_a_target_and_rolls_onto_it_does_not_click_it() {
    let mut v = make();
    // Lands on the neighbour 2 px past the target, lifts 1.5 px inside it.
    FINGERS.drag(&mut v.app, (46.0, 310.0), (42.5, 310.0));
    assert_eq!(v.target.presses.get(), 0);
    assert_eq!(v.target.clicks.get(), 0);
    assert_eq!(v.neighbour.presses.get(), 1);
    assert_eq!(v.neighbour.clicks.get(), 1);
}

#[test]
fn a_still_tap_clicks_the_target_under_it() {
    let mut v = make();
    FINGERS.down(&mut v.app, 30.0, 310.0);
    FINGERS.up(&mut v.app);
    assert_eq!(v.target.clicks.get(), 1);
    assert_eq!(v.neighbour.presses.get(), 0);
}

#[test]
fn a_drag_past_the_tap_tolerance_presses_where_it_landed_and_never_clicks() {
    let mut v = make();
    // Nothing scrolls here, so the drag is the target's own left drag: it
    // presses at the landing point and its lift cancels the press.
    FINGERS.drag(&mut v.app, (30.0, 310.0), (60.0, 310.0));
    assert_eq!(v.target.presses.get(), 1);
    assert_eq!(v.target.clicks.get(), 0);
    assert_eq!(v.neighbour.presses.get(), 0);
    assert_eq!(v.neighbour.clicks.get(), 0);
}
