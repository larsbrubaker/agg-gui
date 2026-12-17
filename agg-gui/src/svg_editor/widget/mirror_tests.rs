//! Tests of selecting and dragging in the self-contained `SvgEditor` with a mirror guide on. What
//! the mouse has hold of follows it, its mirror image follows the other way, and the drawing stays
//! symmetric however much of it is selected. With one guide and with both. The last test drags
//! everything in a few hundred generated drawings.
use super::gesture_tests::{click, drag, p, plain, shift};
use super::tests::{editor, key};
use super::*;
use crate::Modifiers;
use document::Slot;
use selection::Pick;
use std::collections::BTreeSet;

const SQUARE: &str = "M0 0H100V100H0Z";
/// Four squares, each the mirror image of its neighbours: lower left, lower right, upper left and
/// upper right.
const FOUR: &str = "M0 0H40V40H0Z M60 0H100V40H60Z M0 60H40V100H0Z M60 60H100V100H60Z";
/// The first two of them.
const TWO: &str = "M0 0H40V40H0Z M60 0H100V40H60Z";

/// The drawing with a guide for each of `axes`: 0 is Left/Right, 1 is Top/Bottom.
fn mirrored(data: &str, axes: &[usize]) -> SvgEditor {
    let e = editor(data);
    for &axis in axes {
        e.host.state.borrow_mut().command(AXES[axis]);
    }
    e
}

/// Every contour's anchors, each once.
fn anchors(e: &SvgEditor) -> Vec<Vec<(f64, f64)>> {
    let anchor = |c: &Contour, i| (c.anchor(i).x, c.anchor(i).y);
    let anchors = |c: &Contour| (0..c.anchor_count()).map(|i| anchor(c, i)).collect();
    e.path().contours.iter().map(anchors).collect()
}

/// `before` with each contour moved by its own step.
fn moved(before: &[Vec<(f64, f64)>], steps: &[(f64, f64)]) -> Vec<Vec<(f64, f64)>> {
    let contours = before.iter().zip(steps);
    contours
        .map(|(c, step)| c.iter().map(|a| (a.0 + step.0, a.1 + step.1)).collect())
        .collect()
}

fn selected(e: &SvgEditor) -> usize {
    e.host.state.borrow().points.len()
}

#[test]
fn a_whole_shape_on_the_mirror_line_slides_along_it_by_its_fill_or_an_edge() {
    for (axes, step) in [(&[0][..], (0., 5.)), (&[1], (10., 0.)), (&[0, 1], (0., 0.))] {
        for from in [
            p(50., 50.),
            p(35., 0.),
            p(100., 35.),
            p(35., 100.),
            p(0., 35.),
        ] {
            let mut e = mirrored(SQUARE, axes);
            let before = anchors(&e);
            click(&mut e, p(50., 50.), plain());
            drag(&mut e, from, p(from.x + 10., from.y + 5.), plain());
            assert_eq!(anchors(&e), moved(&before, &[step]), "{axes:?} {from:?}");
            assert_eq!(selected(&e), 4);
        }
    }
}

#[test]
fn a_whole_shape_on_the_mirror_line_widens_by_a_point() {
    for (axes, at, expected) in [
        (
            &[0][..],
            p(0., 0.),
            [(10., 5.), (90., 5.), (90., 105.), (10., 105.)],
        ),
        (
            &[0],
            p(100., 100.),
            [(-10., 5.), (110., 5.), (110., 105.), (-10., 105.)],
        ),
        (
            &[0, 1],
            p(100., 0.),
            [(-10., 5.), (110., 5.), (110., 95.), (-10., 95.)],
        ),
    ] {
        let mut e = mirrored(SQUARE, axes);
        click(&mut e, p(50., 50.), plain());
        drag(&mut e, at, p(at.x + 10., at.y + 5.), plain());
        assert_eq!(anchors(&e), [expected], "{axes:?} {at:?}");
    }
}

#[test]
fn the_shape_under_the_mouse_follows_it_and_its_images_mirror_that() {
    // where each shape is from its own middle, pressed on the fill, an edge and a corner
    let holds = [(0., 0.), (5., -20.), (20., 20.)];
    for (data, axes) in [(TWO, &[0][..]), (FOUR, &[0, 1])] {
        for held in 0..if axes.len() == 2 { 4 } else { 2 } {
            let middle = |i: usize| p([20., 80.][i % 2], [20., 80.][i / 2]);
            for hold in holds {
                let mut e = mirrored(data, axes);
                let before = anchors(&e);
                for i in 0..before.len() {
                    click(&mut e, middle(i), shift());
                }
                assert_eq!(selected(&e), 4 * before.len());
                let from = p(middle(held).x + hold.0, middle(held).y + hold.1);
                drag(&mut e, from, p(from.x + 3., from.y + 2.), plain());
                let steps: Vec<_> = (0..before.len())
                    .map(|i| {
                        let x = if i % 2 == held % 2 { 3. } else { -3. };
                        (x, if i / 2 == held / 2 { 2. } else { -2. })
                    })
                    .collect();
                assert_eq!(anchors(&e), moved(&before, &steps), "{held} {hold:?}");
            }
        }
    }
}

#[test]
fn shapes_selected_across_both_lines_stay_each_others_image() {
    for held in [p(20., 20.), p(80., 80.)] {
        let mut e = mirrored(FOUR, &[0, 1]);
        let before = anchors(&e);
        click(&mut e, p(20., 20.), plain());
        click(&mut e, p(80., 80.), shift());
        drag(&mut e, held, p(held.x + 3., held.y + 2.), plain());
        let s = if held.x < 50. { 1. } else { -1. };
        let steps = [(3., 2.), (-3., 2.), (3., -2.), (-3., -2.)].map(|q| (s * q.0, s * q.1));
        assert_eq!(anchors(&e), moved(&before, &steps), "{held:?}");
    }
}

#[test]
fn a_shape_whose_first_point_is_on_the_line_still_follows_the_mouse() {
    let data = "M50 0L10 0L10 40L50 40Z M50 0L90 0L90 40L50 40Z";
    for (held, step) in [(p(30., 20.), 5.), (p(70., 20.), -5.)] {
        let mut e = mirrored(data, &[0]);
        click(&mut e, p(30., 20.), plain());
        click(&mut e, p(70., 20.), shift());
        drag(&mut e, held, p(held.x + 5., held.y + 3.), plain());
        let side = |line: f64, x: f64| vec![(line, 3.), (x, 3.), (x, 43.), (line, 43.)];
        let (left, right) = (side(50. + step, 10. + step), side(50. - step, 90. - step));
        assert_eq!(anchors(&e), [left, right], "{held:?}");
    }
}

#[test]
fn a_selected_point_whose_image_is_not_selected_goes_the_way_of_the_mouse() {
    let mut e = mirrored(TWO, &[0]);
    click(&mut e, p(0., 0.), plain());
    let control = Modifiers {
        ctrl: true,
        ..plain()
    };
    click(&mut e, p(100., 40.), control);
    drag(&mut e, p(0., 0.), p(5., 3.), plain());
    let left = [(5., 3.), (40., 0.), (40., 40.), (-5., 43.)];
    let right = [(60., 0.), (95., 3.), (105., 43.), (60., 40.)];
    assert_eq!(anchors(&e), [left, right]);
}

/// Neither of two points across both lines from each other may be on the grabbed one's side of
/// both. The one above or below the line as it is leads, and the drawing stays symmetric.
#[test]
fn of_two_points_each_across_one_line_the_one_on_the_level_of_the_mouse_leads() {
    let mut e = mirrored(FOUR, &[0, 1]);
    let control = Modifiers {
        ctrl: true,
        ..plain()
    };
    click(&mut e, p(100., 100.), plain());
    click(&mut e, p(40., 60.), control);
    click(&mut e, p(60., 40.), control);
    drag(&mut e, p(100., 100.), p(103., 102.), plain());
    let lower_left = [(-3., -2.), (40., 0.), (43., 38.), (0., 40.)];
    let image = |q: &(f64, f64), x: bool, y: bool| {
        let across = |v: f64, mirror| if mirror { 100. - v } else { v };
        (across(q.0, x), across(q.1, y))
    };
    for (x, y) in [(false, false), (true, false), (false, true), (true, true)] {
        let all = anchors(&e).concat();
        for q in lower_left.iter().map(|q| image(q, x, y)) {
            assert!(all.contains(&q), "{q:?} {all:?}");
        }
    }
}

#[test]
fn turning_a_mirror_on_keeps_the_fuller_half_unless_one_point_says_which() {
    for data in [
        "M0 100L0 0L20 0L20 100L100 50Z",
        "M100 50L0 100L0 0L20 0L20 100Z",
    ] {
        let half = [(0., 100.), (0., 0.), (20., 0.), (20., 100.)];
        let keeps = |e: &SvgEditor| half.iter().all(|a| anchors(e).concat().contains(a));
        let mut e = editor(data);
        click(&mut e, p(10., 30.), plain());
        assert_eq!(selected(&e), 5);
        e.host.state.borrow_mut().command(AXES[0]);
        assert!(keeps(&e), "{}", e.path().data());

        let mut e = editor(data);
        click(&mut e, p(100., 50.), plain());
        e.host.state.borrow_mut().command(AXES[0]);
        assert!(!keeps(&e), "{}", e.path().data());
    }
}

#[test]
fn a_shape_with_a_closing_line_of_its_own_stays_selected_after_a_drag() {
    let data = "M0 0L100 0L100 100L0 100L0 0Z";
    let mut e = mirrored(data, &[0]);
    click(&mut e, p(50., 50.), plain());
    drag(&mut e, p(50., 50.), p(50., 55.), plain());
    assert_eq!(
        anchors(&e),
        [[(0., 5.), (100., 5.), (100., 105.), (0., 105.)]]
    );
    assert_eq!(selected(&e), 4);

    // and so does a point whose place is typed
    let mut e = mirrored(data, &[0]);
    click(&mut e, p(100., 100.), plain());
    e.host.state.borrow_mut().coordinate(1, 90.);
    assert_eq!(
        anchors(&e),
        [[(0., 0.), (100., 0.), (100., 90.), (0., 90.)]]
    );
    assert_eq!(selected(&e), 1);
}

#[test]
fn an_edge_across_the_line_goes_with_the_mouse_on_the_half_that_is_pressed() {
    for (x, expected) in [
        (20., [(10., 5.), (90., 5.)]),
        (80., [(-10., 5.), (110., 5.)]),
    ] {
        let mut e = mirrored(SQUARE, &[0]);
        drag(&mut e, p(x, 0.), p(x + 10., 5.), plain());
        assert_eq!(anchors(&e)[0][..2], expected);
        // and that half's end is the one that lands on the grid
        let mut e = mirrored("M0 0H103V100H0Z", &[0]);
        e.set_grid(Some(10.));
        drag(&mut e, p(x, 0.), p(x + 9., 6.), plain());
        let end = anchors(&e)[0][usize::from(x > 50.)];
        assert_eq!(end, (if x > 50. { 110. } else { 10. }, 10.));
    }
}

/// Drags everything selected and returns the drawing's anchors after it.
fn drag_all(data: &str, axes: &[usize], from: Point, to: Point) -> Vec<Vec<(f64, f64)>> {
    let mut e = mirrored(data, axes);
    key(&mut e, Key::Char('a'));
    drag(&mut e, from, to, plain());
    anchors(&e)
}

#[test]
fn whole_shapes_that_reach_across_the_line_keep_their_form() {
    let pair = "M0 0H60V40H0Z M100 0H40V40H100Z";
    let before = anchors(&editor(pair));
    for (from, step) in [
        (p(20., 20.), 5.),
        (p(80., 20.), -5.),
        (p(0., 20.), 5.),
        (p(60., 20.), 5.),
        (p(20., 40.), 5.),
        (p(100., 20.), -5.),
        (p(60., 0.), 5.),
        (p(40., 0.), -5.),
    ] {
        let after = drag_all(pair, &[0], from, p(from.x + 5., from.y + 3.));
        let steps = [(step, 3.), (-step, 3.)];
        assert_eq!(after, moved(&before, &steps), "{from:?}");
    }
}

#[test]
fn four_shapes_that_reach_across_a_line_keep_their_form() {
    let bars = "M0 0H60V20H0Z M100 0H40V20H100Z M0 100H60V80H0Z M100 100H40V80H100Z";
    let before = anchors(&editor(bars));
    for (from, x, y) in [
        (p(20., 10.), 5., 3.),
        (p(80., 10.), -5., 3.),
        (p(20., 90.), 5., -3.),
        (p(80., 90.), -5., -3.),
    ] {
        let after = drag_all(bars, &[0, 1], from, p(from.x + 5., from.y + 3.));
        let steps = [(x, y), (-x, y), (x, -y), (-x, -y)];
        assert_eq!(after, moved(&before, &steps), "{from:?}");
    }
}

#[test]
fn only_the_shape_on_the_line_is_held_to_it() {
    let data = "M40 0H60V40H40Z M0 0H20V40H0Z M100 0H80V40H100Z";
    let before = anchors(&editor(data));
    for (from, step) in [
        (p(10., 20.), 5.),
        (p(0., 20.), 5.),
        (p(0., 0.), 5.),
        (p(90., 20.), -5.),
        // the shape on the line has hold of no side, and where it is pressed says which
        (p(45., 20.), 5.),
        (p(55., 20.), -5.),
    ] {
        let after = drag_all(data, &[0], from, p(from.x + 5., from.y + 3.));
        let steps = [(0., 3.), (step, 3.), (-step, 3.)];
        assert_eq!(after, moved(&before, &steps), "{from:?}");
    }
}

/// The hole of the left shape lies on the right of the line, so on its own it would go the way of
/// the right shape.
#[test]
fn a_hole_goes_with_its_outline() {
    let data = "M0 50H55V0H90V70H0Z M65 20V40H80V20Z M100 50H45V0H10V70H100Z M35 20V40H20V20Z";
    let before = anchors(&editor(data));
    for (from, step) in [(p(5., 60.), 5.), (p(95., 60.), -5.), (p(0., 60.), 5.)] {
        let after = drag_all(data, &[0], from, p(from.x + 5., from.y + 3.));
        let steps = [(step, 3.), (step, 3.), (-step, 3.), (-step, 3.)];
        assert_eq!(after, moved(&before, &steps), "{from:?}");
    }
}

#[test]
fn a_shape_held_by_its_one_selected_point_still_follows_the_mouse() {
    // its image is selected whole, and so would lead by itself
    for data in [
        TWO,
        "M0 0H40V40H0Z M60 0H100V40H60Z M10 10V30H30V10Z M90 10V30H70V10Z",
    ] {
        let mut e = mirrored(data, &[0]);
        let before = anchors(&e);
        click(&mut e, p(5., 20.), plain());
        let corner = if before.len() > 2 {
            p(70., 10.)
        } else {
            p(60., 0.)
        };
        let control = Modifiers {
            ctrl: true,
            ..plain()
        };
        click(&mut e, corner, control);
        drag(&mut e, corner, p(corner.x + 5., corner.y + 3.), plain());
        let steps = [(-5., 3.), (5., 3.), (-5., 3.), (5., 3.)];
        assert_eq!(anchors(&e), moved(&before, &steps), "{data}");
    }
}

#[test]
fn both_ends_of_a_held_edge_go_with_the_mouse() {
    // the held square is drawn last, so that its edge is the one pressed where two overlap
    let data = "M100 20L60 20L60 60L100 60Z M0 80L40 80L40 40L0 40Z \
                M100 80L60 80L60 40L100 40Z M0 20L40 20L40 60L0 60Z";
    let mut e = mirrored(data, &[0, 1]);
    let control = Modifiers {
        ctrl: true,
        ..plain()
    };
    // close enough to see the edge between the points
    e.host.state.borrow_mut().zoom = 4.;
    let at = |x: f64, y: f64| p(4. * x, 4. * y);
    for corner in [at(0., 20.), at(0., 60.), at(100., 80.)] {
        click(&mut e, corner, control);
    }
    drag(&mut e, at(0., 55.), at(5., 58.), plain());
    assert_eq!(anchors(&e)[3][0], (5., 23.));
    assert_eq!(anchors(&e)[3][3], (5., 63.));
}

#[test]
fn turning_a_mirror_on_keeps_the_side_all_the_selected_points_are_on() {
    // four points on the left of the line and two on the right
    let data = "M0 100L0 0L20 0L20 100L100 60L100 40Z";
    let left = |e: &SvgEditor| anchors(e).concat().contains(&(20., 100.));
    for (clicks, keeps_left) in [
        (&[p(100., 60.), p(100., 40.)][..], false),
        (&[p(0., 0.), p(20., 0.)], true),
        // on both sides, so the fuller half stays
        (&[p(0., 0.), p(100., 60.), p(100., 40.)], true),
        (&[], true),
    ] {
        let mut e = editor(data);
        for &at in clicks {
            let control = Modifiers {
                ctrl: true,
                ..plain()
            };
            click(&mut e, at, control);
        }
        assert_eq!(selected(&e), clicks.len());
        e.host.state.borrow_mut().command(AXES[0]);
        assert_eq!(left(&e), keeps_left, "{clicks:?} {}", e.path().data());
    }
}

/// A small generator of pseudo-random numbers, the same on every run.
struct Dice(u64);
impl Dice {
    fn roll(&mut self, sides: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % sides
    }
    /// A whole number from `low` to just below `high`.
    fn from(&mut self, low: i32, high: i32) -> f64 {
        f64::from(low) + self.roll((high - low) as u64) as f64
    }
}

/// The corners of one contour of a generated drawing.
type Outline = Vec<(f64, f64)>;

fn data_of(outline: &Outline, curved: bool) -> String {
    let mut data = String::new();
    for (i, q) in outline.iter().enumerate() {
        data += &match (i, curved) {
            (0, _) => format!("M{} {}", q.0, q.1),
            (_, false) => format!("L{} {}", q.0, q.1),
            (_, true) => {
                let o = outline[i - 1];
                // curves of the same form from either end
                let (u, v) = ((q.0 - o.0) / 4., (q.1 - o.1) / 4.);
                format!(
                    "C{} {} {} {} {} {}",
                    o.0 + u,
                    o.1 + v,
                    q.0 - u,
                    q.1 - v,
                    q.0,
                    q.1
                )
            }
        };
    }
    data + "Z "
}

/// A drawing that mirrors itself across x = 400, and with `both` across y = 400 too.
fn symmetric_drawing(dice: &mut Dice, both: bool) -> String {
    let mirror = |o: &Outline, x: bool, y: bool| -> Outline {
        let across = |v: f64, mirror| if mirror { 800. - v } else { v };
        o.iter().map(|q| (across(q.0, x), across(q.1, y))).collect()
    };
    let mut outlines: Vec<(Outline, bool)> = vec![];
    for _ in 0..1 + dice.roll(3) {
        let curved = dice.roll(3) == 0;
        // a star about its middle; where that is makes the images lie apart, cross or both
        let middle = (dice.from(100, 400), dice.from(100, 400));
        let n = 3 + dice.roll(5);
        let star: Outline = (0..n)
            .map(|i| {
                let turn = i as f64 / n as f64 * std::f64::consts::TAU;
                let r = dice.from(50, 160);
                let at = (middle.0 + r * turn.cos(), middle.1 + r * turn.sin());
                (at.0.round(), at.1.round())
            })
            .collect();
        let hole = dice.roll(3) == 0;
        for part in if hole { &[1., 0.25][..] } else { &[1.] } {
            let o: Outline = star
                .iter()
                .map(|q| {
                    let toward = |v: f64, m: f64| m + (v - m) * part;
                    (toward(q.0, middle.0), toward(q.1, middle.1))
                })
                .collect();
            outlines.push((o.clone(), curved));
            outlines.push((mirror(&o, true, false), curved));
            if both {
                outlines.push((mirror(&o, false, true), curved));
                outlines.push((mirror(&o, true, true), curved));
            }
        }
    }
    for _ in 0..dice.roll(3) {
        // and shapes on the lines, which are their own images
        let (w, h) = (dice.from(30, 250), dice.from(30, 150));
        let y = if both { 400. } else { dice.from(200, 600) };
        let o = vec![
            (400. - w, y),
            (400. - w / 2., y - h),
            (400. + w / 2., y - h),
            (400. + w, y),
            (400. + w / 2., y + h),
            (400. - w / 2., y + h),
        ];
        outlines.push((o, false));
    }
    let data = |(o, curved): &(Outline, bool)| data_of(o, *curved);
    outlines.iter().map(data).collect()
}

/// Whether the contours `of` mirror themselves across a line, as a set of points.
fn is_own_image(contours: &[Vec<(f64, f64)>], axis: usize, center: f64) -> bool {
    let mut points = contours.concat();
    let mut images: Vec<_> = points
        .iter()
        .map(|q| match axis {
            0 => (2. * center - q.0, q.1),
            _ => (q.0, 2. * center - q.1),
        })
        .collect();
    // in an order that rounding does not change
    let cell = |q: &(f64, f64)| ((q.0 * 1e3).round() as i64, (q.1 * 1e3).round() as i64);
    points.sort_by_key(cell);
    images.sort_by_key(cell);
    points
        .iter()
        .zip(&images)
        .all(|(q, r)| (q.0 - r.0).hypot(q.1 - r.1) < 1e-6)
}

#[test]
fn everything_selected_moves_as_whole_shapes_in_any_symmetric_drawing() {
    let mut dice = Dice(7);
    let (mut drags, mut crossing) = (0, 0);
    for round in 0..300 {
        let both = round % 2 == 1;
        let data = symmetric_drawing(&mut dice, both);
        let axes: &[usize] = if both { &[0, 1] } else { &[0] };
        let mut e = mirrored(&data, axes);
        let path = e.path();
        let before = anchors(&e);
        let centers = e.host.state.borrow().doc.axes;
        assert_eq!(path, Path::parse(&data).unwrap(), "symmetric already");
        crossing += before
            .iter()
            .filter(|c| c.iter().any(|q| q.0 < 400.) && c.iter().any(|q| q.0 > 400.))
            .count();

        // a few places in each contour's fill, and the middle of two of its sides
        let mut presses = vec![];
        for (c, points) in path.contours.iter().zip(&before) {
            let n = points.len() as f64;
            let sum = points.iter().fold((0., 0.), |s, q| (s.0 + q.0, s.1 + q.1));
            let middle = p(sum.0 / n, sum.1 / n);
            let corner = points[0];
            for t in [0., 0.4, 0.8] {
                presses.push(p(
                    middle.x + (corner.0 - middle.x) * t,
                    middle.y + (corner.1 - middle.y) * t,
                ));
            }
            for i in [0, 1] {
                presses.push(c.segments[i].split(c.anchor(i), 0.45).0.end());
            }
        }
        for from in presses {
            // undo fits the drawing to the view again
            e.host.state.borrow_mut().zoom = 1.;
            key(&mut e, Key::Char('a'));
            if e.host.state.borrow().point_at(from).is_some() {
                continue;
            }
            let Some(hit) = hit_shape(&path.contours, from, 5.) else {
                continue;
            };
            let (pressed, _) = hit.anchors(&path.contours);
            // far enough to be a drag and not a click
            let travel = (dice.from(5, 40), dice.from(-40, 40));
            let travel = (travel.0 * (1. - 2. * dice.from(0, 2)), travel.1);
            let to = p(from.x + travel.0, from.y + travel.1);
            drag(&mut e, from, to, plain());
            drags += 1;
            let after = anchors(&e);
            let what = format!("{data} {axes:?} from {from:?} by {travel:?}");
            assert_eq!(after.len(), before.len(), "{what}");
            let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
            for (c, (old, new)) in before.iter().zip(&after).enumerate() {
                let step = (new[0].0 - old[0].0, new[0].1 - old[0].1);
                for (q, r) in old.iter().zip(new) {
                    let whole = near(r.0 - q.0, step.0) && near(r.1 - q.1, step.1);
                    assert!(whole, "contour {c} bent: {what}");
                }
                // the curves too
                let (a, b) = (&path.contours[c], &e.path().contours[c]);
                for (s, t) in a.segments.iter().zip(&b.segments) {
                    if let (&Segment::Cubic(h, k, _), &Segment::Cubic(m, n, _)) = (s, t) {
                        assert!(near(m.x - h.x, step.0) && near(n.y - k.y, step.1), "{what}");
                    }
                }
            }
            let shape = shape_contours(&path.contours, pressed);
            let outline = std::slice::from_ref(&before[shape[0]]);
            let mut expected = travel;
            for &axis in axes {
                let center = centers[axis].unwrap();
                assert!(is_own_image(&after, axis, center), "not symmetric: {what}");
                if is_own_image(outline, axis, center) {
                    *[&mut expected.0, &mut expected.1][axis] = 0.;
                }
            }
            let (old, new) = (before[pressed][0], after[pressed][0]);
            assert!(
                near(new.0 - old.0, expected.0) && near(new.1 - old.1, expected.1),
                "contour {pressed} left the mouse: {what}"
            );
            assert_eq!(selected(&e), before.concat().len(), "{what}");
            key(&mut e, Key::Char('z'));
            assert_eq!(e.path(), path, "{what}");
        }
    }
    assert!(drags > 2000 && crossing > 300, "{drags} {crossing}");
}

/// Part of a symmetric drawing is selected, and a selected point, or an edge whose two ends are
/// selected, is dragged: what is held goes with the mouse, and the drawing stays symmetric.
#[test]
fn what_is_held_of_a_partial_selection_goes_with_the_mouse_in_any_symmetric_drawing() {
    let mut dice = Dice(11);
    let mut drags = 0;
    for round in 0..200 {
        let both = round % 2 == 1;
        let data = symmetric_drawing(&mut dice, both);
        let axes: &[usize] = if both { &[0, 1] } else { &[0] };
        let mut e = mirrored(&data, axes);
        let path = e.path();
        let centers = e.host.state.borrow().doc.axes;
        for c in 0..path.contours.len() {
            let n = path.contours[c].anchor_count();
            let held = dice.roll(path.contours[c].segments.len() as u64) as usize;
            // the held point and the next, which end the edge after it, and a few others
            let mut points: BTreeSet<Slot> = [(c, held), (c, (held + 1) % n)].into();
            for _ in 0..dice.roll(6) {
                let other = dice.roll(path.contours.len() as u64) as usize;
                let count = path.contours[other].anchor_count() as u64;
                points.insert((other, dice.roll(count) as usize));
            }
            if (0..n).all(|k| points.contains(&(c, k))) {
                continue;
            }
            let ends = [held, (held + 1) % n].map(|k| path.contours[c].anchor(k));
            let edge = path.contours[c].segments[held].split(ends[0], 0.45).0.end();
            for (from, moving) in [(ends[0], &ends[..1]), (edge, &ends[..])] {
                e.host.state.borrow_mut().zoom = 1.;
                {
                    let mut s = e.host.state.borrow_mut();
                    s.points.clone_from(&points);
                    s.pick = Some(Pick {
                        contour: c,
                        index: held,
                        part: selection::Part::Anchor,
                    });
                }
                let hit = e.host.state.borrow().point_at(from);
                let on_point = hit.is_some_and(|h| h.contour == c && h.index == held);
                // the edge of this contour, and not one that lies over it
                let on_edge = hit.is_none()
                    && matches!(hit_shape(&path.contours, from, 5.),
                        Some(ShapeHit::Edge { contour, segment, .. }) if contour == c && segment == held);
                if moving.len() == 1 && !on_point || moving.len() == 2 && !on_edge {
                    continue;
                }
                let travel = (dice.from(5, 40), dice.from(5, 40));
                drag(
                    &mut e,
                    from,
                    p(from.x + travel.0, from.y + travel.1),
                    plain(),
                );
                drags += 1;
                let what = format!("{data} {axes:?} {points:?} from {from:?} by {travel:?}");
                let after = anchors(&e);
                let mut images_held = false;
                for &axis in axes {
                    let center = centers[axis].unwrap();
                    assert!(is_own_image(&after, axis, center), "not symmetric: {what}");
                    let [a, b] = ends.map(|q| [q.x, q.y][axis]);
                    images_held |= moving.len() == 2 && (a + b - 2. * center).abs() < 1e-9;
                }
                for (k, q) in [held, (held + 1) % n].into_iter().zip(moving) {
                    let r = after[c][k];
                    let mut expected = (q.x + travel.0, q.y + travel.1);
                    for &axis in axes {
                        if ([q.x, q.y][axis] - centers[axis].unwrap()).abs() < 1e-9 {
                            *[&mut expected.0, &mut expected.1][axis] = [q.x, q.y][axis];
                        }
                    }
                    let followed = (r.0 - expected.0).hypot(r.1 - expected.1) < 1e-6;
                    assert!(followed || images_held, "{k} stayed behind: {what}");
                }
                key(&mut e, Key::Char('z'));
                assert_eq!(e.path(), path, "{what}");
            }
        }
    }
    assert!(drags > 1000, "{drags}");
}
