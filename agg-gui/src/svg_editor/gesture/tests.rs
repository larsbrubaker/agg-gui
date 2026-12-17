//! Tests of the gesture machine against an editor with every awkward property a real one has
//! (`fake_host.rs`). First the table in the documentation of `Gesture`, a test for each of its cells, then
//! the keys and buttons beside it, calling a gesture off, points stored twice, points renumbered
//! during a drag, edits arriving from elsewhere, and what a move costs.
mod fake_host;

use super::super::distance;
use super::*;
use fake_host::Fake;

/// A ring whose outline is 0 (20,20), 1 (160,20), 2 (160,160), 3 (20,160) and hole 5 (50,50),
/// 6 (130,50), 7 (130,130), 8 (50,130); an island in the hole, 10 (75,75), 11 (105,75),
/// 12 (105,105), 13 (75,105); and beside them a square with a slanted side, 15 (200,20) to 18 (220,60).
const DRAWING: &str = "M20 20H160V160H20Z M50 50H130V130H50Z M75 75H105V105H75Z \
                       M200 20H240V60H220Z";
const RING: [i64; 8] = [0, 1, 2, 3, 5, 6, 7, 8];
/// The ring, and one point of the island.
const RING_AND_ONE: [i64; 9] = [0, 1, 2, 3, 5, 6, 7, 8, 12];

const ON_POINT: Point = Point { x: 160., y: 20. };
const ON_EDGE: Point = Point { x: 90., y: 20. };
const ON_HOLE_EDGE: Point = Point { x: 90., y: 50. };
const ON_FILL: Point = Point { x: 35., y: 90. };
/// On the ring right of its hole, where a box to `BELOW` covers only 1.
const RIGHT_FILL: Point = Point { x: 145., y: 90. };
const ON_ISLAND: Point = Point { x: 90., y: 90. };
const IN_HOLE: Point = Point { x: 62., y: 62. };
const EMPTY: Point = Point { x: 210., y: 100. };
/// Where the boxes end: one from `EMPTY` covers 15, and one from anywhere on the ring covers 1.
const BELOW: Point = Point { x: 170., y: 5. };

/// A closed shape whose closing side curves, so its start is both 0 and 7. Its other corners are
/// 3 (60,60) and 4 (60,20), with the handles 2 and 5.
const SEAM: &str = "M20 20C20 40 40 60 60 60L60 20C50 10 30 10 20 20Z";

fn p(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

fn keys(control: bool, shift: bool, alt: bool) -> Modifiers {
    Modifiers {
        ctrl: control,
        shift,
        alt,
        ..Modifiers::default()
    }
}
fn plain() -> Modifiers {
    Modifiers::default()
}
fn shift() -> Modifiers {
    keys(false, true, false)
}
fn alt() -> Modifiers {
    keys(false, false, true)
}
fn control() -> Modifiers {
    keys(true, false, false)
}

/// An editor with the press in progress beside it.
struct Canvas {
    host: Fake,
    gesture: Gesture<i64>,
}

impl Canvas {
    fn new(data: &str, selected: &[i64]) -> Self {
        let mut host = Fake::new(data);
        host.selected = selected.to_vec();
        Self {
            host,
            gesture: Gesture::default(),
        }
    }
    fn press(&mut self, at: Point, keys: Modifiers) {
        self.gesture
            .press(&mut self.host, at, MouseButton::Left, &keys);
    }
    fn motion(&mut self, at: Point) -> bool {
        self.gesture.motion(&mut self.host, at)
    }
    fn release(&mut self, at: Point) {
        self.gesture.release(&mut self.host, at);
    }
    fn drag(&mut self, from: Point, to: Point, keys: Modifiers) {
        self.press(from, keys);
        self.motion(p((from.x + to.x) / 2., (from.y + to.y) / 2.));
        self.motion(to);
        self.release(to);
    }
    /// A press, a two pixel tremor and the release.
    fn click(&mut self, at: Point, keys: Modifiers) {
        self.press(at, keys);
        self.motion(p(at.x + 1.2, at.y + 1.6));
        self.release(p(at.x + 1.2, at.y + 1.6));
    }
    /// The second press of a double click.
    fn double_press(&mut self, at: Point, keys: Modifiers) {
        crate::event::begin_press(2, true);
        self.press(at, keys);
        crate::event::end_release();
    }
    fn selected(&self) -> Vec<i64> {
        let mut selected = self.host.selected.clone();
        selected.sort_unstable();
        selected
    }
    /// The points that are not where `before` has them.
    fn moved(&self, before: &[Option<Point>]) -> Vec<i64> {
        let now = self.host.drawing();
        assert_eq!(now.len(), before.len());
        (0..now.len())
            .filter(|&i| now[i] != before[i])
            .map(|i| i as i64)
            .collect()
    }
}

/// Drags from `at` to `BELOW`, and clicks at `at`, each with `selected` to start from, and checks
/// that neither moves anything and what each leaves selected.
fn selects_only(
    at: Point,
    keys: Modifiers,
    selected: &[i64],
    after_drag: &[i64],
    after_click: &[i64],
) {
    for (click, expected) in [(false, after_drag), (true, after_click)] {
        let mut c = Canvas::new(DRAWING, selected);
        let before = c.host.drawing();
        if click {
            c.click(at, keys);
        } else {
            c.press(at, keys);
            c.motion(p(at.x, at.y - 10.));
            assert!(c.gesture.band().is_some_and(Band::is_box), "{at:?}");
            c.motion(BELOW);
            c.release(BELOW);
        }
        assert_eq!(c.selected(), expected, "{at:?} {keys:?}, click: {click}");
        assert!(c.moved(&before).is_empty());
        assert_eq!(c.host.undo_steps(), 0);
        assert!(!c.gesture.is_held());
    }
}

/// Drags from `at` by (30, 40) with `selected` to start from, and checks what moved, as one undo
/// step, and what is left selected.
fn moves(at: Point, selected: &[i64], moved: &[i64], after: &[i64]) {
    let mut c = Canvas::new(DRAWING, selected);
    let before = c.host.drawing();
    c.drag(at, p(at.x + 30., at.y + 40.), plain());
    assert_eq!(c.moved(&before), moved, "{at:?} from {selected:?}");
    for &id in moved {
        let old = before[id as usize].unwrap();
        assert_eq!(c.host.at(id), p(old.x + 30., old.y + 40.));
    }
    assert_eq!(c.selected(), after);
    assert_eq!(c.host.undo_steps(), 1);
}

// The table, a row at a time.

#[test]
fn a_point_is_selected_and_dragged_or_takes_its_selection_along() {
    moves(ON_POINT, &[], &[1], &[1]);
    moves(ON_POINT, &[2, 12], &[1], &[1]);
    moves(ON_POINT, &[1, 2, 12], &[1, 2, 12], &[1, 2, 12]);
    for (selected, after) in [(&[12][..], &[1][..]), (&[1, 12], &[1, 12])] {
        let mut c = Canvas::new(DRAWING, selected);
        c.press(ON_POINT, plain());
        c.release(ON_POINT);
        assert_eq!(c.selected(), after);
        assert_eq!(c.host.undo_steps(), 0);
    }
}
#[test]
fn shift_on_a_point_adds_a_box_or_toggles_the_point() {
    selects_only(ON_POINT, shift(), &[12], &[1, 12], &[1, 12]);
    selects_only(ON_POINT, shift(), &[1, 12], &[1, 12], &[12]);
}
#[test]
fn alt_on_a_point_removes_a_box_and_a_click_does_nothing() {
    selects_only(ON_POINT, alt(), &[1, 12], &[12], &[1, 12]);
}

#[test]
fn an_edge_drags_alone_or_with_its_selection_and_a_click_selects_the_shape() {
    // on its own the edge is selected only while it is held
    moves(ON_EDGE, &[], &[0, 1], &[]);
    moves(ON_EDGE, &[1, 12], &[0, 1], &[]);
    moves(ON_HOLE_EDGE, &[0, 1], &[5, 6], &[]);
    moves(ON_EDGE, &[0, 1, 12], &[0, 1, 12], &[0, 1, 12]);
    for at in [ON_EDGE, ON_HOLE_EDGE] {
        for selected in [&[][..], &[12], &[0, 1], &[5, 6, 12], &RING_AND_ONE] {
            let mut c = Canvas::new(DRAWING, selected);
            let before = c.host.drawing();
            c.click(at, plain());
            assert_eq!(c.selected(), RING, "{at:?} from {selected:?}");
            assert!(c.moved(&before).is_empty());
        }
    }
}
#[test]
fn shift_on_an_edge_adds_a_box_or_toggles_the_shape() {
    selects_only(ON_EDGE, shift(), &[2, 12], &[1, 2, 12], &RING_AND_ONE);
    selects_only(ON_HOLE_EDGE, shift(), &RING_AND_ONE, &RING_AND_ONE, &[12]);
}
#[test]
fn alt_on_an_edge_removes_a_box_and_a_click_does_nothing() {
    selects_only(ON_EDGE, alt(), &[0, 1, 12], &[0, 12], &[0, 1, 12]);
}

#[test]
fn the_fill_of_a_selected_shape_drags_the_selection_and_a_click_selects_the_shape() {
    moves(ON_FILL, &RING, &RING, &RING);
    moves(ON_FILL, &RING_AND_ONE, &RING_AND_ONE, &RING_AND_ONE);
    let mut c = Canvas::new(DRAWING, &RING_AND_ONE);
    c.click(ON_FILL, plain());
    assert_eq!(c.selected(), RING);
    assert_eq!(c.host.undo_steps(), 0);
}
#[test]
fn shift_on_the_fill_of_a_selected_shape_adds_a_box_or_toggles_the_shape() {
    let with_box = [0, 1, 2, 3, 5, 6, 7, 8, 10, 11];
    selects_only(ON_FILL, shift(), &RING, &with_box, &[]);
}
#[test]
fn alt_on_the_fill_of_a_selected_shape_removes_a_box_and_a_click_does_nothing() {
    selects_only(ON_FILL, alt(), &RING, &[0, 2, 3, 7, 8], &RING);
}

#[test]
fn any_other_fill_draws_a_box_and_a_click_selects_the_shape() {
    // nothing, the whole outline but not its hole, and all but one point
    for selected in [&[][..], &[0, 1, 2, 3], &[0, 1, 2, 3, 5, 6, 7]] {
        selects_only(RIGHT_FILL, plain(), selected, &[1], &RING);
    }
    selects_only(ON_ISLAND, plain(), &RING, &[1, 6, 11], &[10, 11, 12, 13]);
}
#[test]
fn shift_on_any_other_fill_adds_a_box_or_toggles_the_shape() {
    selects_only(RIGHT_FILL, shift(), &[12], &[1, 12], &RING_AND_ONE);
    let island_too = [0, 10, 11, 12, 13];
    selects_only(ON_ISLAND, shift(), &[0], &[0, 1, 6, 11], &island_too);
}
#[test]
fn alt_on_any_other_fill_removes_a_box_and_a_click_does_nothing() {
    selects_only(ON_ISLAND, alt(), &[0, 6, 11], &[0], &[0, 6, 11]);
}

#[test]
fn empty_canvas_draws_a_box_and_a_click_selects_nothing() {
    selects_only(EMPTY, plain(), &[12], &[15], &[]);
    // the inside of a hole is empty canvas too
    selects_only(IN_HOLE, plain(), &RING, &[1, 6], &[]);
}
#[test]
fn shift_on_empty_canvas_adds_a_box_and_a_click_does_nothing() {
    selects_only(EMPTY, shift(), &[12], &[12, 15], &[12]);
}
#[test]
fn alt_on_empty_canvas_removes_a_box_and_a_click_does_nothing() {
    selects_only(EMPTY, alt(), &[12, 15], &[12], &[12, 15]);
    let both = keys(false, true, true);
    selects_only(EMPTY, both, &[12, 15], &[12], &[12, 15]);
}

// Beside the table.

#[test]
fn an_open_line_is_a_shape_of_its_own() {
    // the curve's handles, 2 and 3, stay out of the selection and go along with the drag
    let mut c = Canvas::new("M20 20H60C70 40 70 60 60 80 M100 20H140V60", &[]);
    c.click(p(40., 20.), plain());
    assert_eq!(c.selected(), [0, 1, 4]);
    c.click(p(140., 40.), shift());
    assert_eq!(c.selected(), [0, 1, 4, 5, 6, 7]);
    let before = c.host.drawing();
    c.drag(p(140., 40.), p(150., 45.), plain());
    assert_eq!(c.moved(&before), [0, 1, 2, 3, 4, 5, 6, 7]);
}

#[test]
fn control_toggles_a_point_and_elsewhere_moves_the_view() {
    let command = Modifiers {
        meta: true,
        ..plain()
    };
    let mut c = Canvas::new(DRAWING, &[12]);
    c.click(ON_POINT, control());
    assert_eq!(c.selected(), [1, 12]);
    // Control decides before Shift and Alt do
    c.click(ON_POINT, keys(true, true, true));
    assert_eq!(c.selected(), [12]);
    c.click(ON_POINT, command);
    assert_eq!(c.selected(), [1, 12]);
    assert!(c.host.view.is_empty());

    for (button, held, how) in [
        (MouseButton::Left, control(), ViewMove::Pan),
        (MouseButton::Left, command, ViewMove::Pan),
        (MouseButton::Left, keys(true, true, false), ViewMove::Pan),
        (MouseButton::Left, keys(true, false, true), ViewMove::Zoom),
        (MouseButton::Middle, plain(), ViewMove::Pan),
        (MouseButton::Right, plain(), ViewMove::Pan),
        (MouseButton::Right, control(), ViewMove::Zoom),
    ] {
        c.host.view.clear();
        c.gesture.press(&mut c.host, ON_FILL, button, &held);
        assert!(c.motion(p(40., 95.)));
        assert!(c.motion(p(42., 99.)));
        // Escape is the host's during a pan, and does not end it
        assert!(!c.gesture.call_off(&mut c.host));
        c.release(p(42., 99.));
        let step = |from, to| {
            let pressed = ON_FILL;
            (how, Travel { pressed, from, to })
        };
        let steps = [step(ON_FILL, p(40., 95.)), step(p(40., 95.), p(42., 99.))];
        assert_eq!(c.host.view, steps, "{button:?} {held:?}");
        assert_eq!(c.selected(), [1, 12]);
    }
}

#[test]
fn a_double_click_on_an_edge_adds_a_point_that_the_same_press_can_drag() {
    for selected in [&[][..], &RING] {
        let mut c = Canvas::new(DRAWING, selected);
        c.double_press(ON_EDGE, plain());
        assert_eq!(c.selected(), [1]);
        assert_eq!(c.host.at(1), ON_EDGE);
        assert_eq!(c.host.undo_steps(), 1);
        c.motion(p(90., 30.));
        c.release(p(90., 30.));
        assert_eq!(c.host.at(1), p(90., 30.));
        assert_eq!(c.host.at(2), ON_POINT);
        assert_eq!(c.host.undo_steps(), 2);
        assert_eq!(c.selected(), [1]);
    }
    // not on a point, not away from the edges, and not with a key held
    for (at, held, selected) in [
        (ON_POINT, plain(), &[1][..]),
        (ON_FILL, plain(), &RING),
        (ON_EDGE, shift(), &RING),
        (ON_EDGE, alt(), &[]),
        (ON_EDGE, control(), &[]),
    ] {
        let mut c = Canvas::new(DRAWING, &[]);
        c.double_press(at, held);
        c.release(at);
        assert_eq!(c.host.undo_steps(), 0, "{at:?} {held:?}");
        assert_eq!(c.selected(), selected, "{at:?} {held:?}");
    }
}

#[test]
fn a_press_holds_only_the_edge_until_it_is_let_go_as_a_click() {
    for (selected, held) in [(&[12][..], &[0, 1][..]), (&[0, 1, 2], &[0, 1, 2])] {
        let mut c = Canvas::new(DRAWING, selected);
        let before = c.host.drawing();
        c.press(ON_EDGE, plain());
        for dy in [0., 2., 3.] {
            c.motion(p(90., 20. + dy));
            assert_eq!(c.selected(), held);
            assert!(c.moved(&before).is_empty(), "{dy} pixels is still a click");
        }
        // the move that makes it a drag brings all of the travel
        c.motion(p(90., 24.));
        assert_eq!(c.host.at(0), p(20., 24.));
        // back where it started it is a drag all the same
        c.motion(ON_EDGE);
        c.release(ON_EDGE);
        assert!(c.moved(&before).is_empty());
        assert_eq!(c.host.undo_steps(), 0);
        let after: &[i64] = if selected == held { held } else { &[] };
        assert_eq!(c.selected(), after);
    }
}

#[test]
fn a_release_where_no_move_arrived_first_counts_as_the_travel() {
    let mut c = Canvas::new(DRAWING, &[]);
    c.press(EMPTY, plain());
    c.release(BELOW);
    assert_eq!(c.selected(), [15]);
    c.press(ON_EDGE, plain());
    c.release(p(90., 30.));
    assert_eq!(c.host.at(0), p(20., 30.));
}

// Calling a gesture off.

/// Escape with the button still down, or a lost capture. Nothing the mouse does after either may
/// do anything.
fn call_off(c: &mut Canvas, lost: bool) {
    if lost {
        c.gesture.capture_lost(&mut c.host);
        assert!(!c.gesture.is_held());
        assert!(!c.motion(p(300., 300.)));
    } else {
        assert!(c.gesture.call_off(&mut c.host));
        assert!(!c.gesture.is_editing());
        assert!(c.motion(p(300., 300.)));
        assert!(!c.gesture.call_off(&mut c.host));
        c.release(p(300., 300.));
        assert!(!c.gesture.is_held());
    }
}

#[test]
fn calling_off_puts_back_the_drawing_and_the_selection() {
    for lost in [false, true] {
        for (at, held, selected) in [
            (ON_EDGE, plain(), &[][..]),
            (ON_EDGE, plain(), &[1, 12]),
            (ON_EDGE, plain(), &[0, 1, 12]),
            (ON_FILL, plain(), &RING_AND_ONE),
            (ON_FILL, plain(), &[1, 12]),
            (ON_POINT, plain(), &[1, 12]),
            (EMPTY, plain(), &[1, 12]),
            (EMPTY, shift(), &[1, 12]),
            (EMPTY, alt(), &[1, 12]),
            (ON_EDGE, shift(), &[1, 12]),
        ] {
            // before the mouse moved, after a tremor, and far on
            for travel in [0., 2., 40.] {
                let mut c = Canvas::new(DRAWING, selected);
                let before = c.host.drawing();
                c.press(at, held);
                c.motion(p(at.x, at.y - travel));
                call_off(&mut c, lost);
                assert_eq!(c.host.selected, selected, "{at:?} {held:?} {travel}");
                assert!(c.moved(&before).is_empty());
                assert_eq!(c.host.undo_steps(), 0);
            }
        }
    }
    // with no press there is nothing to call off
    let mut c = Canvas::new(DRAWING, &[1]);
    assert!(!c.gesture.call_off(&mut c.host));
}

#[test]
fn a_press_called_off_after_an_edit_from_elsewhere_is_no_click_and_keeps_the_edit() {
    for lost in [false, true] {
        for (at, selected) in [(ON_EDGE, &[12][..]), (ON_FILL, &RING_AND_ONE)] {
            let mut c = Canvas::new(DRAWING, selected);
            c.press(at, plain());
            c.host.edit_elsewhere(11);
            let edited = c.host.drawing();
            call_off(&mut c, lost);
            assert_eq!(c.host.selected, selected, "{at:?}");
            assert!(c.moved(&edited).is_empty());
            assert_eq!(c.host.undo_steps(), 0);
        }
    }
}

#[test]
fn a_drag_called_off_after_an_edit_from_elsewhere_is_one_undo_step() {
    for lost in [false, true] {
        for renumbers in [false, true] {
            let mut c = Canvas::new(DRAWING, &[17]);
            c.press(ON_EDGE, plain());
            c.motion(p(90., 30.));
            if renumbers {
                c.host.renumber_elsewhere(15);
            } else {
                c.host.edit_elsewhere(15);
            }
            c.motion(p(90., 40.));
            let dragged = c.host.drawing();
            call_off(&mut c, lost);
            assert!(c.moved(&dragged).is_empty());
            assert_eq!(c.host.undo_steps(), 1);
            // 17 is another point once the points have been renumbered
            let left: &[i64] = if renumbers { &[] } else { &[17] };
            assert_eq!(c.host.selected, left);
        }
    }
}

#[test]
fn a_box_called_off_after_the_points_were_replaced_leaves_the_selection_as_it_is() {
    for lost in [false, true] {
        for selected in [&[][..], &[3]] {
            let mut c = Canvas::new(DRAWING, &[17]);
            c.press(EMPTY, plain());
            c.motion(p(205., 90.));
            c.host.renumber_elsewhere(15);
            c.gesture.let_go(&mut c.host);
            c.host.selected = selected.to_vec();
            c.motion(p(205., 80.));
            call_off(&mut c, lost);
            assert_eq!(c.host.selected, selected);
        }
    }
}

/// While the host is driven its own gesture is out, and what it would ask of it is lost.
#[test]
#[cfg(debug_assertions)]
fn a_gesture_asked_while_it_is_out_says_so() {
    let asks: [fn(&mut Gesture<i64>); 4] = [
        |g| _ = g.is_held(),
        |g| _ = g.is_editing(),
        |g| _ = g.band(),
        |g| g.let_go(&mut Fake::new(DRAWING)),
    ];
    for ask in asks {
        let mut kept = Gesture::<i64>::default();
        let mut out = kept.take();
        ask(&mut out);
        let asked = std::panic::AssertUnwindSafe(|| ask(&mut kept));
        assert!(std::panic::catch_unwind(asked).is_err());
        kept = out;
        ask(&mut kept);
    }
}

#[test]
fn another_button_during_a_drag_keeps_what_it_moved_as_one_undo_step() {
    let mut c = Canvas::new(DRAWING, &[]);
    c.press(ON_EDGE, plain());
    c.motion(p(90., 30.));
    c.gesture
        .press(&mut c.host, p(90., 30.), MouseButton::Right, &plain());
    assert_eq!(c.host.undo_steps(), 1);
    c.motion(p(90., 60.));
    c.release(p(90., 60.));
    assert_eq!(c.host.at(0), p(20., 30.));
    assert_eq!(c.host.view.len(), 1);

    // a box that another button interrupts is called off
    c.host.selected = vec![12];
    c.press(EMPTY, plain());
    c.motion(BELOW);
    c.gesture
        .press(&mut c.host, BELOW, MouseButton::Right, &plain());
    c.release(BELOW);
    assert_eq!(c.selected(), [12]);
}

#[test]
fn select_all_during_a_press_ends_a_drag_and_gives_way_to_a_box() {
    let all = RING_AND_ONE.to_vec();
    let mut c = Canvas::new(DRAWING, &[]);
    c.press(EMPTY, plain());
    c.motion(p(205., 90.));
    c.gesture.let_go(&mut c.host);
    c.host.selected.clone_from(&all);
    c.motion(BELOW);
    c.release(BELOW);
    assert_eq!(c.selected(), [15]);

    for travel in [0., 10.] {
        let mut c = Canvas::new(DRAWING, &[]);
        c.press(ON_EDGE, plain());
        c.motion(p(90., 20. + travel));
        c.gesture.let_go(&mut c.host);
        c.host.selected.clone_from(&all);
        c.motion(p(90., 80.));
        c.release(p(90., 80.));
        assert_eq!(c.selected(), all);
        assert_eq!(c.host.at(0), p(20., 20. + travel));
        assert_eq!(c.host.undo_steps(), usize::from(travel > 0.));
    }
}

// Points stored twice, handles, and points renumbered.

#[test]
fn a_start_stored_twice_counts_as_one_point() {
    let inside = p(40., 40.);
    let start = p(20., 20.);
    // whichever copies the selection holds, the whole shape toggles out, then in, each point once
    for selected in [&[0, 3, 4, 7][..], &[0, 3, 4], &[3, 4, 7]] {
        let mut c = Canvas::new(SEAM, selected);
        c.click(inside, shift());
        assert!(c.selected().is_empty(), "{selected:?}");
        c.click(inside, shift());
        assert_eq!(c.selected(), [0, 3, 4]);
    }
    for toggle in [shift(), control()] {
        let mut c = Canvas::new(SEAM, &[0, 3, 4, 7]);
        c.click(start, toggle);
        assert_eq!(c.selected(), [3, 4]);
    }
    // a box round the start takes one point, and adds nothing to a selection that has it
    let mut c = Canvas::new(SEAM, &[]);
    c.drag(p(10., 14.), p(24., 26.), plain());
    assert_eq!(c.selected(), [0]);
    c.host.selected = vec![7];
    c.drag(p(10., 14.), p(24., 26.), shift());
    assert_eq!(c.selected(), [7]);
    // a straight side, and the curve that closes the shape on the start
    for at in [p(60., 40.), p(40., 12.5)] {
        let mut c = Canvas::new(SEAM, &[]);
        c.click(at, plain());
        assert_eq!(c.selected(), [0, 3, 4]);
    }

    // either copy makes the selection whole, and its start pressed takes the rest along
    for at in [inside, start] {
        let mut c = Canvas::new(SEAM, &[3, 4, 7]);
        let before = c.host.drawing();
        c.drag(at, p(at.x + 5., at.y + 5.), plain());
        assert_eq!(c.moved(&before), [0, 1, 2, 3, 4, 5, 6, 7], "{at:?}");
        assert_eq!(c.selected(), [3, 4, 7]);
    }
    // both copies are still one point, which moves as a point on its own does
    let mut c = Canvas::new(SEAM, &[0, 7]);
    c.press(start, plain());
    assert!(!c.host.grabs[0].whole_selection);
    assert_eq!(c.selected(), [0]);
}

#[test]
fn a_handle_can_be_pressed_only_while_it_is_on_show_and_drags_alone() {
    // 2 is the handle at (40,60) that arrives at the corner 3
    let on_handle = p(40., 60.);
    let mut c = Canvas::new(SEAM, &[]);
    c.press(on_handle, plain());
    assert!(c.gesture.band().is_some());
    c.release(on_handle);

    let mut c = Canvas::new(SEAM, &[3]);
    let before = c.host.drawing();
    c.drag(on_handle, p(45., 70.), plain());
    assert_eq!(c.moved(&before), [2]);
    assert_eq!(c.selected(), [2]);

    // selected with other points it is one of them
    let mut c = Canvas::new(SEAM, &[3]);
    c.click(on_handle, control());
    assert_eq!(c.selected(), [2, 3]);
    // a box with Alt takes it out, and a toggled shape takes its handles with it
    c.drag(p(45., 66.), p(35., 55.), alt());
    assert_eq!(c.selected(), [3]);
    c.host.selected = vec![0, 2, 3, 4];
    c.click(p(40., 40.), shift());
    assert!(c.selected().is_empty());
}

#[test]
fn a_drag_follows_its_point_when_the_points_are_renumbered() {
    let mut c = Canvas::new(DRAWING, &[]);
    c.host.splits = true;
    c.press(ON_POINT, plain());
    c.motion(p(165., 25.));
    c.motion(p(170., 30.));
    assert_eq!(c.selected(), [2]);
    assert_eq!(c.host.at(1), ON_POINT);
    assert_eq!(c.host.at(2), p(170., 30.));
    c.release(p(170., 30.));
    assert_eq!(c.host.undo_steps(), 1);

    // called off, the numbers no longer mean what they did, so nothing stays selected
    let mut c = Canvas::new(DRAWING, &[]);
    let before = c.host.drawing();
    c.host.splits = true;
    c.press(ON_POINT, plain());
    c.motion(p(165., 25.));
    call_off(&mut c, false);
    assert!(c.selected().is_empty());
    assert!(c.moved(&before).is_empty());
}

// What it costs.

#[test]
fn the_drawing_is_read_at_the_press_and_the_release_and_never_on_a_move() {
    for (at, selected) in [(ON_EDGE, &[][..]), (ON_FILL, &RING), (EMPTY, &[1])] {
        let mut c = Canvas::new(DRAWING, selected);
        c.press(at, plain());
        assert_eq!(c.host.reads.get(), 1, "{at:?}");
        for i in 0..100 {
            c.motion(p(at.x + f64::from(i), at.y));
        }
        assert_eq!(c.host.reads.get(), 1, "{at:?}");
        c.release(p(at.x + 99., at.y));
        assert!(c.host.reads.get() <= 2, "{at:?}");
    }
}

/// The limit is far above what the work takes. What it refuses is work that grows with the square
/// of the number of points, which a traced outline has thousands of.
#[test]
fn a_shape_of_20_000_points_is_clicked_dragged_and_boxed_quickly() {
    const POINTS: usize = 20_000;
    let mut data = String::from("M0 0H200000");
    for i in 0..POINTS {
        data += &format!("L{} {}", 200_000 - 10 * i, 1000 + 200 * (i % 2));
    }
    data.push('Z');
    let mut c = Canvas::new(&data, &[]);
    let inside = p(100_000., 500.);
    let (low, high) = (p(-50., -50.), p(300_000., 3000.));
    let start = std::time::Instant::now();
    for _ in 0..3 {
        c.click(p(100_000., 0.), plain());
        assert_eq!(c.selected().len(), POINTS + 2);
        c.drag(inside, p(inside.x + 8., inside.y), plain());
        c.drag(low, high, shift());
        assert_eq!(c.selected().len(), POINTS + 2);
        c.drag(low, high, alt());
        assert!(c.selected().is_empty());
    }
    let took = start.elapsed();
    assert_eq!(c.host.undo_steps(), 3);
    assert!(took.as_secs() < 5, "took {took:?}");
}
