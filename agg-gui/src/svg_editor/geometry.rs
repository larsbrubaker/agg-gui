//! Screen-space picking and exact subdivision. Indices refer to original
//! segments, including the implicit closing line, never tessellation samples.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShapeHit {
    Edge {
        contour: usize,
        segment: usize,
        t: f64,
    },
    Body {
        contour: usize,
    },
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

/// Prefer the nearest edge over a fill, and the front contour on ties.
/// Open paths can only be picked on the stroke.
pub fn hit_shape(contours: &[Contour], p: Point, radius: f64) -> Option<ShapeHit> {
    let mut edge = None;
    let mut body = None;
    let mut best = radius;
    for (contour, c) in contours.iter().enumerate().rev() {
        let mut inside = false;
        for (segment, s) in c
            .segments
            .iter()
            .copied()
            .chain(
                (c.closed && !c.welded() && !c.segments.is_empty())
                    .then_some(Segment::Line(c.start)),
            )
            .enumerate()
        {
            let start = c.anchor(segment);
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
        // Match the even-odd fill rule, including transparent holes.
        if inside && c.closed {
            body = if body.is_none() {
                Some(ShapeHit::Body { contour })
            } else {
                None
            };
        }
    }
    edge.or(body)
}
