//! Which contour's fill `svg_editor::hit_shape` reports under a point: the innermost one where the
//! even-odd rule paints, whatever order and direction the contours are stored in. How contours
//! group into shapes is covered by `svg_editor_shapes.rs`.
use agg_gui::svg_editor::{hit_shape, Contour, Path, Segment, ShapeHit};
use agg_gui::Point;

fn path(data: &str) -> Vec<Contour> {
    Path::parse(data).unwrap().contours
}

fn square(center: (f64, f64), half: f64) -> Contour {
    let (x, y) = center;
    let mut c = Contour::new(Point::new(x - half, y - half));
    c.segments = [(half, -half), (half, half), (-half, half)]
        .map(|(u, v)| Segment::Line(Point::new(x + u, y + v)))
        .to_vec();
    c.closed = true;
    c
}

/// The same line-only outline walked the other way.
fn reversed(c: &Contour) -> Contour {
    let mut points: Vec<_> = (0..=c.segments.len()).map(|i| c.anchor(i)).collect();
    points.reverse();
    let mut out = Contour::new(points[0]);
    out.segments = points[1..].iter().copied().map(Segment::Line).collect();
    out.closed = c.closed;
    out
}

fn body(contours: &[Contour], x: f64, y: f64) -> Option<usize> {
    match hit_shape(contours, Point::new(x, y), 1.) {
        Some(ShapeHit::Body { contour }) => Some(contour),
        None => None,
        edge => panic!("unexpected edge hit {edge:?}"),
    }
}

/// Outline, hole, island and the hole in the island, stored in every order and with every mix of
/// windings: each band answers with the contour that bounds it, and the holes answer nothing.
#[test]
fn nested_fills_do_not_depend_on_storage_order_or_winding() {
    let halves = [50., 40., 30., 20.];
    for code in 0..256 {
        let order: Vec<usize> = (0..4).map(|i| (code >> (2 * i)) & 3).collect();
        if (0..4).any(|v| !order.contains(&v)) {
            continue;
        }
        for winding in 0..16 {
            let contours: Vec<_> = order
                .iter()
                .map(|&v| {
                    let c = square((0., 0.), halves[v]);
                    if winding >> v & 1 == 1 {
                        reversed(&c)
                    } else {
                        c
                    }
                })
                .collect();
            let stored = |v: usize| order.iter().position(|&o| o == v);
            assert_eq!(body(&contours, 45., 3.), stored(0), "outline, {order:?}");
            assert_eq!(body(&contours, 35., 3.), None, "hole, {order:?}");
            assert_eq!(body(&contours, 25., 3.), stored(2), "island, {order:?}");
            assert_eq!(body(&contours, 0., 3.), None, "island's hole, {order:?}");
        }
    }
}

#[test]
fn side_by_side_and_crossing_fills() {
    let contours = [
        square((0., 0.), 20.),
        square((100., 0.), 20.),
        // Crosses the second one.
        square((120., 0.), 15.),
        // Wholly inside the lens those two share, which is itself unpainted.
        square((112., 0.), 3.),
    ];
    assert_eq!(body(&contours, 0., 3.), Some(0));
    assert_eq!(body(&contours, 90., 3.), Some(1));
    assert_eq!(body(&contours, 130., 3.), Some(2));
    assert_eq!(body(&contours, 107., 8.), None);
    assert_eq!(body(&contours, 112., 0.5), Some(3));
    assert_eq!(body(&contours, 60., 0.), None);
}

/// Coincident contours: the later one counts as the inner one, however each is walked.
#[test]
fn equal_areas_answer_with_the_later_contour() {
    let outer = square((0.1, 0.3), 50.7);
    let inner = square((0.1, 0.3), 20.3);
    for (a, b) in [
        (inner.clone(), reversed(&inner)),
        (reversed(&inner), inner.clone()),
    ] {
        assert_eq!(
            body(&[a.clone(), outer.clone(), b.clone()], 3., 3.),
            Some(2)
        );
        assert_eq!(body(&[outer.clone(), a, b], 3., 3.), Some(2));
    }
}

#[test]
fn curved_holes_are_judged_on_the_curve() {
    // The hole's anchors span a 20-unit-high strip; its sides bulge out to x = -30 and 30.
    let contours =
        path("M-50 -50 H50 V50 H-50 Z M0 -10 C40 -10 40 10 0 10 C-40 10 -40 -10 0 -10 Z");
    assert_eq!(body(&contours, 25., 0.), None);
    assert_eq!(body(&contours, -25., 0.), None);
    // Inside the control points' box but beyond the curve.
    assert_eq!(body(&contours, 36., 0.), Some(0));
}

#[test]
fn open_contours_have_no_fill_and_hide_none() {
    let mut contours = vec![square((0., 0.), 50.), square((0., 0.), 20.)];
    contours[1].closed = false;
    assert_eq!(body(&contours, 0., 3.), Some(0));
    contours.swap(0, 1);
    assert_eq!(body(&contours, 0., 3.), Some(1));
}

/// Skipping far-off segments must not change which edge wins, where on it, or the parity: compare
/// with a plain walk over every sample of every segment.
#[test]
fn edges_match_a_walk_over_every_sample() {
    let contours = path(
        "M0 0 C40 -30 80 30 120 0 Q160 60 120 120 L60 90 L0 120 Z \
         M30 30 C60 10 90 50 80 70 C60 90 20 80 30 30 Z M50 45 L70 45 L60 60 Z \
         M-10 60 Q60 10 130 60",
    );
    for radius in [0., 0.5, 5., 40.] {
        for i in 0..40 {
            for j in 0..40 {
                let p = Point::new(-20. + i as f64 * 4.3, -25. + j as f64 * 4.1);
                let hit = hit_shape(&contours, p, radius);
                let (edge, filled) = plain_walk(&contours, p, radius);
                match hit {
                    Some(ShapeHit::Edge { .. }) => assert_eq!(hit, edge, "{p:?} r {radius}"),
                    _ => {
                        assert_eq!(edge, None, "{p:?} r {radius}");
                        assert_eq!(hit.is_some(), filled, "{p:?} r {radius}");
                    }
                }
            }
        }
    }
}

fn plain_walk(contours: &[Contour], p: Point, radius: f64) -> (Option<ShapeHit>, bool) {
    let (mut best, mut edge, mut filled) = (radius, None, false);
    for (contour, c) in contours.iter().enumerate().rev() {
        let mut segments = c.segments.clone();
        if c.closed && segments.last().map(|s| s.end()) != Some(c.start) {
            segments.push(Segment::Line(c.start));
        }
        for (segment, s) in segments.into_iter().enumerate() {
            let start = c.anchor(segment);
            let n = if matches!(s, Segment::Line(_)) { 1 } else { 64 };
            let mut a = start;
            for j in 1..=n {
                let b = s.split(start, j as f64 / n as f64).0.end();
                let (x, y) = (b.x - a.x, b.y - a.y);
                if (a.y > p.y) != (b.y > p.y) && p.x < a.x + x * (p.y - a.y) / y {
                    filled ^= c.closed;
                }
                let f = ((p.x - a.x) * x + (p.y - a.y) * y) / (x * x + y * y).max(f64::EPSILON);
                let f = f.clamp(0., 1.);
                let d = (p.x - (a.x + f * x)).hypot(p.y - (a.y + f * y));
                if d < best {
                    best = d;
                    let t = ((j - 1) as f64 + f) / n as f64;
                    edge = Some(ShapeHit::Edge {
                        contour,
                        segment,
                        t,
                    });
                }
                a = b;
            }
        }
    }
    (edge, filled)
}
