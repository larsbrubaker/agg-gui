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
