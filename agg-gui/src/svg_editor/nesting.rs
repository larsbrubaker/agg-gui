//! Which contours belong together as one shape: a filled outline plus the holes cut directly into
//! it. `geometry::hit_shape` asks here which shape fills a point when several contours lie around
//! it; hosts ask for the contours of a shape, or for all the shapes of a path.
//!
//! The grouping follows the even-odd fill the canvas paints. A contour's depth is the number of
//! closed contours it lies wholly inside. An even depth is an outline and starts a shape; an odd
//! depth is a hole, and belongs to the innermost outline around it. So each contour is in exactly
//! one shape, and an island in a hole is a shape of its own.
//!
//! "Wholly inside" means that everything the inner contour fills, the outer one fills too. It is
//! judged on the flattened curves. Each side of the inner contour is cut where it meets the other
//! one, and every piece must be inside or on it. Where they touch, the outer one's sides must not
//! bound a gap within the inner one either. "On" allows for rounded coordinates and flattening:
//! 1/10000 of the inner contour's diagonal plus 1/20000 of the outer one's.
//!
//! Filling no more than the container does has two uses. A container's containers need no test of
//! their own. And every container of a contour around a point is around that point too, so the
//! contours there are grouped the same with or without the rest of the path.
//!
//! The cost follows the number of sides, plus the pairs of contours where the box of one holds the
//! middle of the other's. Contours apart from each other are never paired. What stays quadratic is
//! the depth of nesting (each contour lists all its containers), many contours whose boxes
//! share a middle without nesting, and two contours whose sides run close together at the same
//! heights.
use super::geometry::{bounds, is_inner};
use super::*;
use std::collections::HashMap;

/// The shape that contour `contour` belongs to: the index of its filled outline first, then the
/// holes directly in that outline in ascending order. Any member finds the same shape, so the
/// contour of either kind of [`ShapeHit`] can be passed on as it is.
///
/// - Only closed contours that lie wholly inside the outline can be its holes. One that crosses
///   the outline, or lies beside it, is a shape of its own. So is one around a gap that the
///   outline, by crossing or touching itself, leaves unfilled.
/// - Whatever lies inside a hole is a shape of its own.
/// - Inside the part two crossing contours share, the fill is already off, so a contour there is
///   filled and is a shape of its own too. A hole inside several crossing outlines goes to the
///   innermost of them, the one with the smallest area.
/// - Touching the outline, at a point or along a side, still counts as inside it.
/// - Of two coincident contours the later one is inside the earlier one, so it is its hole.
/// - An open contour is a shape of its own, whatever it is inside, and is never a hole. The same
///   goes for a contour with a coordinate that is not finite, or too large to measure.
/// - An index that is out of range gives an empty list.
///
/// This works out the whole path's nesting, so call it on a press, not on each mouse move. For
/// more than one contour of the same path, call [`shapes`] once.
pub fn shape_contours(contours: &[Contour], contour: usize) -> Vec<usize> {
    shapes(contours)
        .into_iter()
        .find(|s| s.contains(&contour))
        .unwrap_or_default()
}

/// Every shape of a path, by the rules of [`shape_contours`], in the storage order of their
/// outlines. Each lists its outline first, then its holes in ascending order. Every contour is in
/// exactly one shape, and an open contour is a shape by itself, so `shapes(c).len() > 1` says
/// whether the path can be taken apart.
pub fn shapes(contours: &[Contour]) -> Vec<Vec<usize>> {
    let outlines = outlines(&contours.iter().collect::<Vec<_>>());
    let mut shapes: Vec<Vec<usize>> = vec![Vec::new(); contours.len()];
    for (i, &outline) in outlines.iter().enumerate() {
        if outline == i {
            shapes[i].insert(0, i);
        } else {
            shapes[outline].push(i);
        }
    }
    shapes.retain(|s| !s.is_empty());
    shapes
}

/// The outline of a shape that fills a point: one with an odd number of members around it, and
/// of those the one whose outline has the smallest area, or the later one when they match.
/// `around` is every closed contour on the point or just beside it, in ascending order, with
/// whether the point is inside it. When an odd number are, one of their shapes must hold an odd
/// number of them, so the answer is `None` only for an even number.
pub(super) fn filling_outline(contours: &[Contour], around: &[(usize, bool)]) -> Option<usize> {
    if around.iter().filter(|a| a.1).count() % 2 == 0 {
        return None;
    }
    if let &[(only, _)] = around {
        return Some(only);
    }
    if let Some(i) = plainly_innermost(contours, around) {
        return Some(i);
    }
    let near: Vec<&Contour> = around.iter().map(|&(i, _)| &contours[i]).collect();
    let outlines = outlines(&near);
    let mut odd = vec![false; near.len()];
    for (&outline, &(_, inside)) in outlines.iter().zip(around) {
        odd[outline] ^= inside;
    }
    (0..near.len())
        .filter(|&i| odd[i])
        .map(|i| (around[i].0, near[i].area()))
        .reduce(|a, b| if is_inner(b, a) { b } else { a })
        .map(|(i, _)| i)
}

/// The quick answer to `filling_outline` for shapes that nest without crossing, which is nearly
/// every path: the smallest contour is an outline, and none of the others can be its hole.
/// `None` when that takes the full grouping to tell.
fn plainly_innermost(contours: &[Contour], around: &[(usize, bool)]) -> Option<usize> {
    let (least, _) = around
        .iter()
        .map(|&(i, _)| (i, contours[i].area()))
        .reduce(|a, b| if is_inner(b, a) { b } else { a })?;
    let inner = Flat::new(&contours[least])?;
    let mut depth = 0;
    for &(i, inside) in around {
        if i == least {
            if !inside {
                return None;
            }
            continue;
        }
        let c = &contours[i];
        let (lo, hi) = bounds(c.points());
        // At least the tolerance, as the box of the control points is no smaller than the curve's.
        let margin = inner.diagonal * 1e-4 + distance(lo, hi) * 5e-5;
        let (a, b) = (inner.lo, inner.hi);
        let comes_near = c.sides().any(|(start, s)| {
            let (lo, hi) = bounds(std::iter::once(start).chain(s.points()));
            lo.x <= b.x + margin
                && hi.x >= a.x - margin
                && lo.y <= b.y + margin
                && hi.y >= a.y - margin
        });
        if !comes_near {
            // All of the inner box is on the point's side of this contour.
            depth += usize::from(inside);
            continue;
        }
        let outer = Flat::new(c)?;
        if inner.holds_box_of(&outer, outer.tolerance_in(&inner)) {
            return None;
        }
        depth += usize::from(outer.contains(&inner));
    }
    (depth % 2 == 0).then_some(least)
}

/// For each contour, the outline of the shape it is in (itself, for an outline).
fn outlines(contours: &[&Contour]) -> Vec<usize> {
    let mut outlines: Vec<usize> = (0..contours.len()).collect();
    let flat: Vec<Option<Flat>> = contours
        .iter()
        .map(|c| c.closed.then(|| Flat::new(c)).flatten())
        .collect();
    let mut order: Vec<(usize, &Flat)> = flat
        .iter()
        .enumerate()
        .filter_map(|(i, f)| Some((i, f.as_ref()?)))
        .collect();
    // A contour's box holds the boxes of everything inside it, so by falling box size every
    // container is settled before its contents, except among boxes that are the same size.
    order.sort_by(|(i, a), (j, b)| b.extent().total_cmp(&a.extent()).then(i.cmp(j)));
    let boxes = Boxes::new(&order);
    let mut containers: Vec<Vec<usize>> = vec![Vec::new(); contours.len()];
    // The last contour each one was found to contain.
    let mut holds = vec![usize::MAX; contours.len()];
    let mut candidates = Vec::new();
    for &(i, inner) in &order {
        let mut around: Vec<usize> = Vec::new();
        boxes.over(inner, &mut candidates);
        // Nearest in size first: the first container found is usually the parent, and brings its
        // own containers along untested.
        for &(j, outer) in candidates.iter().rev().map(|&at| &order[at]) {
            let tolerance = inner.tolerance_in(outer);
            if i == j || holds[j] == i || !outer.holds_box_of(inner, tolerance) {
                continue;
            }
            // Coincident contours are each inside the other: let the later be the inner one.
            let coincide = i < j && inner.holds_box_of(outer, tolerance) && inner.contains(outer);
            if coincide || !outer.contains(inner) {
                continue;
            }
            for k in std::iter::once(j).chain(containers[j].iter().copied()) {
                if k != i && holds[k] != i {
                    holds[k] = i;
                    around.push(k);
                }
            }
        }
        containers[i] = around;
    }
    for &(i, _) in &order {
        if containers[i].len() % 2 == 0 {
            continue;
        }
        let mut owner: Option<(usize, &Flat)> = None;
        for &j in &containers[i] {
            let Some(f) = flat[j].as_ref().filter(|_| containers[j].len() % 2 == 0) else {
                continue;
            };
            let closer = owner.is_none_or(|(k, o)| {
                let (a, b) = (containers[j].len(), containers[k].len());
                a > b || (a == b && is_inner((j, f.area), (k, o.area)))
            });
            if closer {
                owner = Some((j, f));
            }
        }
        if let Some((j, _)) = owner {
            outlines[i] = j;
        }
    }
    outlines
}

/// Boxes filed by where they are, to find those that can hold a given one without trying all.
/// Each size, halving from the whole drawing's, has its own grid of cells no smaller than its
/// boxes, so a box takes a few cells and a lookup reads one cell of each grid.
struct Boxes {
    lo: Point,
    size: f64,
    /// Which of the sizes have a box.
    levels: Vec<i32>,
    /// Positions in the order the boxes were given, under (level, column, row).
    cells: HashMap<(i32, i64, i64), Vec<usize>>,
}

impl Boxes {
    fn new(order: &[(usize, &Flat)]) -> Self {
        let (lo, hi) = bounds(order.iter().flat_map(|(_, f)| [f.lo, f.hi]));
        let mut boxes = Self {
            lo,
            size: (hi.x - lo.x).max(hi.y - lo.y),
            levels: Vec::new(),
            cells: HashMap::new(),
        };
        for (at, (_, f)) in order.iter().enumerate() {
            // More than the tolerance by which a contour inside may stick out.
            let margin = f.diagonal * 1e-3;
            let extent = (f.hi.x - f.lo.x).max(f.hi.y - f.lo.y) + 2. * margin;
            // `as` saturates: a box without size gets the finest grid.
            let level = ((boxes.size / extent).log2().floor() as i32).clamp(0, 40);
            if !boxes.levels.contains(&level) {
                boxes.levels.push(level);
            }
            let (_, x0, y0) = boxes.cell(level, f.lo.x - margin, f.lo.y - margin);
            let (_, x1, y1) = boxes.cell(level, f.hi.x + margin, f.hi.y + margin);
            for x in x0..=x1 {
                for y in y0..=y1 {
                    boxes.cells.entry((level, x, y)).or_default().push(at);
                }
            }
        }
        boxes
    }

    fn cell(&self, level: i32, x: f64, y: f64) -> (i32, i64, i64) {
        // `as` turns the NaN of a drawing without size into 0.
        let cells = f64::from(level).exp2();
        let at = |v: f64, lo: f64| ((v - lo) / self.size * cells).floor() as i64;
        (level, at(x, self.lo.x), at(y, self.lo.y))
    }

    /// Lists in `found`, ascending, every box over the middle of `inner`'s, its own among them.
    fn over(&self, inner: &Flat, found: &mut Vec<usize>) {
        let x = inner.lo.x + (inner.hi.x - inner.lo.x) * 0.5;
        let y = inner.lo.y + (inner.hi.y - inner.lo.y) * 0.5;
        found.clear();
        for &level in &self.levels {
            found.extend(
                self.cells
                    .get(&self.cell(level, x, y))
                    .into_iter()
                    .flatten(),
            );
        }
        found.sort_unstable();
    }
}

/// A closed contour as straight sides, filed by height so that a side or a point only meets the
/// sides near it.
struct Flat {
    /// The last point returns to the first.
    points: Vec<Point>,
    lo: Point,
    hi: Point,
    diagonal: f64,
    area: f64,
    /// Indices of the sides reaching into each of these equal slices of the box's height.
    bands: Vec<Vec<u32>>,
}

impl Flat {
    /// `None` when a point is not finite or the size overflows: nothing can be said about where
    /// such a contour is.
    fn new(c: &Contour) -> Option<Self> {
        let (lo, hi) = bounds(c.points());
        let tolerance = distance(lo, hi) * 2e-5;
        let mut points = vec![c.start];
        for (i, &s) in c.segments.iter().enumerate() {
            let a = c.anchor(i);
            // Cutting a curve in n equal steps strays from it by at most |second derivative|/8n².
            let bend =
                |a: Point, b: Point, c: Point| (a.x - 2. * b.x + c.x).hypot(a.y - 2. * b.y + c.y);
            let second = match s {
                Segment::Line(_) => 0.,
                Segment::Quadratic(h, b) => 2. * bend(a, h, b),
                Segment::Cubic(h, k, b) => 6. * bend(a, h, k).max(bend(h, k, b)),
            };
            // `as` turns the NaN of a contour without size into 0.
            let n = ((second / (8. * tolerance)).sqrt().ceil() as usize).clamp(1, 128);
            points.extend((1..n).map(|j| s.split(a, j as f64 / n as f64).0.end()));
            points.push(s.end());
        }
        if points.len() == 1 || points.last() != Some(&c.start) {
            points.push(c.start);
        }
        let (lo, hi) = bounds(points.iter().copied());
        let (diagonal, area) = (distance(lo, hi), c.area());
        // The box alone would hide a NaN, which is neither less nor more than anything.
        if !(diagonal.is_finite() && area.is_finite() && points.iter().all(is_finite)) {
            return None;
        }
        let mut flat = Self {
            area,
            diagonal,
            bands: vec![Vec::new(); (points.len() / 4).clamp(1, 512)],
            points,
            lo,
            hi,
        };
        for i in 0..flat.points.len() - 1 {
            let (a, b) = flat.side(i);
            for band in flat.band(a.y.min(b.y))..=flat.band(a.y.max(b.y)) {
                flat.bands[band].push(i as u32);
            }
        }
        Some(flat)
    }

    fn side(&self, i: usize) -> (Point, Point) {
        (self.points[i], self.points[i + 1])
    }

    fn band(&self, y: f64) -> usize {
        // `as` turns a height below the box, or the NaN of a flat box, into 0.
        let at = (y - self.lo.y) / (self.hi.y - self.lo.y) * self.bands.len() as f64;
        (at as usize).min(self.bands.len() - 1)
    }

    /// Half the box's way round: unlike its area, this still grows with a box that has no width.
    fn extent(&self) -> f64 {
        (self.hi.x - self.lo.x) + (self.hi.y - self.lo.y)
    }

    fn tolerance_in(&self, outer: &Flat) -> f64 {
        self.diagonal * 1e-4 + outer.diagonal * 5e-5
    }

    fn holds_box_of(&self, inner: &Flat, tolerance: f64) -> bool {
        self.lo.x - tolerance <= inner.lo.x
            && self.lo.y - tolerance <= inner.lo.y
            && self.hi.x + tolerance >= inner.hi.x
            && self.hi.y + tolerance >= inner.hi.y
    }

    /// The sides whose boxes come within `margin` of the box `lo`..`hi`. One that spans several
    /// bands comes up once, in the first of them that is asked for.
    fn sides_near(
        &self,
        lo: Point,
        hi: Point,
        margin: f64,
    ) -> impl Iterator<Item = (Point, Point)> + '_ {
        let first = self.band(lo.y - margin);
        // A flat box has one band, and `max` keeps the range in order whatever the numbers are.
        let last = self.band(hi.y + margin).max(first);
        (first..=last)
            .flat_map(move |at| {
                self.bands[at]
                    .iter()
                    .map(move |&i| (at, self.side(i as usize)))
            })
            .filter(move |&(at, (a, b))| {
                a.x.min(b.x) <= hi.x + margin
                    && a.x.max(b.x) >= lo.x - margin
                    && a.y.min(b.y) <= hi.y + margin
                    && a.y.max(b.y) >= lo.y - margin
                    && (at == first || at == self.band(a.y.min(b.y)))
            })
            .map(|(_, side)| side)
    }

    /// Even-odd, as painted.
    fn is_filled_at(&self, p: Point) -> bool {
        if !(p.y >= self.lo.y && p.y <= self.hi.y) {
            return false;
        }
        self.bands[self.band(p.y)]
            .iter()
            .map(|&i| self.side(i as usize))
            .filter(|&(a, b)| (a.y > p.y) != (b.y > p.y) && p.x < crossing(a, b, p.y))
            .count()
            % 2
            == 1
    }

    /// The middle of the widest filled stretch halfway up, or `None` for a contour with no area.
    fn interior(&self) -> Option<Point> {
        let y = (self.lo.y + self.hi.y) * 0.5;
        let mut xs: Vec<f64> = self.bands[self.band(y)]
            .iter()
            .map(|&i| self.side(i as usize))
            .filter(|(a, b)| (a.y > y) != (b.y > y))
            .map(|(a, b)| crossing(a, b, y))
            .collect();
        xs.sort_by(f64::total_cmp);
        xs.chunks_exact(2)
            .max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0])))
            .filter(|s| s[1] > s[0])
            .map(|s| Point::new((s[0] + s[1]) * 0.5, y))
    }

    /// Whether all that `inner` fills, this fills too, give or take the tolerance.
    fn contains(&self, inner: &Flat) -> bool {
        let tolerance = inner.tolerance_in(self);
        let near = |f: &Flat| f.sides_near(inner.lo, inner.hi, tolerance).next().is_some();
        if !near(self) {
            return self.is_filled_at(inner.points[0]);
        }
        let (mut inside, mut touching) = (false, false);
        // The pieces follow each other round, so after one that is inside, the next is too as long
        // as its side does not meet this contour.
        let mut still_inside = false;
        let within = inner.pieces(self, inner, tolerance, |a, b, touches| {
            touching |= touches;
            if still_inside && !touches {
                return true;
            }
            let p = along(a, b, 0.5);
            still_inside = !self.passes_by(p, tolerance);
            inside |= still_inside;
            !still_inside || self.is_filled_at(p)
        });
        if !within {
            return false;
        }
        // A contour that follows this one all the way round is either the same one again or fills
        // a gap that this one is drawn around.
        if !inside && inner.interior().is_some_and(|p| !self.is_filled_at(p)) {
            return false;
        }
        // Being one line, this can only reach in where the two touch. A side in there matters if
        // it has a gap next to it, and not if it is a slit with the fill on both sides.
        !touching
            || self.pieces(inner, inner, tolerance, |a, b, _| {
                let p = along(a, b, 0.5);
                let length = distance(a, b);
                let (x, y) = (
                    (b.y - a.y) / length * tolerance * 2.,
                    (a.x - b.x) / length * tolerance * 2.,
                );
                [1., -1.].into_iter().all(|side| {
                    let q = Point::new(p.x + x * side, p.y + y * side);
                    !inner.is_filled_at(q)
                        || inner.passes_by(q, tolerance)
                        || self.is_filled_at(q)
                        || self.passes_by(q, tolerance)
                })
            })
    }

    /// Whether one of the sides is within `tolerance` of `p`.
    fn passes_by(&self, p: Point, tolerance: f64) -> bool {
        self.sides_near(p, p, tolerance)
            .any(|(a, b)| distance(along(a, b, nearest(a, b, p)), p) <= tolerance)
    }

    /// Cuts the sides that come near `within`'s box wherever they meet `other`, and calls `each`
    /// with the ends of every piece, in order round the contour, and whether its side meets
    /// `other` at all, for as long as it returns true. Says whether it always did.
    fn pieces(
        &self,
        other: &Flat,
        within: &Flat,
        tolerance: f64,
        mut each: impl FnMut(Point, Point, bool) -> bool,
    ) -> bool {
        let mut cuts = Vec::new();
        for i in 0..self.points.len() - 1 {
            let (a, b) = self.side(i);
            let (lo, hi) = bounds([a, b].into_iter());
            if lo.x > within.hi.x + tolerance
                || hi.x < within.lo.x - tolerance
                || lo.y > within.hi.y + tolerance
                || hi.y < within.lo.y - tolerance
            {
                continue;
            }
            cuts.clear();
            cuts.extend([0., 1.]);
            for (c, d) in other.sides_near(lo, hi, tolerance) {
                cuts.extend(meeting(a, b, c, d));
                // Where a side ends on this one, this one can leave it.
                cuts.extend([c, d].into_iter().filter_map(|p| {
                    let t = nearest(a, b, p);
                    (distance(along(a, b, t), p) <= tolerance).then_some(t)
                }));
            }
            let touches = cuts.len() > 2;
            cuts.sort_by(f64::total_cmp);
            for w in cuts.windows(2).filter(|w| w[0] < w[1]) {
                if !each(along(a, b, w[0]), along(a, b, w[1]), touches) {
                    return false;
                }
            }
        }
        true
    }
}

fn is_finite(p: &Point) -> bool {
    p.x.is_finite() && p.y.is_finite()
}

fn along(a: Point, b: Point, t: f64) -> Point {
    Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

fn crossing(a: Point, b: Point, y: f64) -> f64 {
    a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y)
}

/// How far along a-b its nearest point to `p` is, from 0 to 1.
fn nearest(a: Point, b: Point, p: Point) -> f64 {
    let (x, y) = (b.x - a.x, b.y - a.y);
    let length = x * x + y * y;
    if length > 0. {
        (((p.x - a.x) * x + (p.y - a.y) * y) / length).clamp(0., 1.)
    } else {
        0.
    }
}

/// How far along a-b it meets c-d. Parallel sides do not meet; their ends are compared instead.
fn meeting(a: Point, b: Point, c: Point, d: Point) -> Option<f64> {
    let (u, v, w) = (
        offset(b, a, Point::ORIGIN),
        offset(d, c, Point::ORIGIN),
        offset(c, a, Point::ORIGIN),
    );
    let cross = |p: Point, q: Point| p.x * q.y - p.y * q.x;
    let det = cross(u, v);
    if det == 0. {
        return None;
    }
    let (t, s) = (cross(w, v) / det, cross(w, u) / det);
    ((0. ..=1.).contains(&t) && (0. ..=1.).contains(&s)).then_some(t)
}
