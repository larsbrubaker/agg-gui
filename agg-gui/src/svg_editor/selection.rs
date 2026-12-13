//! Direct selection of anchors and controls. Keep a curve's explicit
//! return to the start (e.g. the last quarter of an ellipse) welded.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Part {
    Anchor,
    First,
    Second,
    Body,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Pick {
    pub contour: usize,
    pub index: usize,
    pub part: Part,
}

impl Contour {
    pub(super) fn anchor_count(&self) -> usize {
        self.segments.len() + 1 - usize::from(self.welded())
    }

    pub(super) fn welded(&self) -> bool {
        self.closed && self.segments.last().is_some_and(|s| s.end() == self.start)
    }

    fn controls(&self) -> impl Iterator<Item = (usize, Part, Point, Point)> + '_ {
        self.segments
            .iter()
            .enumerate()
            .flat_map(|(i, s)| {
                let a = self.anchor(i);
                match *s {
                    Segment::Cubic(h, k, b) => {
                        [Some((i, Part::First, a, h)), Some((i, Part::Second, b, k))]
                    }
                    Segment::Quadratic(h, _) => [Some((i, Part::First, a, h)), None],
                    _ => [None, None],
                }
            })
            .flatten()
            .filter(|(_, _, a, b)| a != b)
    }

    pub(super) fn paint_nodes(
        &self,
        ctx: &mut dyn DrawCtx,
        show_handles: bool,
        selected: impl Fn(usize) -> bool,
        ink: Color,
        accent: Color,
    ) {
        if show_handles {
            for (_, _, p, h) in self.controls() {
                handle(ctx, p, h, ink.lerp(accent, 0.5), accent);
            }
        }
        for i in 0..self.anchor_count() {
            let p = self.anchor(i);
            dot(ctx, p, ink, 3.8);
            if selected(i) {
                ctx.set_line_width(2.);
                ctx.set_stroke_color(accent);
                ctx.begin_path();
                ctx.circle(p.x, p.y, 8.);
                ctx.stroke();
            }
        }
    }

    fn near_edge(&self, p: Point) -> bool {
        let mut from = self.start;
        for s in self
            .segments
            .iter()
            .copied()
            .chain(self.closed.then_some(Segment::Line(self.start)))
        {
            let n = if matches!(s, Segment::Line(_)) { 1 } else { 40 };
            let mut a = from;
            for j in 1..=n {
                let t = f64::from(j) / f64::from(n);
                let lerp =
                    |a: Point, b: Point| Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
                let quad = |a, b, c| lerp(lerp(a, b), lerp(b, c));
                let b = match s {
                    Segment::Line(b) => b,
                    Segment::Quadratic(h, b) => quad(from, h, b),
                    Segment::Cubic(h, k, b) => lerp(quad(from, h, k), quad(h, k, b)),
                };
                let (u, v) = (b.x - a.x, b.y - a.y);
                let f = (((p.x - a.x) * u + (p.y - a.y) * v) / (u * u + v * v).max(f64::EPSILON))
                    .clamp(0., 1.);
                if distance(p, Point::new(a.x + u * f, a.y + v * f)) < 5. {
                    return true;
                }
                a = b;
            }
            from = s.end();
        }
        false
    }

    pub(super) fn drag(&mut self, pick: Pick, from: Point, to: Point) {
        let shift = |p| offset(p, from, to);
        let i = pick.index;
        match pick.part {
            Part::Body => *self = self.map(shift),
            Part::First => {
                if let Segment::Quadratic(h, _) | Segment::Cubic(h, _, _) = &mut self.segments[i] {
                    *h = shift(*h);
                }
            }
            Part::Second => {
                if let Segment::Cubic(_, k, _) = &mut self.segments[i] {
                    *k = shift(*k);
                }
            }
            Part::Anchor => {
                let welded = self.welded();
                let last = self.segments.len();
                if i == 0 {
                    self.start = shift(self.start);
                }
                for (j, s) in self.segments.iter_mut().enumerate() {
                    let incoming = j + 1 == i || (welded && i == 0 && j + 1 == last);
                    match s {
                        Segment::Cubic(h, k, _) => {
                            if j == i {
                                *h = shift(*h);
                            }
                            if incoming {
                                *k = shift(*k);
                            }
                        }
                        Segment::Quadratic(h, _) if j == i || incoming => *h = shift(*h),
                        _ => {}
                    }
                    if incoming {
                        let (Segment::Line(p) | Segment::Quadratic(_, p) | Segment::Cubic(_, _, p)) =
                            s;
                        *p = shift(*p);
                    }
                }
            }
        }
    }
}

pub(super) fn hit(contours: &[Contour], p: Point, selected: Option<Pick>) -> Option<Pick> {
    for (contour, c) in contours.iter().enumerate().rev() {
        for index in 0..=c.segments.len() {
            if distance(c.anchor(index), p) <= 7. {
                return Some(Pick {
                    contour,
                    index,
                    part: Part::Anchor,
                });
            }
        }
    }
    if let Some(Pick { contour, .. }) = selected {
        for (index, part, _, h) in contours[contour].controls() {
            if distance(h, p) <= 7. {
                return Some(Pick {
                    contour,
                    index,
                    part,
                });
            }
        }
    }
    contours
        .iter()
        .rposition(|c| c.near_edge(p))
        .map(|contour| Pick {
            contour,
            index: 0,
            part: Part::Body,
        })
}
