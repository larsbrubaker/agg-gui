//! Shared vector editor. Embed [SvgEditor] with its toolbar, or put a host's
//! own viewport, points and undo buffer behind it: [EditorHost] is the canvas's
//! keys and buttons, [PathEditor] the drawing tools, and [Gesture] what a press
//! selects and drags, which it decides for every editor alike and has the
//! host's [GestureHost] carry out. All canvas input and drawing use local, Y-up
//! logical pixels.

mod document;
mod fit;
mod geometry;
mod gesture;
mod icons;
mod leaders;
mod nesting;
mod path;
mod selection;
pub use geometry::{hit_shape, ShapeHit};
pub use gesture::{
    Band, BandMode, Gesture, GestureHost, Grab, Grabbed, Names, Outlines, Travel, ViewMove,
    DRAG_THRESHOLD,
};
pub use nesting::{shape_contours, shapes};

mod widget;
use crate::draw_ctx::FillRule;
use crate::{Color, DrawCtx, Event, Key, MouseButton, Point};
pub use path::{Contour, Path, Segment};
mod host;
pub use host::{EditorCommand, EditorHost, SvgEditor};

#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub enum Tool {
    #[default]
    Select,
    Pen,
    Rectangle,
    Ellipse,
}

impl Tool {
    pub fn label(self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::Pen => "Pen",
            Self::Rectangle => "Rectangle",
            Self::Ellipse => "Ellipse",
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Response {
    Pass,
    Handled,
    /// One completed contour, in the same local pixels as the input.
    Append(Contour),
}

fn distance(a: Point, b: Point) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}
fn offset(p: Point, from: Point, to: Point) -> Point {
    Point::new(p.x + (to.x - from.x), p.y + (to.y - from.y))
}

/// A draft stays private until the final click or release. Hosts can cancel
/// without touching their document, constraints, selection or undo history.
#[derive(Default)]
pub struct PathEditor {
    tool: Tool,
    pub outline: bool,
    pen: Vec<(Point, Point)>,
    press: Option<Point>,
    cursor: Option<Point>,
}

impl PathEditor {
    pub fn tool(&self) -> Tool {
        self.tool
    }

    pub fn choose(&mut self, tool: Tool) {
        self.tool = tool;
        self.press = None;
        self.cursor = None;
        self.pen.clear();
        crate::animation::request_draw();
    }

    pub fn in_progress(&self) -> bool {
        self.press.is_some() || !self.pen.is_empty()
    }

    pub fn input(&mut self, event: &Event) -> Response {
        use Response::*;
        if self.tool == Tool::Select {
            return Pass;
        }
        match event {
            Event::KeyDown {
                key: Key::Escape, ..
            } => {
                self.choose(Tool::Select);
            }
            Event::KeyDown {
                key: Key::Enter, ..
            } if self.tool == Tool::Pen => {
                if self.pen.len() >= 2 {
                    let c = self.pen_path(false, false);
                    self.choose(Tool::Select);
                    return Append(c);
                }
            }
            Event::KeyDown {
                key: Key::Backspace | Key::Delete,
                ..
            } => {
                self.pen.pop();
            }
            Event::MouseDown {
                button: MouseButton::Left,
                pos,
                ..
            } => {
                self.press = Some(*pos);
                self.cursor = Some(*pos);
            }
            Event::MouseMove { pos } => {
                self.cursor = Some(*pos);
            }
            Event::MouseUp {
                button: MouseButton::Left,
                pos,
                ..
            } => {
                let Some(start) = self.press.take() else {
                    return Handled;
                };
                self.cursor = Some(*pos);
                if self.tool == Tool::Pen {
                    if self.pen.len() >= 3 && distance(start, self.pen[0].0) <= 8. {
                        let c = self.pen_path(true, false);
                        self.choose(Tool::Select);
                        return Append(c);
                    }
                    self.pen.push((
                        start,
                        if distance(start, *pos) < 3. {
                            start
                        } else {
                            *pos
                        },
                    ));
                } else if let Some(c) = shape(self.tool, start, *pos) {
                    self.choose(Tool::Select);
                    return Append(c);
                }
            }
            _ => return Pass,
        }
        crate::animation::request_draw();
        Handled
    }

    fn pen_path(&self, close: bool, preview: bool) -> Contour {
        let mut nodes = self.pen.clone();
        if preview {
            if let Some(p) = self.cursor {
                nodes.push((self.press.unwrap_or(p), p));
            }
        }
        let mut c = Contour::new(nodes[0].0);
        c.closed = close;
        if close {
            nodes.push(nodes[0]);
        }
        for (i, pair) in nodes.windows(2).enumerate() {
            let [(a, h), (b, k)] = [pair[0], pair[1]];
            if a != h || b != k {
                c.segments.push(Segment::Cubic(h, offset(b, k, b), b));
            } else if !close || i + 2 < nodes.len() {
                c.segments.push(Segment::Line(b));
            }
        }
        c
    }

    /// Fill closed subpaths together for parity holes, then stroke all
    /// contours, including open ones. Hosts may supply flattened geometry.
    pub fn paint(
        &self,
        ctx: &mut dyn DrawCtx,
        contours: &[Contour],
        ink: Color,
        accent: Color,
        width: f64,
    ) {
        ctx.save();
        if !self.outline && contours.iter().any(|c| c.closed) {
            ctx.set_fill_rule(FillRule::EvenOdd);
            ctx.set_fill_color(Color { a: 0.38, ..accent });
            ctx.begin_path();
            for c in contours.iter().filter(|c| c.closed) {
                trace(ctx, c);
            }
            ctx.fill();
        }
        ctx.set_stroke_color(ink);
        ctx.set_line_width(width);
        ctx.begin_path();
        for c in contours {
            trace(ctx, c);
        }
        ctx.stroke();
        ctx.restore();
    }

    pub fn paint_draft(&self, ctx: &mut dyn DrawCtx, accent: Color) {
        let preview = if self.tool == Tool::Pen && self.in_progress() {
            Some(self.pen_path(false, true))
        } else {
            self.press
                .zip(self.cursor)
                .and_then(|(a, b)| shape(self.tool, a, b))
        };
        if let Some(c) = preview {
            self.paint(ctx, &[c], accent, accent, 1.5);
            for &(p, h) in &self.pen {
                dot(ctx, p, accent, 4.);
                if p != h {
                    handle(ctx, p, h, accent, accent);
                }
            }
            if self.tool == Tool::Pen {
                if let Some((a, b)) = self.press.zip(self.cursor) {
                    handle(ctx, a, b, accent, accent);
                }
            }
        }
    }
}

fn shape(tool: Tool, a: Point, b: Point) -> Option<Contour> {
    let (w, h) = ((b.x - a.x).abs(), (b.y - a.y).abs());
    if w < 2. || h < 2. {
        return None;
    }
    let (l, r, t, d) = (a.x.min(b.x), a.x.max(b.x), a.y.max(b.y), a.y.min(b.y));
    let p = Point::new;
    let mut c = Contour::new(p(l, d));
    c.closed = true;
    if tool == Tool::Rectangle {
        c.segments = vec![
            Segment::Line(p(r, d)),
            Segment::Line(p(r, t)),
            Segment::Line(p(l, t)),
        ];
    } else if tool == Tool::Ellipse {
        let (x, y) = ((l + r) * 0.5, (t + d) * 0.5);
        // Control distance for a quarter circle, scaled independently on each axis.
        let k = 2. * (2_f64.sqrt() - 1.) / 3.;
        let (u, v) = (w * k, h * k);
        c.start = p(r, y);
        c.segments = vec![
            Segment::Cubic(p(r, y + v), p(x + u, t), p(x, t)),
            Segment::Cubic(p(x - u, t), p(l, y + v), p(l, y)),
            Segment::Cubic(p(l, y - v), p(x - u, d), p(x, d)),
            Segment::Cubic(p(x + u, d), p(r, y - v), p(r, y)),
        ];
    } else {
        return None;
    }
    Some(c)
}

fn trace(ctx: &mut dyn DrawCtx, c: &Contour) {
    ctx.move_to(c.start.x, c.start.y);
    for &s in &c.segments {
        match s {
            Segment::Line(p) => ctx.line_to(p.x, p.y),
            Segment::Quadratic(a, p) => ctx.quad_to(a.x, a.y, p.x, p.y),
            Segment::Cubic(a, b, p) => ctx.cubic_to(a.x, a.y, b.x, b.y, p.x, p.y),
        }
    }
    if c.closed {
        ctx.close_path();
    }
}

pub fn dot(ctx: &mut dyn DrawCtx, p: Point, color: Color, r: f64) {
    ctx.set_fill_color(color);
    ctx.begin_path();
    ctx.circle(p.x, p.y, r);
    ctx.fill();
}

pub fn handle(ctx: &mut dyn DrawCtx, p: Point, h: Point, line: Color, ink: Color) {
    ctx.set_line_width(1.);
    ctx.set_stroke_color(line);
    ctx.begin_path();
    ctx.move_to(p.x, p.y);
    ctx.line_to(h.x, h.y);
    ctx.stroke();
    dot(ctx, h, ink, 4.);
}
