//! Fit contiguous sampled polylines, preserving existing curves and corners.
use super::*;
use std::collections::BTreeSet;

fn mix(a: Point, b: Point, t: f64) -> Point {
    Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

// Compare each cubic interval with the matching edge elevated to a cubic.
// Their difference is itself a Bézier, bounded by its control vectors. This
// catches excursions even when both ends interpolate the samples exactly.
fn span_error(start: Point, curve: Segment, a: Point, b: Point, t0: f64, t1: f64) -> f64 {
    if t1 <= t0 {
        return 0.;
    }
    let left = curve.split(start, t1).0;
    let Segment::Cubic(h, k, _) = left.split(start, t0 / t1).1 else {
        unreachable!()
    };
    distance(h, mix(a, b, 1. / 3.)).max(distance(k, mix(a, b, 2. / 3.)))
}

// Chord-length parameterization and least squares with fixed endpoints.
// Split a failed fit at its worst sample, limiting depth on pathological data.
fn fit(p: &[Point], tol: f64, check_spans: bool, out: &mut Vec<Segment>, depth: u32) {
    let a = p[0];
    let b = p[p.len() - 1];
    let lines = |out: &mut Vec<Segment>| out.extend(p[1..].iter().copied().map(Segment::Line));
    if p.len() < 3 || depth >= 24 {
        return lines(out);
    }
    let mut ts = vec![0.];
    for pair in p.windows(2) {
        ts.push(ts.last().unwrap() + distance(pair[0], pair[1]));
    }
    let len = *ts.last().unwrap();
    if len < 1e-9 {
        return lines(out);
    }
    for t in &mut ts {
        *t /= len;
    }
    let mut aa = 0.;
    let mut ab = 0.;
    let mut bb = 0.;
    let mut u = Point::new(0., 0.);
    let mut v = u;
    for (&q, &t) in p.iter().zip(&ts) {
        let r = 1. - t;
        let (x, y) = (3. * r * r * t, 3. * r * t * t);
        let dx = q.x - r * r * r * a.x - t * t * t * b.x;
        let dy = q.y - r * r * r * a.y - t * t * t * b.y;
        aa += x * x;
        ab += x * y;
        bb += y * y;
        u.x += x * dx;
        u.y += x * dy;
        v.x += y * dx;
        v.y += y * dy;
    }
    let det = aa * bb - ab * ab;
    let curve = if p.len() == 3 {
        let t = ts[1];
        if !(0.01..0.99).contains(&t) {
            return lines(out);
        }
        // Solve B(t) = p[1] for the quadratic control, then elevate to cubic.
        let r = 1. - t;
        let control = |a: f64, q: f64, b: f64| (q - r * r * a - t * t * b) / (2. * t * r);
        let h = Point::new(control(a.x, p[1].x, b.x), control(a.y, p[1].y, b.y));
        Segment::Cubic(mix(a, h, 2. / 3.), mix(b, h, 2. / 3.), b)
    } else if det > 1e-12 {
        let solve =
            |x: f64, y: f64| Point::new((x * u.x + y * v.x) / det, (x * u.y + y * v.y) / det);
        Segment::Cubic(solve(bb, -ab), solve(-ab, aa), b)
    } else {
        return lines(out);
    };
    let mut worst = 0.;
    let mut split = 1;
    let mut straight = true;
    for (i, (&q, &t)) in p.iter().zip(&ts).enumerate().skip(1).take(p.len() - 2) {
        straight &= distance(q, mix(a, b, t)) < 1e-8;
        let d = distance(q, curve.split(a, t).0.end());
        if d > worst {
            worst = d;
            split = i;
        }
    }
    if check_spans && worst <= tol {
        for (i, pair) in p.windows(2).enumerate() {
            let error = span_error(a, curve, pair[0], pair[1], ts[i], ts[i + 1]);
            if error > worst {
                worst = error;
                split = (i + 1).min(p.len() - 2);
            }
        }
    }
    if straight {
        lines(out);
    } else if a == b {
        let mid = p.len() / 2;
        fit(&p[..=mid], tol, check_spans, out, depth + 1);
        fit(&p[mid..], tol, check_spans, out, depth + 1);
    } else if worst <= tol {
        out.push(curve);
    } else {
        fit(&p[..=split], tol, check_spans, out, depth + 1);
        fit(&p[split..], tol, check_spans, out, depth + 1);
    }
}

// A closed ring has no preferred split point. Fit it as one circle before
// recursive fitting can leave clusters of short segments around the seam.
fn circular_contour(c: &Contour, tolerance: f64) -> Option<Contour> {
    let n = c.anchor_count();
    if !c.closed || n < 12 || !c.segments.iter().all(|s| matches!(s, Segment::Line(_))) {
        return None;
    }
    // Triangle diagonals can add samples along a facet. Exclude those
    // from the center estimate, but still check them against the result.
    let mut points = Vec::new();
    for i in 0..n {
        let a = c.anchor((i + n - 1) % n);
        let b = c.anchor(i);
        let d = c.anchor((i + 1) % n);
        let cross = (b.x - a.x) * (d.y - b.y) - (b.y - a.y) * (d.x - b.x);
        if cross.abs() > 0.002 * distance(a, b) * distance(b, d) {
            points.push(b);
        }
    }
    if points.len() < 12 {
        return None;
    }

    // Solve the centered least-squares circle equation
    // 2 (x cx + y cy) + constant = x² + y².
    let count = points.len() as f64;
    let mean = Point::new(
        points.iter().map(|p| p.x).sum::<f64>() / count,
        points.iter().map(|p| p.y).sum::<f64>() / count,
    );
    let (mut xx, mut xy, mut yy, mut xz, mut yz) = (0., 0., 0., 0., 0.);
    for p in &points {
        let (x, y) = (p.x - mean.x, p.y - mean.y);
        let z = (x * x + y * y) / 2.;
        xx += x * x;
        xy += x * y;
        yy += y * y;
        xz += x * z;
        yz += y * z;
    }
    let det = xx * yy - xy * xy;
    if det <= f64::EPSILON * xx * yy {
        return None;
    }
    let center = Point::new(
        mean.x + (xz * yy - yz * xy) / det,
        mean.y + (yz * xx - xz * xy) / det,
    );
    let radius = points.iter().map(|&p| distance(center, p)).sum::<f64>() / count;
    if !radius.is_finite() || radius <= 0. {
        return None;
    }
    // The standard quarter-circle cubic deviates radially by < 0.000273 R.
    // Reserve this error before accepting any sample, including the seam.
    let budget = (tolerance - 0.000273 * radius).min(0.005 * radius);
    let mut sweep = 0.0_f64;
    for i in 0..n {
        let a = c.anchor(i);
        let b = c.anchor((i + 1) % n);
        if (distance(a, center) - radius).abs() > budget {
            return None;
        }
        let (x, y) = (a.x - center.x, a.y - center.y);
        let (u, v) = (b.x - center.x, b.y - center.y);
        let turn = (x * v - y * u).atan2(x * u + y * v);
        // A single ordered revolution, without gaps, reversals or stars.
        if turn.abs() > std::f64::consts::PI / 6. + 0.001 || turn * sweep < 0. {
            return None;
        }
        sweep += turn;
    }
    if (sweep.abs() - std::f64::consts::TAU).abs() > 1e-6 {
        return None;
    }

    // Keep the starting direction and winding, including clockwise holes.
    let scale = radius / distance(c.start, center);
    let (mut x, mut y) = (
        (c.start.x - center.x) * scale,
        (c.start.y - center.y) * scale,
    );
    let mut out = Contour::new(Point::new(center.x + x, center.y + y));
    out.closed = true;
    let k = 4. * (2_f64.sqrt() - 1.) / 3.;
    for _ in 0..4 {
        let (u, v) = (-sweep.signum() * y, sweep.signum() * x);
        out.segments.push(Segment::Cubic(
            Point::new(center.x + x + k * u, center.y + y + k * v),
            Point::new(center.x + u + k * x, center.y + v + k * y),
            Point::new(center.x + u, center.y + v),
        ));
        (x, y) = (u, v);
    }
    Some(out)
}

// A slice has dense samples around bends, separated by long, unsampled
// straight faces. A cubic interpolating their ends can bow arbitrarily far
// between them. Keep such spans as actual lines, including across the seam.
fn straight_spans(c: &Contour) -> Vec<bool> {
    let lengths: Vec<_> = c
        .segments
        .iter()
        .enumerate()
        .map(|(i, s)| {
            if let Segment::Line(end) = *s {
                distance(c.anchor(i), end)
            } else {
                0.
            }
        })
        .collect();
    let n = lengths.len();
    (0..n)
        .map(|i| {
            let longer_than = |j: usize| lengths[j] > 0. && lengths[i] > 3. * lengths[j];
            ((i > 0 || c.closed) && longer_than((i + n - 1) % n))
                || ((i + 1 < n || c.closed) && longer_than((i + 1) % n))
        })
        .collect()
}

// Where a fitted bend meets two straight faces, prefer the tangent
// handles of a circular arc. Use them only if the samples agree.
fn tangent_bend(samples: &[Point], before: Point, after: Point, tolerance: f64) -> Option<Segment> {
    if samples.len() < 4 {
        return None;
    }
    let a = samples[0];
    let b = *samples.last()?;
    let (l, r) = (distance(before, a), distance(b, after));
    let (ux, uy) = ((a.x - before.x) / l, (a.y - before.y) / l);
    let (vx, vy) = ((after.x - b.x) / r, (after.y - b.y) / r);
    let cosine = ux * vx + uy * vy;
    if !(-0.5..0.9999).contains(&cosine) {
        return None;
    }
    // For a circular arc the chord bisects the two tangent directions.
    let chord = distance(a, b);
    let len = (ux + vx).hypot(uy + vy);
    if distance(
        Point::new(a.x + chord * (ux + vx) / len, a.y + chord * (uy + vy) / len),
        b,
    ) > tolerance
    {
        return None;
    }
    let h = chord * 2. / (3. * (1. + len / 2.));
    let curve = Segment::Cubic(
        Point::new(a.x + h * ux, a.y + h * uy),
        Point::new(b.x - h * vx, b.y - h * vy),
        b,
    );
    let total: f64 = samples.windows(2).map(|p| distance(p[0], p[1])).sum();
    let mut walked = 0.;
    for pair in samples.windows(2) {
        let t0 = walked / total;
        walked += distance(pair[0], pair[1]);
        if span_error(a, curve, pair[0], pair[1], t0, walked / total) > tolerance {
            return None;
        }
        if distance(curve.split(a, walked / total).0.end(), pair[1]) > tolerance {
            return None;
        }
    }
    Some(curve)
}

impl Path {
    /// Empty selection targets every contour. Tolerance is the maximum
    /// deviation at the original samples, in document units.
    pub fn fit_curves(&mut self, selected: &BTreeSet<(usize, usize)>, tolerance: f64) -> bool {
        if !tolerance.is_finite() || tolerance <= 0. {
            return false;
        }
        let mut changed = false;
        for (j, c) in self.contours.iter_mut().enumerate() {
            let n = c.anchor_count();
            if n < 3 {
                continue;
            }
            let whole = selected.is_empty() || (0..n).all(|i| selected.contains(&(j, i)));
            if whole {
                if let Some(circle) = circular_contour(c, tolerance) {
                    *c = circle;
                    changed = true;
                    continue;
                }
            }
            // Dense outlines represent a sampled boundary. Limit error per
            // contour so a small glyph or hole is independent of its neighbors.
            // Sparse sketches still interpolate their deliberately placed points.
            let dense = whole && c.closed && n >= 12;
            let tolerance = if dense {
                let mut lo = c.start;
                let mut hi = c.start;
                for p in c.points() {
                    lo = Point::new(lo.x.min(p.x), lo.y.min(p.y));
                    hi = Point::new(hi.x.max(p.x), hi.y.max(p.y));
                }
                tolerance.min(0.001 * distance(lo, hi))
            } else {
                tolerance
            };
            let implicit = c.closed && !c.welded();
            if implicit {
                c.segments.push(Segment::Line(c.start));
            }
            let mut straight = straight_spans(c);
            let count = c.segments.len();
            // Start on a straight side so a corner crossing the original
            // seam is fitted in one piece. Never renumber a partial selection.
            let seam = if c.closed
                && whole
                && !straight[count - 1]
                && c.segments.iter().all(|s| matches!(s, Segment::Line(_)))
            {
                straight.iter().position(|&v| v).unwrap_or(0)
            } else {
                0
            };
            let original_start = c.start;
            c.start = c.anchor(seam);
            c.segments.rotate_left(seam);
            straight.rotate_left(seam);
            let allowed = |i: usize| selected.is_empty() || selected.contains(&(j, i % n));
            let mut out = vec![];
            let mut i = 0;
            while i < c.segments.len() {
                let start = i;
                while i < c.segments.len()
                    && !straight[i]
                    && matches!(c.segments[i], Segment::Line(_))
                    && allowed(i)
                    && allowed(i + 1)
                {
                    if i > start {
                        let (a, b, d) = (c.anchor(i - 1), c.anchor(i), c.anchor(i + 1));
                        let dot = (b.x - a.x) * (d.x - b.x) + (b.y - a.y) * (d.y - b.y);
                        if dot <= 0.5 * distance(a, b) * distance(b, d) {
                            break;
                        }
                    }
                    i += 1;
                }
                if i == start {
                    out.push(c.segments[i]);
                    i += 1;
                } else {
                    let samples: Vec<_> = (start..=i).map(|k| c.anchor(k)).collect();
                    let prev = (start + count - 1) % count;
                    let next = i % count;
                    if (c.closed || (start > 0 && i < count)) && straight[prev] && straight[next] {
                        if let Some(arc) =
                            tangent_bend(&samples, c.anchor(prev), c.anchor(next + 1), tolerance)
                        {
                            out.push(arc);
                            continue;
                        }
                    }
                    fit(&samples, tolerance, dense, &mut out, 0);
                }
            }
            if out == c.segments {
                c.segments.rotate_right(seam);
                c.start = original_start;
                if implicit {
                    c.segments.pop();
                }
                continue;
            }
            if implicit && matches!(out.last(), Some(Segment::Line(p)) if *p == c.start) {
                out.pop();
            }
            c.segments = out;
            changed = true;
        }
        changed
    }
}
