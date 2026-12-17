//! How `svg_editor::shapes` and `shape_contours` group contours into filled outlines with the
//! holes directly in them, and that both this and `hit_shape` stay quick on a large traced path.
//! The single contour under a point is covered by `svg_editor_hit_shape.rs`.
use agg_gui::svg_editor::{hit_shape, shape_contours, shapes, Contour, Path, Segment, ShapeHit};
use agg_gui::Point;
use std::time::Instant;

fn path(data: &str) -> Vec<Contour> {
    Path::parse(data).unwrap().contours
}

fn grouped(data: &str) -> Vec<Vec<usize>> {
    let contours = path(data);
    let all = shapes(&contours);
    // Any member finds its shape, and every contour is in exactly one.
    let mut seen = vec![0; contours.len()];
    for shape in &all {
        for &c in shape {
            seen[c] += 1;
            assert_eq!(&shape_contours(&contours, c), shape);
        }
    }
    assert!(seen.iter().all(|&n| n == 1), "{all:?}");
    assert!(shape_contours(&contours, contours.len()).is_empty());
    all
}

const OUTLINE: &str = "M-50 -50 H50 V50 H-50 Z ";
const HOLE: &str = "M-40 -40 V40 H40 V-40 Z ";
const ISLAND: &str = "M-30 -30 H30 V30 H-30 Z ";
const ISLAND_HOLE: &str = "M-20 -20 H20 V20 H-20 Z ";

#[test]
fn rings_and_islands_in_either_order() {
    let s = |parts: &[&str]| grouped(&parts.concat());
    assert_eq!(s(&[OUTLINE]), [[0]]);
    assert_eq!(s(&[OUTLINE, HOLE]), [[0, 1]]);
    assert_eq!(s(&[HOLE, OUTLINE]), [[1, 0]]);
    assert_eq!(s(&[OUTLINE, HOLE, ISLAND]), vec![vec![0, 1], vec![2]]);
    assert_eq!(s(&[ISLAND, HOLE, OUTLINE]), vec![vec![0], vec![2, 1]]);
    assert_eq!(s(&[ISLAND_HOLE, OUTLINE, ISLAND, HOLE]), [[1, 3], [2, 0]]);
    assert!(shapes(&[]).is_empty());
}

#[test]
fn neighbours_and_crossing_contours_are_shapes_of_their_own() {
    // Two holes in one outline, and a second outline beside it sharing a side.
    assert_eq!(
        grouped("M0 0 H50 V40 H0 Z M5 5 H20 V20 H5 Z M50 0 H90 V40 H50 Z M25 5 H40 V20 H25 Z"),
        vec![vec![0, 1, 3], vec![2]]
    );
    // Crosses the outline.
    assert_eq!(
        grouped("M0 0 H50 V40 H0 Z M30 10 H70 V30 H30 Z"),
        [[0], [1]]
    );
    // All its corners are inside the notched outline, but it spans the notch.
    assert_eq!(
        grouped("M0 0 H60 V40 H40 V10 H20 V40 H0 Z M5 20 H55 V30 H5 Z"),
        [[0], [1]]
    );
    // In the notch: inside the outline's box only.
    assert_eq!(
        grouped("M0 0 H60 V40 H40 V10 H20 V40 H0 Z M25 20 H35 V30 H25 Z"),
        [[0], [1]]
    );
    // In the unpainted part two crossing outlines share, so it is filled.
    assert_eq!(
        grouped("M0 0 H50 V40 H0 Z M30 0 H80 V40 H30 Z M35 10 H45 V30 H35 Z"),
        [[0], [1], [2]]
    );
    // Two holes that cross each other are both holes of the outline.
    assert_eq!(
        grouped("M0 0 H50 V40 H0 Z M5 5 H30 V30 H5 Z M20 10 H45 V35 H20 Z"),
        [[0, 1, 2]]
    );
}

#[test]
fn curves_count_between_their_anchors() {
    // The hole's anchors are inside; its sides bulge to x = 30 and -30.
    let hole = "M0 -10 C40 -10 40 10 0 10 C-40 10 -40 -10 0 -10 Z";
    for (half, inside) in [(50, true), (31, true), (29, false)] {
        let square = format!("M-{half} -50 H{half} V50 H-{half} Z ");
        let expected = if inside {
            vec![vec![0, 1]]
        } else {
            vec![vec![0], vec![1]]
        };
        assert_eq!(grouped(&(square + hole)), expected, "half width {half}");
    }
    // Corners outside the straight line between the outline's anchors but inside its curve.
    let dome = "M0 0 Q50 100 100 0 Z M45 20 H55 V45 H45 Z";
    assert_eq!(grouped(dome), [[0, 1]]);
}

#[test]
fn touching_counts_as_inside_and_coincident_contours_pair_up() {
    // A corner, part of a side and a whole side on the outline.
    for hole in [
        "M0 20 L20 10 L20 30 Z",
        "M0 10 H20 V30 H0 Z",
        "M0 0 H20 V40 H0 Z",
    ] {
        assert_eq!(grouped(&format!("M0 0 H50 V40 H0 Z {hole}")), [[0, 1]]);
    }
    // Over the outline by less than rounded coordinates are out, then by more.
    assert_eq!(
        grouped("M0 0 H50 V40 H0 Z M-.002 9 H20 V30 H-.002 Z"),
        [[0, 1]]
    );
    assert_eq!(
        grouped("M0 0 H50 V40 H0 Z M-.1 9 H20 V30 H-.1 Z"),
        [[0], [1]]
    );
    // A copy cancels the one before it, whichever way round it runs; a third is filled again.
    assert_eq!(grouped(&[HOLE, HOLE].concat()), [[0, 1]]);
    assert_eq!(
        grouped(&[HOLE, "M40 40 V-40 H-40 V40 Z ", HOLE, OUTLINE].concat()),
        vec![vec![1, 2], vec![3, 0]]
    );
    // An outline drawn round a gap with a slit to it, and a plug that fills the gap exactly.
    assert_eq!(
        grouped("M0 0 H40 V40 H0 V20 H10 V30 H30 V10 H10 V20 H0 Z M10 10 H30 V30 H10 Z"),
        [[0], [1]]
    );
}

#[test]
fn open_contours_stand_alone() {
    let open = "M-30 -30 H30 V30 H-30 ";
    assert_eq!(
        grouped(&[OUTLINE, open, ISLAND_HOLE].concat()),
        vec![vec![0, 2], vec![1]]
    );
    assert_eq!(grouped(open), [[0]]);
}

/// Two overlapping rings, as outline and hole circles: 0 and 1 around x = 0, 2 and 3 around 60.
fn overlapping_rings() -> Vec<Contour> {
    [(0., 50.), (0., 40.), (60., 50.), (60., 40.)]
        .map(|(x, r)| blob((x, 0.), r, 24, true))
        .to_vec()
}

const BAR_OVER_RING: &str = "M0 0 H100 V100 H0 Z M20 20 H80 V80 H20 Z M-20 35 H120 V65 H-20 Z";

/// What a click on a fill may rely on: there is a body exactly where the even-odd fill paints,
/// it names the outline of one of the path's shapes, and that shape by itself fills the point.
/// Says which contour it named.
fn check_click(contours: &[Contour], all: &[Vec<usize>], p: Point) -> Option<usize> {
    let covers = |c: &Contour| hit_shape(std::slice::from_ref(c), p, 0.).is_some();
    let painted = contours.iter().filter(|c| covers(c)).count() % 2 == 1;
    let contour = match hit_shape(contours, p, 0.) {
        Some(ShapeHit::Body { contour }) => contour,
        None => {
            assert!(!painted, "no body on the fill at {p:?}");
            return None;
        }
        edge => panic!("unexpected {edge:?}"),
    };
    assert!(painted, "body {contour} off the fill at {p:?}");
    let shape = all.iter().find(|s| s.contains(&contour)).unwrap();
    assert_eq!(shape[0], contour, "not an outline at {p:?}");
    let count = shape.iter().filter(|&&c| covers(&contours[c])).count();
    assert_eq!(count % 2, 1, "shape {shape:?} does not fill {p:?}");
    Some(contour)
}

/// Checks a grid of clicks over the path and returns how many found a body.
fn check_clicks(contours: &[Contour]) -> usize {
    let all = shapes(contours);
    let mut bodies = 0;
    for i in 0..60 {
        for j in 0..50 {
            let p = Point::new(-105.3 + i as f64 * 5.13, -101.7 + j as f64 * 4.41);
            bodies += usize::from(check_click(contours, &all, p).is_some());
        }
    }
    bodies
}

#[test]
fn a_click_on_a_fill_finds_a_shape_filled_there() {
    for data in [
        "M0 0 C40 -30 80 -30 120 0 V120 H0 Z M20 20 Q60 0 100 20 V100 H20 Z M30 30 V90 H90 V30 Z \
         M40 40 H60 V60 H40 Z M130 0 H200 V100 H130 Z M140 10 V90 H190 V10 Z",
        BAR_OVER_RING,
        // A bow tie round a hole, with an island in it: the two loops' signed areas cancel.
        "M0 0 L100 100 V0 L0 100 Z M5 20 H30 V80 H5 Z M8 40 H20 V60 H8 Z",
        // A ring drawn as one contour with a slit, and a circle in its metal round the gap.
        "M0 0 H100 V50 H70 V30 H30 V70 H70 V50 H100 V100 H0 Z M15 15 H85 V85 H15 Z \
         M40 40 H60 V60 H40 Z",
    ] {
        assert!(check_clicks(&path(data)) > 50, "{data}");
    }
    assert!(check_clicks(&overlapping_rings()) > 50);
}

/// The smallest contour around a click can be the hole of a shape that does not fill it. The
/// answer is the shape that does.
#[test]
fn where_shapes_cross_the_one_that_fills_the_point_is_named() {
    let rings = overlapping_rings();
    let all = shapes(&rings);
    assert_eq!(all, [[0, 1], [2, 3]]);
    assert_eq!(check_click(&rings, &all, Point::new(45., 0.5)), Some(0));
    assert_eq!(check_click(&rings, &all, Point::new(15., 0.5)), Some(2));
    let bar = path(BAR_OVER_RING);
    let all = shapes(&bar);
    assert_eq!(all, vec![vec![0, 1], vec![2]]);
    assert_eq!(check_click(&bar, &all, Point::new(50., 50.)), Some(2));
    // Where three outlines cross, the smallest; of equal ones, the later.
    let three = path("M0 0 H90 V90 H0 Z M10 10 H60 V60 H10 Z M-5 20 H95 V50 H-5 Z");
    assert_eq!(
        check_click(&three, &shapes(&three), Point::new(50., 55.)),
        None
    );
    let equal = path("M0 0 H90 V90 H0 Z M20 10 V100 H110 V10 Z M10 20 H100 V110 H10 Z");
    let all = shapes(&equal);
    assert_eq!(all.len(), 3);
    assert_eq!(check_click(&equal, &all, Point::new(50., 50.)), Some(2));
}

/// Rings, discs, bow ties and slit rings thrown on top of each other in any order and direction.
#[test]
fn clicks_on_random_crossing_shapes_agree_with_the_grouping() {
    let mut seed = 7_u64;
    let mut random = |n: u64| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) % n
    };
    let mut bodies = 0;
    for _ in 0..60 {
        let mut contours: Vec<Contour> = Vec::new();
        for _ in 0..2 + random(5) {
            let center = (random(140) as f64 - 40., random(100) as f64 - 40.);
            let r = 20. + random(50) as f64;
            let at = |x: f64, y: f64| Point::new(center.0 + x * r, center.1 + y * r);
            match random(6) {
                0 => contours.push(path("M-1 -1 L1 1 V-1 L-1 1 Z")[0].map(|p| at(p.x, p.y))),
                1 => {
                    let slit = "M-1 -1 H1 V0 H.5 V-.5 H-.5 V.5 H.5 V0 H1 V1 H-1 Z";
                    contours.push(path(slit)[0].map(|p| at(p.x, p.y)));
                }
                _ => contours.push(blob(center, r, 16, random(2) == 0)),
            }
            for part in [0.8, 0.55, 0.3].into_iter().take(random(4) as usize) {
                let mut inner = blob(center, r * part, 12, random(2) == 0);
                if random(2) == 0 {
                    inner = inner.map(|p| Point::new(2. * center.0 - p.x, p.y));
                }
                contours.push(inner);
            }
        }
        for i in (1..contours.len()).rev() {
            contours.swap(i, random(i as u64 + 1) as usize);
        }
        bodies += check_clicks(&contours);
    }
    assert!(bodies > 20_000, "{bodies}");
}

/// Polygons on a coarse grid, crossing themselves freely: most share corners and sides with each
/// other, and some are the same one twice.
#[test]
fn clicks_on_random_touching_shapes_agree_with_the_grouping() {
    let mut seed = 11_u64;
    let mut random = |n: u64| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) % n
    };
    let mut bodies = 0;
    for _ in 0..60 {
        let contours: Vec<Contour> = (0..2 + random(7))
            .map(|_| {
                let mut x = || random(6) as f64 * 40. - 80.;
                let points = if x() < 0. {
                    vec![(x(), x()), (x(), x()), (x(), x()), (x(), x()), (x(), x())]
                } else {
                    let (a, b, c, d) = (x(), x(), x(), x());
                    vec![(a, b), (c, b), (c, d), (a, d)]
                };
                let mut c = Contour::new(Point::new(points[0].0, points[0].1));
                c.segments = points[1..]
                    .iter()
                    .map(|&(x, y)| Segment::Line(Point::new(x, y)))
                    .collect();
                c.closed = true;
                c
            })
            .collect();
        bodies += check_clicks(&contours);
    }
    assert!(bodies > 20_000, "{bodies}");
}

/// A contour with a point that is not a number cannot be placed, so it stands alone, and the
/// others are grouped as if it were not there.
#[test]
fn contours_that_are_not_finite_stand_alone() {
    let outline = blob((0., 0.), 50., 164, false);
    let hole = blob((0., 0.), 20., 12, true);
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut broken = Contour::new(Point::new(bad, bad));
        broken.closed = true;
        broken.segments = [(bad, bad), (49.99, 0.), (1., 1.)]
            .map(|(x, y)| Segment::Line(Point::new(x, y)))
            .to_vec();
        let mut one_axis = outline.clone();
        one_axis.segments[3] = Segment::Line(Point::new(3., bad));
        let contours = [outline.clone(), broken, hole.clone(), one_axis];
        let all = shapes(&contours);
        assert_eq!(all, vec![vec![0, 2], vec![1], vec![3]]);
        assert_eq!(check_click(&contours, &all, Point::new(30., 1.)), Some(0));
        assert_eq!(check_click(&contours, &all, Point::new(2., 5.)), None);
    }
    // Finite, but too big to measure: no answer is promised, only that there is one.
    let huge = outline.map(|p| Point::new(p.x * 3e306, p.y * 3e306));
    let curved = blob((0., 0.), 1.7e308, 5, true);
    let contours = [huge, outline, curved];
    assert_eq!(shapes(&contours).iter().flatten().count(), 3);
    hit_shape(&contours, Point::new(1., 2.), 5.);
}

/// A wavy loop as a tracer writes it, with `n` short curves or lines.
fn blob(center: (f64, f64), radius: f64, n: usize, curves: bool) -> Contour {
    let at = |t: f64| {
        let a = t / n as f64 * std::f64::consts::TAU;
        let r = radius * (1. + 0.02 * (a * 23.).sin());
        Point::new(center.0 + r * a.cos(), center.1 + r * a.sin())
    };
    let mut c = Contour::new(at(0.));
    c.closed = true;
    for i in 1..=n {
        // The last one ends exactly on the start.
        let (t, end) = (i as f64, at((i % n) as f64));
        c.segments.push(if curves {
            Segment::Cubic(at(t - 0.67), at(t - 0.33), end)
        } else {
            Segment::Line(end)
        });
    }
    c
}

/// 601 contours and 47 000 segments: an outline, 300 holes each with an island in it; and rings
/// within rings, where every box holds the next. A mouse move has to fit many times into a 16 ms
/// frame, a press into about one. The limits leave room for a busy machine and catch a return to
/// testing every sample or every pair, which takes hundreds of times longer.
#[test]
fn large_traced_paths_stay_quick() {
    let mut scattered = vec![blob((0., 0.), 1000., 5000, true)];
    for i in 0..300 {
        let center = (-560. + (i % 20) as f64 * 59., -560. + (i / 20) as f64 * 80.);
        scattered.push(blob(center, 25., 100, true));
        scattered.push(blob(center, 15., 40, true));
    }
    let rings: Vec<_> = (0..200)
        .map(|i| blob((0., 0.), 1000. - i as f64 * 4.5, 500, i % 2 == 0))
        .collect();
    for (name, contours, count) in [("scattered", scattered, 301), ("rings", rings, 100)] {
        let segments: usize = contours.iter().map(|c| c.segments.len()).sum();
        let start = Instant::now();
        let found = shapes(&contours);
        let grouping = start.elapsed();
        assert_eq!(found.len(), count, "{name}");
        let start = Instant::now();
        let mut bodies = 0;
        for i in 0..400 {
            let p = Point::new(-900. + (i % 20) as f64 * 91., -900. + (i / 20) as f64 * 89.);
            bodies += usize::from(hit_shape(&contours, p, 0.5).is_some());
        }
        let hit = start.elapsed() / 400;
        assert!(bodies > 50);
        eprintln!(
            "{name}: {} contours, {segments} segments: shapes {grouping:?}, hit_shape {hit:?}",
            contours.len()
        );
        assert!(grouping.as_millis() < 2000, "{name}: {grouping:?}");
        assert!(hit.as_millis() < 20, "{name}: {hit:?}");
    }
}

/// A page of separate small outlines, every third with a hole. The cost has to follow their
/// number, not the number of pairs.
#[test]
fn many_separate_contours_stay_quick() {
    for n in [1_000, 10_000, 30_000] {
        let contours: Vec<_> = (0..n)
            .map(|i| {
                let cell = i / 4 * 3 + (i % 4).min(2);
                let r = if i % 4 == 3 { 2. } else { 4. };
                let at = ((cell % 150) as f64 * 10., (cell / 150) as f64 * 10.);
                blob(at, r, 12, i % 2 == 0)
            })
            .collect();
        let start = Instant::now();
        let found = shapes(&contours);
        let took = start.elapsed();
        assert_eq!(found.len(), n / 4 * 3);
        assert_eq!(found[2], [2, 3]);
        eprintln!("{n} separate contours: shapes {took:?}");
        assert!(took.as_millis() < 4000, "{n}: {took:?}");
    }
}
