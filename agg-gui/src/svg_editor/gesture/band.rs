//! The rubber band: the rectangle a drag draws to change the selection. This file holds where it
//! was pressed and how far it has come, the travel that tells it from a click, and how it looks.
//! `gesture.rs` decides which presses start one and what it does to the selection on release.
use super::super::{distance, Color, DrawCtx, Point};

/// How far the mouse travels before a press is a drag rather than a click, in logical pixels.
/// Small: it only has to keep the tremor of a hand that clicks from moving or selecting anything.
pub const DRAG_THRESHOLD: f64 = 3.;

/// Whether a mouse pressed at `from` and now at `to` has gone too far for a click.
pub(super) fn is_travel(from: Point, to: Point) -> bool {
    distance(from, to) > DRAG_THRESHOLD
}

/// What a rubber band does to the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BandMode {
    /// What it covers becomes the selection.
    Replace,
    /// What it covers joins the selection.
    Add,
    /// What it covers leaves the selection.
    Remove,
}

/// A press that selects a box of points if it travels, and is a click if it does not.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    mode: BandMode,
    from: Point,
    to: Point,
}

impl Band {
    pub(super) fn new(mode: BandMode, at: Point) -> Self {
        Self {
            mode,
            from: at,
            to: at,
        }
    }

    pub(super) fn extend_to(&mut self, to: Point) {
        self.to = to;
    }

    pub fn mode(&self) -> BandMode {
        self.mode
    }

    /// The low and the high corner, whichever corner the drag started from.
    pub fn corners(&self) -> (Point, Point) {
        let (a, b) = (self.from, self.to);
        (
            Point::new(a.x.min(b.x), a.y.min(b.y)),
            Point::new(a.x.max(b.x), a.y.max(b.y)),
        )
    }

    /// Whether it is a box by now, rather than still a click.
    pub fn is_box(&self) -> bool {
        is_travel(self.from, self.to)
    }

    /// Whether it is a box with `p` in it or on its border.
    pub fn covers(&self, p: Point) -> bool {
        let (lo, hi) = self.corners();
        self.is_box() && p.x >= lo.x && p.x <= hi.x && p.y >= lo.y && p.y <= hi.y
    }

    /// Whether an anchor at `p` would be selected were the button let go now; `selected` says
    /// whether it is already. Lets a canvas show what the box is about to do while it draws its
    /// points, at no more than the cost of a comparison each.
    pub fn would_select(&self, p: Point, selected: bool) -> bool {
        match self.mode {
            BandMode::Replace => self.covers(p),
            BandMode::Add => selected || self.covers(p),
            BandMode::Remove => selected && !self.covers(p),
        }
    }

    /// Draws the box. A press that has not travelled draws nothing.
    pub fn paint(&self, ctx: &mut dyn DrawCtx, accent: Color) {
        if !self.is_box() {
            return;
        }
        let (lo, hi) = self.corners();
        ctx.set_fill_color(Color { a: 0.13, ..accent });
        ctx.begin_path();
        ctx.rect(lo.x, lo.y, hi.x - lo.x, hi.y - lo.y);
        ctx.fill();
        ctx.set_stroke_color(accent);
        ctx.set_line_width(1.);
        ctx.begin_path();
        ctx.rect(lo.x, lo.y, hi.x - lo.x, hi.y - lo.y);
        ctx.stroke();
    }
}
