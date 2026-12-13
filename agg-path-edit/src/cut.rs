//! Split the selected half of an unmatched contour at the axis and weld
//! each cut to its return walk. A detached island gets one reflected copy.
use super::{Anchor, Contour, Point};

fn reflect(p: Point) -> Point {
    p.reflected()
}
fn side_of(x: f64) -> i32 {
    if x > 0. {
        1
    } else if x < 0. {
        -1
    } else {
        0
    }
}

pub(super) fn rebuild(c: &Contour, kept_side: f64, eps: f64) -> Vec<Contour> {
    let mut anchors = c.anchors.clone();
    for a in &mut anchors {
        if a.position.x.abs() <= eps {
            a.position.x = 0.;
        }
    }
    let is_closed = c.is_closed;
    let has_kept = anchors.iter().any(|a| a.position.x * kept_side > 0.);
    let has_other = anchors.iter().any(|a| a.position.x * kept_side < 0.);
    let on_axis = anchors.iter().filter(|a| a.position.x == 0.).count();
    let rests = on_axis >= if is_closed { 2 } else { 1 };
    let side = match (has_kept, has_other) {
        (true, true) => Some(kept_side),
        (true, false) => rests.then_some(kept_side),
        (false, true) => rests.then_some(-kept_side),
        (false, false) => {
            if anchors.len() < 2 || bulge_side(&anchors, kept_side).is_none() {
                return vec![Contour { anchors, is_closed }];
            }
            bulge_side(&anchors, kept_side)
        }
    };
    if let Some(side) = side {
        let cut = cut_at_axis(&anchors, is_closed, side);
        let runs = mirror_runs(&cut, is_closed, side);
        if !runs.is_empty() {
            return runs;
        }
    }
    let reflection = reflect_reversed(&anchors, is_closed);
    vec![
        Contour { anchors, is_closed },
        Contour {
            anchors: reflection,
            is_closed,
        },
    ]
}

/// The side of a contour all of whose points lie on the axis that its curves bulge into, `kept`
/// first, or `None` for one that runs along the axis.
fn bulge_side(anchors: &[Anchor], kept_side: f64) -> Option<f64> {
    let handle_sides: Vec<i32> = anchors
        .iter()
        .flat_map(|anchor| [anchor.incoming_handle, anchor.outgoing_handle])
        .flatten()
        .map(|handle| side_of(handle.x * kept_side))
        .collect();

    if handle_sides.contains(&1) {
        Some(kept_side)
    } else if handle_sides.contains(&-1) {
        Some(-kept_side)
    } else {
        None
    }
}

fn reflect_turned(a: &Anchor) -> Anchor {
    a.mirror(true)
}
/// The reflection of a contour, walked the other way round so it winds the same way as the
/// original (a reflection alone would turn a shape into a hole).
fn reflect_reversed(anchors: &[Anchor], is_closed: bool) -> Vec<Anchor> {
    let mut reflected: Vec<Anchor> = anchors.iter().rev().map(reflect_turned).collect();
    if is_closed && !reflected.is_empty() {
        // a closed contour keeps the point it starts from
        reflected.rotate_right(1);
    }
    reflected
}

/// The contour with a point added wherever a segment runs from one side of the axis straight to
/// the other, and every point within reach of the axis put exactly on it.
fn cut_at_axis(anchors: &[Anchor], is_closed: bool, kept_side: f64) -> Vec<Anchor> {
    let side = |position: Point| side_of(position.x * kept_side);
    let count = anchors.len();
    let segments = if is_closed {
        count
    } else {
        count.saturating_sub(1)
    };

    let mut working: Vec<Anchor> = anchors.to_vec();
    // each segment's crossing, added after the anchor it leaves
    let mut inserted: Vec<Option<Anchor>> = vec![None; count];

    for i in 0..segments {
        let j = (i + 1) % count;
        if side(anchors[i].position) * side(anchors[j].position) >= 0 {
            continue;
        }

        let (leaving, crossing, arriving) = split_at_axis(&anchors[i], &anchors[j]);
        working[i].outgoing_handle = leaving;
        working[j].incoming_handle = arriving;
        inserted[i] = Some(crossing);
    }

    let mut cut = Vec::with_capacity(count * 2);
    for (anchor, crossing) in working.into_iter().zip(inserted) {
        cut.push(anchor);
        if let Some(crossing) = crossing {
            cut.push(crossing);
        }
    }

    cut
}

/// Splits the segment from `from` to `to` where it crosses x = 0: the new handle leaving `from`,
/// the point on the axis with its handles, and the new handle arriving at `to`.
fn split_at_axis(from: &Anchor, to: &Anchor) -> (Option<Point>, Anchor, Option<Point>) {
    if from.outgoing_handle.is_none() && to.incoming_handle.is_none() {
        let t = from.position.x / (from.position.x - to.position.x);
        let crossing = lerp(from.position, to.position, t);
        return (None, Anchor::new(Point::new(0.0, crossing.y), -1), None);
    }

    let p0 = from.position;
    let p1 = from.outgoing_handle.unwrap_or(p0);
    let p3 = to.position;
    let p2 = to.incoming_handle.unwrap_or(p3);

    // x(0) and x(1) lie on opposite sides of the axis, so halving the interval always keeps a
    // crossing inside it; sixty halvings are past what an f64 can tell apart
    let x_at = |t: f64| cubic_point(p0, p1, p2, p3, t).x;
    let starts_negative = x_at(0.0) < 0.0;
    let (mut low, mut high) = (0.0f64, 1.0f64);
    for _ in 0..60 {
        let middle = (low + high) * 0.5;
        if (x_at(middle) < 0.0) == starts_negative {
            low = middle;
        } else {
            high = middle;
        }
    }
    let t = (low + high) * 0.5;

    // de Casteljau at t: the two halves of the curve, meeting at s
    let q0 = lerp(p0, p1, t);
    let q1 = lerp(p1, p2, t);
    let q2 = lerp(p2, p3, t);
    let r0 = lerp(q0, q1, t);
    let r1 = lerp(q1, q2, t);
    let s = lerp(r0, r1, t);

    let mut crossing = Anchor::new(Point::new(0.0, s.y), -1);
    crossing.incoming_handle = Some(r0);
    crossing.outgoing_handle = Some(r1);

    (
        from.outgoing_handle.map(|_| q0),
        crossing,
        to.incoming_handle.map(|_| q2),
    )
}

fn lerp(a: Point, b: Point, t: f64) -> Point {
    Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

fn cubic_point(p0: Point, p1: Point, p2: Point, p3: Point, t: f64) -> Point {
    let q0 = lerp(p0, p1, t);
    let q1 = lerp(p1, p2, t);
    let q2 = lerp(p2, p3, t);
    lerp(lerp(q0, q1, t), lerp(q1, q2, t), t)
}

/// Whether a run between two points on the axis leaves the axis on the kept side: by its first
/// point off the axis, or for a single segment by the handles that bow it out.
fn run_is_kept(run: &[Anchor], kept_side: f64) -> bool {
    let side = |position: Point| side_of(position.x * kept_side);
    if run.len() > 2 {
        return side(run[1].position) > 0;
    }
    [run[0].outgoing_handle, run[run.len() - 1].incoming_handle]
        .into_iter()
        .flatten()
        .any(|handle| side(handle) > 0)
}

/// Every run of the cut contour that leaves the axis on the kept side, joined to its reflection.
/// A run between two points on the axis closes into a contour of its own; a run from the axis to
/// an end of an open contour becomes an open contour running out to the reflected end.
fn mirror_runs(cut: &[Anchor], is_closed: bool, kept_side: f64) -> Vec<Contour> {
    let side = |anchor: &Anchor| side_of(anchor.position.x * kept_side);
    let count = cut.len();
    let mut output = Vec::new();

    if is_closed {
        let Some(first_axis) = cut.iter().position(|anchor| side(anchor) == 0) else {
            return output;
        };
        let rotated: Vec<Anchor> = (0..=count)
            .map(|offset| cut[(first_axis + offset) % count].clone())
            .collect();

        let mut start = 0;
        for end in 1..rotated.len() {
            if side(&rotated[end]) != 0 {
                continue;
            }
            let run = &rotated[start..=end];
            if run_is_kept(run, kept_side) {
                output.push(close_run(run));
            }
            start = end;
        }
        return output;
    }

    let axis_points: Vec<usize> = (0..count).filter(|&i| side(&cut[i]) == 0).collect();
    let (Some(&first_axis), Some(&last_axis)) = (axis_points.first(), axis_points.last()) else {
        return output;
    };

    // the run from the contour's start to its first axis point, walked out from the axis
    if first_axis > 0 && side(&cut[0]) > 0 {
        let run: Vec<Anchor> = cut[..=first_axis].iter().rev().map(turn).collect();
        output.push(open_run(&run));
    }

    for pair in axis_points.windows(2) {
        let run = &cut[pair[0]..=pair[1]];
        if run_is_kept(run, kept_side) {
            output.push(close_run(run));
        }
    }

    if last_axis + 1 < count && side(&cut[count - 1]) > 0 {
        output.push(open_run(&cut[last_axis..]));
    }

    output
}

/// An anchor of a run being walked the other way: same place, handles swapped.
fn turn(anchor: &Anchor) -> Anchor {
    let mut turned = anchor.clone();
    turned.incoming_handle = anchor.outgoing_handle;
    turned.outgoing_handle = anchor.incoming_handle;
    turned
}

/// A run from one axis point to another, closed with its reflection walked back.
fn close_run(run: &[Anchor]) -> Contour {
    let last = run.len() - 1;
    let mut anchors: Vec<Anchor> = run[..last].to_vec();
    let mut end = run[last].clone();

    // a point on the axis is its own reflection, so the handle on the kept side decides both
    anchors[0].incoming_handle = anchors[0].outgoing_handle.map(reflect);
    end.outgoing_handle = end.incoming_handle.map(reflect);
    anchors.push(end);

    anchors.extend(run[1..last].iter().rev().map(reflect_turned));

    Contour {
        anchors,
        is_closed: true,
    }
}

/// A run from an axis point out to an open contour's end, joined at the axis to its reflection.
fn open_run(run: &[Anchor]) -> Contour {
    let mut anchors: Vec<Anchor> = run[1..].iter().rev().map(reflect_turned).collect();

    let mut axis_point = run[0].clone();
    axis_point.incoming_handle = axis_point.outgoing_handle.map(reflect);
    anchors.push(axis_point);
    anchors.extend(run[1..].iter().cloned());

    Contour {
        anchors,
        is_closed: false,
    }
}
