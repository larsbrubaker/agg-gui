//! Tests of selecting and dragging in the self-contained `SvgEditor`, through its own events: what
//! `gesture.rs` promises, on a drawing with a ring, an island in its hole, a second ring and an
//! open line. Each reads the path, the selection and the undo history back. The rules themselves
//! are tested cell by cell in `gesture/tests.rs`; here it is that this editor follows them.
use super::tests::{editor, key, shifted, RINGS};
use super::*;
use crate::Modifiers;

const LINE: &str = "M0 200 L100 200 Q150 200 150 250";
const ON_RING: Point = Point { x: 10., y: 50. };
const ON_SECOND_RING: Point = Point { x: 210., y: 50. };
const ON_ISLAND: Point = Point { x: 50., y: 50. };
const EMPTY: Point = Point { x: 150., y: 150. };

pub(super) fn p(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

/// Ring and hole are contours 0 and 1, the island 2, the second ring and hole 3 and 4, the open
/// line 5.
fn drawing() -> SvgEditor {
    editor(&format!("{RINGS} {LINE}"))
}

pub(super) fn plain() -> Modifiers {
    Modifiers::default()
}
pub(super) fn shift() -> Modifiers {
    Modifiers {
        shift: true,
        ..plain()
    }
}
fn alt() -> Modifiers {
    Modifiers {
        alt: true,
        ..plain()
    }
}

fn press(e: &mut SvgEditor, pos: Point, modifiers: Modifiers) {
    e.on_event(&Event::MouseDown {
        pos,
        button: MouseButton::Left,
        modifiers,
    });
}
fn motion(e: &mut SvgEditor, pos: Point) {
    e.on_event(&Event::MouseMove { pos });
}
fn release(e: &mut SvgEditor, pos: Point) {
    e.on_event(&Event::MouseUp {
        pos,
        button: MouseButton::Left,
        modifiers: plain(),
    });
}
pub(super) fn click(e: &mut SvgEditor, at: Point, modifiers: Modifiers) {
    press(e, at, modifiers);
    release(e, at);
}
pub(super) fn drag(e: &mut SvgEditor, from: Point, to: Point, modifiers: Modifiers) {
    press(e, from, modifiers);
    for i in 1..=4 {
        let t = f64::from(i) / 4.;
        motion(
            e,
            p(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t),
        );
    }
    release(e, to);
}
/// How many points of each contour are selected.
fn selected(e: &SvgEditor) -> Vec<usize> {
    let s = e.host.state.borrow();
    (0..s.doc.path.contours.len())
        .map(|c| s.points.iter().filter(|slot| slot.0 == c).count())
        .collect()
}
fn undo_steps(e: &SvgEditor) -> usize {
    e.host.state.borrow().undo.len()
}

#[test]
fn a_drag_from_anything_selected_moves_the_whole_selection() {
    // both rings, by a fill, an edge of either, an edge of a hole, and a point
    for from in [
        ON_RING,
        p(0., 50.),
        p(300., 50.),
        p(50., 20.),
        p(100., 100.),
    ] {
        let mut e = drawing();
        let before = e.path();
        click(&mut e, ON_RING, plain());
        assert_eq!(selected(&e), [4, 4, 0, 0, 0, 0]);
        click(&mut e, ON_SECOND_RING, shift());
        assert_eq!(selected(&e), [4, 4, 0, 4, 4, 0]);

        drag(&mut e, from, p(from.x + 8., from.y - 12.), plain());
        let after = e.path();
        assert_eq!(after, shifted(&before, &[0, 1, 3, 4], 8., -12.), "{from:?}");
        assert_eq!(selected(&e), [4, 4, 0, 4, 4, 0]);
        assert_eq!(undo_steps(&e), 1);
        key(&mut e, Key::Char('z'));
        assert_eq!(e.path(), before);
        key(&mut e, Key::Char('y'));
        assert_eq!(e.path(), after);
    }
}

#[test]
fn a_drag_with_alt_takes_points_out_and_with_shift_adds_them() {
    let mut e = drawing();
    let before = e.path();
    click(&mut e, ON_RING, plain());
    // from inside the shape that is selected, and from outside it
    drag(&mut e, p(90., 50.), p(45., 110.), alt());
    assert_eq!(selected(&e), [4, 3, 0, 0, 0, 0]);
    drag(&mut e, EMPTY, p(55., 55.), alt());
    assert_eq!(selected(&e), [3, 3, 0, 0, 0, 0]);
    drag(&mut e, EMPTY, p(55., 55.), shift());
    assert_eq!(selected(&e), [4, 4, 1, 0, 0, 0]);
    click(&mut e, ON_RING, alt());
    assert_eq!(selected(&e), [4, 4, 1, 0, 0, 0]);
    assert_eq!(e.path(), before);
    assert_eq!(undo_steps(&e), 0);

    // what was left selected is what moves
    drag(&mut e, p(100., 100.), p(105., 100.), plain());
    let after = e.path();
    assert_eq!(after.contours[2].anchor(2), p(65., 60.));
    assert_eq!(after.contours[2].anchor(0), p(40., 40.));
    assert_eq!(undo_steps(&e), 1);
}

#[test]
fn a_drag_from_a_fill_that_is_not_selected_draws_a_box() {
    let mut e = drawing();
    let before = e.path();
    drag(&mut e, ON_ISLAND, p(85., 85.), plain());
    assert_eq!(selected(&e), [0, 1, 1, 0, 0, 0]);
    drag(&mut e, ON_RING, p(110., -10.), plain());
    assert_eq!(selected(&e), [1, 2, 2, 0, 0, 0]);
    assert_eq!(e.path(), before);
    assert_eq!(undo_steps(&e), 0);
}

#[test]
fn a_click_selects_a_shape_by_its_fill_or_an_edge_and_shift_toggles() {
    let mut e = drawing();
    let before = e.path();
    for (at, expected) in [
        (ON_RING, [4, 4, 0, 0, 0, 0]),
        (p(50., 80.), [4, 4, 0, 0, 0, 0]),
        (ON_ISLAND, [0, 0, 4, 0, 0, 0]),
        (p(50., 60.), [0, 0, 4, 0, 0, 0]),
        (p(50., 200.), [0, 0, 0, 0, 0, 3]),
        (EMPTY, [0; 6]),
    ] {
        click(&mut e, at, plain());
        assert_eq!(selected(&e), expected, "{at:?}");
    }
    for (at, expected) in [
        (ON_ISLAND, [0, 0, 4, 0, 0, 0]),
        (p(50., 200.), [0, 0, 4, 0, 0, 3]),
        (p(100., 200.), [0, 0, 4, 0, 0, 2]),
        (EMPTY, [0, 0, 4, 0, 0, 2]),
        (p(50., 60.), [0, 0, 0, 0, 0, 2]),
    ] {
        click(&mut e, at, shift());
        assert_eq!(selected(&e), expected, "Shift at {at:?}");
    }
    assert_eq!(e.path(), before);
    assert_eq!(undo_steps(&e), 0);
}

#[test]
fn deleting_selected_shapes_takes_their_holes_and_leaves_the_rest() {
    let mut e = drawing();
    let before = e.path();
    click(&mut e, ON_SECOND_RING, plain());
    click(&mut e, p(50., 200.), shift());
    e.host.command(EditorCommand::Delete);
    assert_eq!(e.path().contours, before.contours[..3]);
    assert_eq!(undo_steps(&e), 1);
    key(&mut e, Key::Char('z'));
    assert_eq!(e.path(), before);
    e.host.command(EditorCommand::SelectAll);
    e.host.command(EditorCommand::Delete);
    assert!(e.path().contours.is_empty());
}

#[test]
fn escape_and_a_lost_mouse_put_back_the_path_and_the_selection() {
    for lost in [false, true] {
        // a selected fill, an edge on its own, a box, and one with Alt
        for (at, modifiers) in [
            (ON_RING, plain()),
            (p(300., 50.), plain()),
            (EMPTY, plain()),
            (EMPTY, alt()),
        ] {
            for travel in [0., 30.] {
                let mut e = drawing();
                let before = e.path();
                click(&mut e, ON_RING, plain());
                click(&mut e, p(40., 40.), shift());
                press(&mut e, at, modifiers);
                motion(&mut e, p(at.x - travel, at.y - travel));
                if lost {
                    e.on_event(&Event::MouseCaptureLost);
                    motion(&mut e, p(at.x + 40., at.y));
                } else {
                    key(&mut e, Key::Escape);
                    motion(&mut e, p(at.x + 40., at.y));
                    release(&mut e, p(at.x + 40., at.y));
                }
                assert_eq!(e.path(), before, "{at:?}");
                assert_eq!(selected(&e), [4, 4, 1, 0, 0, 0], "{at:?} {travel}");
                assert_eq!(undo_steps(&e), 0);
            }
        }
    }
}

#[test]
fn a_double_click_on_an_edge_of_a_selected_shape_adds_a_point() {
    let mut e = drawing();
    let before = e.path();
    let at = p(100., 50.);
    click(&mut e, at, plain());
    assert_eq!(selected(&e), [4, 4, 0, 0, 0, 0]);
    crate::event::begin_press(2, true);
    press(&mut e, at, plain());
    crate::event::end_release();
    assert_eq!(selected(&e), [1, 0, 0, 0, 0, 0]);
    // the button is still down, so the new point can be put where it belongs
    motion(&mut e, p(120., 50.));
    release(&mut e, p(120., 50.));
    assert_eq!(e.path().contours[0].anchor(2), p(120., 50.));
    assert_eq!(undo_steps(&e), 2);
    key(&mut e, Key::Char('z'));
    assert_eq!(e.path().contours[0].anchor(2), at);
    key(&mut e, Key::Char('z'));
    assert_eq!(e.path(), before);
}

/// Moving several points at once leaves every curve the kind it was.
#[test]
fn a_moved_selection_keeps_its_quadratic_curves() {
    let mut e = editor("M0 0Q50 100 100 0Q150 -50 200 0L200 100 M300 0Q350 50 400 0");
    let before = e.path();
    click(&mut e, p(200., 50.), plain());
    drag(&mut e, p(200., 50.), p(210., 55.), plain());
    assert_eq!(e.path(), shifted(&before, &[0], 10., 5.));

    // a curve with one end in the selection takes its control point along, and once
    let mut e = editor("M0 0Q50 100 100 0Q150 -50 200 0L200 100 M300 0Q350 50 400 0");
    e.host.state.borrow_mut().points = [(0, 1), (0, 2), (1, 0)].into();
    drag(&mut e, p(100., 0.), p(110., 5.), plain());
    assert_eq!(
        e.path().data(),
        "M0 0Q60 105 110 5Q160 -45 210 5L200 100M310 5Q360 55 400 0"
    );
}

#[test]
fn the_grid_takes_the_pressed_point_and_the_rest_keep_their_places() {
    let mut e = editor("M1 1 H103 V100 H0 Z");
    e.set_grid(Some(10.));
    click(&mut e, p(50., 50.), plain());
    drag(&mut e, p(103., 1.), p(110., 8.), plain());
    let after = e.path();
    assert_eq!(after.contours[0].anchor(1), p(110., 10.));
    assert_eq!(after.contours[0].start, p(8., 10.));
}

#[test]
fn control_drag_pans_and_with_alt_zooms_about_the_press() {
    let mut e = drawing();
    let before = e.path();
    let view = |e: &SvgEditor| {
        let s = e.host.state.borrow();
        (s.origin, s.zoom)
    };
    let control = Modifiers {
        ctrl: true,
        ..plain()
    };
    drag(&mut e, ON_RING, p(40., 30.), control);
    assert_eq!(view(&e), (p(30., -20.), 1.));
    let held = e.host.state.borrow().local(EMPTY);
    let both = Modifiers {
        alt: true,
        ..control
    };
    drag(&mut e, EMPTY, p(150., 170.), both);
    assert!(view(&e).1 > 1.15);
    let now = e.host.state.borrow().local(EMPTY);
    assert!(distance(now, held) < 1e-9);
    assert_eq!(e.path(), before);
}

/// While a box is drawn the canvas rings the points it will select, and no others.
#[test]
fn a_box_shows_what_it_will_select() {
    let mut e = editor("M100 100H200V200H100Z");
    let (w, h) = (400, 400);
    let ringed = |e: &mut SvgEditor, at: Point| {
        e.layout(Size::new(f64::from(w), f64::from(h)));
        e.set_bounds(Rect::new(0., 0., f64::from(w), f64::from(h)));
        let mut fb = crate::Framebuffer::new(w, h);
        e.paint(&mut crate::GfxCtx::new(&mut fb));
        // left of the point, outside the shape, where the ring of a selected one runs
        let i = 4 * (at.y as usize * w as usize + at.x as usize - 8);
        fb.pixels()[i] < 120
    };
    let (low, high) = (p(100., 100.), p(100., 200.));
    press(&mut e, p(60., 60.), plain());
    motion(&mut e, p(150., 150.));
    assert!(ringed(&mut e, low) && !ringed(&mut e, high));
    motion(&mut e, p(150., 250.));
    assert!(ringed(&mut e, low) && ringed(&mut e, high));
    release(&mut e, p(150., 250.));
    press(&mut e, p(60., 60.), alt());
    motion(&mut e, p(150., 150.));
    assert!(!ringed(&mut e, low) && ringed(&mut e, high));
}

#[test]
fn a_second_handle_clicked_with_control_or_shift_leaves_the_first_selected() {
    let control = Modifiers {
        ctrl: true,
        ..plain()
    };
    for keys in [control, shift()] {
        let mut e = editor("M0 0C0 50 50 100 100 100L100 0Z");
        click(&mut e, p(0., 0.), plain());
        click(&mut e, p(0., 50.), plain());
        let first = e.host.state.borrow().pick;
        assert_eq!(first.map(|p| p.part), Some(selection::Part::First));
        click(&mut e, p(50., 100.), keys);
        assert_eq!(e.host.state.borrow().pick, first, "{keys:?}");
        assert!(e.host.state.borrow().points.is_empty());
    }
}

/// Every selected point has its ring, until they are too close together to tell the rings apart.
#[test]
fn a_dense_outline_is_ringed_no_denser_than_it_can_be_seen() {
    let rings = |points: usize, apart: f64| {
        let mut c = Contour::new(p(0., 50.));
        let at = |i: usize| Segment::Line(p(i as f64 * apart, 50.));
        c.segments = (1..points).map(at).collect();
        let mut ctx = crate::tests::paint_recorder::PaintRecorder::new();
        let asked = Cell::new(0);
        let selected = |_| {
            asked.set(asked.get() + 1);
            true
        };
        c.paint_nodes(&mut ctx, false, selected, Color::black(), Color::white());
        assert_eq!(asked.get(), points);
        ctx.strokes_with(Color::white())
    };
    assert_eq!(rings(100, 1.), 100);
    let dense = rings(20_000, 0.005);
    assert!((190..=210).contains(&dense), "{dense}");
}
