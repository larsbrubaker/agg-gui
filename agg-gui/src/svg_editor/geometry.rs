//! Screen-space picking and exact subdivision. Indices refer to original
//! segments, including the implicit closing line, never tessellation samples. A fill is picked as
//! its shape's outline here; `nesting` says which contours make up a shape.
use super::nesting::filling_outline;
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShapeHit {
    Edge {
        contour: usize,
        segment: usize,
        t: f64,
    },
    /// The outline of the shape that fills the point; see [`hit_shape`].
    Body { contour: usize },
}

impl ShapeHit {
    pub fn anchors(self, contours: &[Contour]) -> (usize, Vec<usize>) {
        match self {
            Self::Edge {
                contour, segment, ..
            } => {
                let n = contours[contour].anchor_count();
                (contour, vec![segment, (segment + 1) % n])
            }
            Self::Body { contour } => (contour, (0..contours[contour].anchor_count()).collect()),
        }
    }
}

impl Segment {
    pub fn split(self, start: Point, t: f64) -> (Self, Self) {
        let mix = |a: Point, b: Point| Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
        match self {
            Self::Line(b) => (Self::Line(mix(start, b)), self),
            Self::Quadratic(h, b) => {
                let (u, v) = (mix(start, h), mix(h, b));
                (Self::Quadratic(u, mix(u, v)), Self::Quadratic(v, b))
            }
            Self::Cubic(h, k, b) => {
                let (u, v, w) = (mix(start, h), mix(h, k), mix(k, b));
                let (l, r) = (mix(u, v), mix(v, w));
                (Self::Cubic(u, l, mix(l, r)), Self::Cubic(r, w, b))
            }
        }
    }
}

impl Contour {
    pub fn subdivide(&mut self, index: usize, t: f64) -> bool {
        if !(t > 0. && t < 1.) {
            return false;
        }
        if let Some(&s) = self.segments.get(index) {
            let (a, b) = s.split(self.anchor(index), t);
            self.segments[index] = b;
            self.segments.insert(index, a);
        } else if self.closed && !self.welded() && index == self.segments.len() && index > 0 {
            self.segments
                .push(Segment::Line(self.start).split(self.anchor(index), t).0);
        } else {
            return false;
        }
        true
    }
}

/// What a press at `p` picks: the nearest edge closer than `radius`, with the front (later) contour
/// winning ties, otherwise the fill.
///
/// The fill is painted even-odd, so there is a body exactly where an odd number of closed
/// contours contain `p`; a hole has none. Its contour is the outline of a shape that by itself
/// fills `p`, as [`shapes`] groups the path: an odd number of that shape's contours contain `p`.
/// Where shapes do not cross, only one does. Where several do, it is the one whose outline has
/// the smallest area, and of equal ones the later. Neither the storage order of nested contours
/// nor the direction they are drawn in matters. Pass the contour to [`shape_contours`] for the
/// holes that go with it.
///
/// Open contours have no fill and can only be picked on the stroke. Nor does a contour with a
/// coordinate that is not finite.
///
/// This is cheap enough for every mouse move: contours and segments whose control points all lie
/// out of reach are passed over without being flattened. Only where three or more contours lie
/// around `p`, and only near the smallest of them, are their outlines compared. The whole
/// grouping is worked out for those contours alone, and only where they cross or coincide.
pub fn hit_shape(contours: &[Contour], p: Point, radius: f64) -> Option<ShapeHit> {
    let mut edge = None;
    let mut around: Vec<(usize, bool)> = Vec::new();
    let mut best = radius;
    for (contour, c) in contours.iter().enumerate().rev() {
        let (lo, hi) = bounds(c.points());
        // A hole may stick out of its outline by a rounding tolerance (see `nesting`), so the
        // grouping also needs the contours that `p` is only just outside of. This is some times
        // that tolerance.
        let beside = if c.closed {
            distance(lo, hi) * 1e-3
        } else {
            0.
        };
        if !reaches((lo, hi), p, best.max(beside)) {
            continue;
        }
        let mut inside = false;
        let mut nearest = f64::INFINITY;
        for (segment, (start, s)) in c.sides().enumerate() {
            // A curve stays inside the box of its control points.
            let (lo, hi) = bounds(std::iter::once(start).chain(s.points()));
            if !reaches((lo, hi), p, best.max(beside)) {
                // Too far for an edge. Seen from `p` towards +x, all of it is crossed as often as
                // the line between its ends.
                if p.x < lo.x && (start.y > p.y) != (s.end().y > p.y) {
                    inside = !inside;
                }
                continue;
            }
            let n = if matches!(s, Segment::Line(_)) { 1 } else { 64 };
            let mut a = start;
            for j in 1..=n {
                let b = s.split(start, j as f64 / n as f64).0.end();
                let (x, y) = (b.x - a.x, b.y - a.y);
                if (a.y > p.y) != (b.y > p.y) && p.x < a.x + x * (p.y - a.y) / y {
                    inside = !inside;
                }
                let f = (((p.x - a.x) * x + (p.y - a.y) * y) / (x * x + y * y).max(f64::EPSILON))
                    .clamp(0., 1.);
                let d = distance(p, Point::new(a.x + f * x, a.y + f * y));
                nearest = nearest.min(d);
                if d < best {
                    best = d;
                    edge = Some(ShapeHit::Edge {
                        contour,
                        segment,
                        t: ((j - 1) as f64 + f) / n as f64,
                    });
                }
                a = b;
            }
        }
        let finite = |p: Point| p.x.is_finite() && p.y.is_finite();
        if c.closed && (inside || nearest <= beside) && c.points().all(finite) {
            around.push((contour, inside));
        }
    }
    if edge.is_some() {
        return edge;
    }
    around.reverse();
    filling_outline(contours, &around).map(|contour| ShapeHit::Body { contour })
}

/// Which of two (index, area) outlines that cross goes first: whether it is the first of them, for
/// its smaller area or, when the areas match, for coming later. The allowance covers the rounding by which one outline
/// walked from another start or the other way round measures differently.
pub(super) fn is_inner(a: (usize, f64), b: (usize, f64)) -> bool {
    if (a.1 - b.1).abs() <= 1e-9 * a.1.max(b.1) {
        a.0 > b.0
    } else {
        a.1 < b.1
    }
}

/// The smallest box around some points, as its low and high corners.
pub(super) fn bounds(points: impl Iterator<Item = Point>) -> (Point, Point) {
    let (lo, hi) = (f64::INFINITY, f64::NEG_INFINITY);
    points.fold((Point::new(lo, lo), Point::new(hi, hi)), |(lo, hi), p| {
        (
            Point::new(lo.x.min(p.x), lo.y.min(p.y)),
            Point::new(hi.x.max(p.x), hi.y.max(p.y)),
        )
    })
}

/// Whether `p` is in the box or within `margin` of it on both axes.
fn reaches((lo, hi): (Point, Point), p: Point, margin: f64) -> bool {
    let margin = margin.max(0.);
    p.x >= lo.x - margin && p.x <= hi.x + margin && p.y >= lo.y - margin && p.y <= hi.y + margin
}

impl Contour {
    /// Every segment with the point it starts from, the implicit closing line included.
    pub(super) fn sides(&self) -> impl Iterator<Item = (Point, Segment)> + '_ {
        let closing = self.closed && !self.welded() && !self.segments.is_empty();
        self.segments
            .iter()
            .copied()
            .chain(closing.then_some(Segment::Line(self.start)))
            .enumerate()
            .map(|(i, s)| (self.anchor(i), s))
    }

    /// The exact area between the curves and the closing line, whichever way round they run.
    /// Measured from the start point, so a small contour far from the origin keeps its digits.
    /// Loops of one contour that turn opposite ways cancel, so this only ranks outlines that
    /// cross; whether one is inside another is judged on the curves.
    pub(super) fn area(&self) -> f64 {
        let o = self.start;
        let cross = |a: Point, b: Point| (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x);
        let mut sum = 0.;
        let mut a = o;
        for &s in &self.segments {
            sum += match s {
                Segment::Line(b) => cross(a, b) / 2.,
                Segment::Quadratic(h, b) => {
                    (2. * cross(a, h) + 2. * cross(h, b) + cross(a, b)) / 6.
                }
                Segment::Cubic(h, k, b) => {
                    (6. * cross(a, h)
                        + 3. * (cross(a, k) + cross(h, k) + cross(h, b))
                        + cross(a, b)
                        + 6. * cross(k, b))
                        / 20.
                }
            };
            a = s.end();
        }
        sum.abs()
    }
}
