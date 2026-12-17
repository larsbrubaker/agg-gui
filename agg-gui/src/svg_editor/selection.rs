//! Direct selection of anchors and controls. Keep a curve's explicit
//! return to the start (e.g. the last quarter of an ellipse) welded.
use super::*;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Part {
    Anchor,
    First,
    Second,
}

/// An anchor, or the first or second handle of a segment: `index` counts the segments then.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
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

    /// The anchors, a ring round each that `selected` picks, and the curve handles if they are to
    /// show. Of the rings in the same half pixel only the first is drawn, since the rest cannot be
    /// told from it: a traced outline can have many times more points than it is pixels long, and
    /// the rings are most of what painting a selection costs.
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
        let mut ringed = BTreeSet::new();
        for i in 0..self.anchor_count() {
            let p = self.anchor(i);
            dot(ctx, p, ink, 3.8);
            let place = ((p.x * 2.).round() as i64, (p.y * 2.).round() as i64);
            if selected(i) && ringed.insert(place) {
                ctx.set_line_width(2.);
                ctx.set_stroke_color(accent);
                ctx.begin_path();
                ctx.circle(p.x, p.y, 8.);
                ctx.stroke();
            }
        }
    }

    pub(super) fn drag(&mut self, pick: Pick, from: Point, to: Point) {
        let shift = |p| offset(p, from, to);
        let i = pick.index;
        match pick.part {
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
            Part::Anchor => self.drag_anchors(|k| k == i, from, to),
        }
    }

    /// Moves the anchors `moves` picks, each with its handles. Every segment stays the kind it is:
    /// the one control point of a quadratic goes along with either of its ends, and once with both.
    pub(super) fn drag_anchors(&mut self, moves: impl Fn(usize) -> bool, from: Point, to: Point) {
        let shift = |p| offset(p, from, to);
        let n = self.anchor_count();
        // a welded contour's last segment ends on its first anchor
        let moves = |k: usize| moves(k % n);
        if moves(0) {
            self.start = shift(self.start);
        }
        for (j, s) in self.segments.iter_mut().enumerate() {
            let (leaving, arriving) = (moves(j), moves(j + 1));
            match s {
                Segment::Cubic(h, k, _) => {
                    if leaving {
                        *h = shift(*h);
                    }
                    if arriving {
                        *k = shift(*k);
                    }
                }
                Segment::Quadratic(h, _) if leaving || arriving => *h = shift(*h),
                _ => {}
            }
            if arriving {
                let (Segment::Line(p) | Segment::Quadratic(_, p) | Segment::Cubic(_, _, p)) = s;
                *p = shift(*p);
            }
        }
    }
}

/// The anchor at `p`, or else a curve handle there of one of the contours whose handles are drawn.
pub(super) fn hit(
    contours: &[Contour],
    p: Point,
    shows_handles: impl Fn(usize) -> bool,
) -> Option<Pick> {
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
    for (contour, c) in contours.iter().enumerate().rev() {
        if !shows_handles(contour) {
            continue;
        }
        for (index, part, _, h) in c.controls() {
            if distance(h, p) <= 7. {
                return Some(Pick {
                    contour,
                    index,
                    part,
                });
            }
        }
    }
    None
}
