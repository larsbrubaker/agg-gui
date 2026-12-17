//! Editable compound geometry. SVG path data uses the host's coordinates. SVG
//! documents use Y-down coordinates and are flipped at the document boundary.

use super::*;
use std::fmt::Write;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Segment {
    Line(Point),
    Quadratic(Point, Point),
    Cubic(Point, Point, Point),
}

impl Segment {
    pub fn end(self) -> Point {
        match self {
            Self::Line(p) | Self::Quadratic(_, p) | Self::Cubic(_, _, p) => p,
        }
    }

    /// Its control points and its end, without the point it starts from.
    pub(super) fn points(self) -> impl Iterator<Item = Point> {
        match self {
            Self::Line(p) => [None, None, Some(p)],
            Self::Quadratic(a, p) => [Some(a), None, Some(p)],
            Self::Cubic(a, b, p) => [Some(a), Some(b), Some(p)],
        }
        .into_iter()
        .flatten()
    }

    pub(super) fn map(self, f: impl Fn(Point) -> Point) -> Self {
        match self {
            Self::Line(p) => Self::Line(f(p)),
            Self::Quadratic(a, p) => Self::Quadratic(f(a), f(p)),
            Self::Cubic(a, b, p) => Self::Cubic(f(a), f(b), f(p)),
        }
    }
}

/// An explicit close is distinct from a line ending on the first point.
#[derive(Clone, Debug, PartialEq)]
pub struct Contour {
    pub start: Point,
    pub segments: Vec<Segment>,
    pub closed: bool,
}

impl Contour {
    pub fn new(start: Point) -> Self {
        Self {
            start,
            segments: Vec::new(),
            closed: false,
        }
    }

    pub fn map(&self, f: impl Fn(Point) -> Point) -> Self {
        Self {
            start: f(self.start),
            segments: self.segments.iter().map(|s| s.map(&f)).collect(),
            closed: self.closed,
        }
    }

    pub fn anchor(&self, i: usize) -> Point {
        if i == 0 {
            self.start
        } else {
            self.segments[i - 1].end()
        }
    }

    fn write_data(&self, out: &mut String) -> std::fmt::Result {
        write!(out, "M{} {}", self.start.x, self.start.y)?;
        for segment in &self.segments {
            match segment {
                Segment::Line(p) => write!(out, "L{} {}", p.x, p.y)?,
                Segment::Quadratic(a, p) => write!(out, "Q{} {} {} {}", a.x, a.y, p.x, p.y)?,
                Segment::Cubic(a, b, p) => {
                    write!(out, "C{} {} {} {} {} {}", a.x, a.y, b.x, b.y, p.x, p.y)?
                }
            }
        }
        if self.closed {
            out.push('Z');
        }
        Ok(())
    }

    pub fn data(&self) -> String {
        let mut out = String::new();
        let _ = self.write_data(&mut out);
        out
    }

    pub(super) fn points(&self) -> impl Iterator<Item = Point> + '_ {
        std::iter::once(self.start).chain(self.segments.iter().flat_map(|s| s.points()))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path {
    pub contours: Vec<Contour>,
}

impl Path {
    /// Accepts relative and shorthand commands, including arcs converted to cubics.
    pub fn parse(data: &str) -> Result<Self, String> {
        use svgtypes::SimplePathSegment::*;
        let mut contours = Vec::new();
        for command in svgtypes::SimplifyingPathParser::from(data) {
            let segment = match command.map_err(|e| e.to_string())? {
                MoveTo { x, y } => {
                    contours.push(Contour::new(Point::new(x, y)));
                    continue;
                }
                LineTo { x, y } => Segment::Line(Point::new(x, y)),
                Quadratic { x1, y1, x, y } => {
                    Segment::Quadratic(Point::new(x1, y1), Point::new(x, y))
                }
                CurveTo {
                    x1,
                    y1,
                    x2,
                    y2,
                    x,
                    y,
                } => Segment::Cubic(Point::new(x1, y1), Point::new(x2, y2), Point::new(x, y)),
                ClosePath => {
                    if let Some(c) = contours.last_mut() {
                        c.closed = true;
                    }
                    continue;
                }
            };
            contours
                .last_mut()
                .ok_or("Missing move")?
                .segments
                .push(segment);
        }
        Self::checked(contours)
    }

    fn checked(mut contours: Vec<Contour>) -> Result<Self, String> {
        contours.retain(|c| !c.segments.is_empty());
        if contours.is_empty()
            || contours
                .iter()
                .flat_map(Contour::points)
                .any(|p| !p.x.is_finite() || !p.y.is_finite())
        {
            return Err("No usable path in the drawing".into());
        }
        Ok(Self { contours })
    }

    /// Imports visible vector outlines with transforms baked in. Paint, text
    /// and image assets are outside this single-path editor's data model.
    pub fn from_svg(svg: &[u8]) -> Result<Self, String> {
        fn visit(group: &usvg::Group, height: f64, out: &mut Vec<Contour>) {
            use usvg::tiny_skia_path::PathSegment::*;
            for node in group.children() {
                match node {
                    usvg::Node::Group(g) => visit(g, height, out),
                    usvg::Node::Path(p) if p.is_visible() => {
                        let map = |mut point: usvg::tiny_skia_path::Point| {
                            p.abs_transform().map_point(&mut point);
                            Point::new(f64::from(point.x), height - f64::from(point.y))
                        };
                        for cmd in p.data().segments() {
                            let s = match cmd {
                                MoveTo(a) => {
                                    out.push(Contour::new(map(a)));
                                    continue;
                                }
                                LineTo(a) => Segment::Line(map(a)),
                                QuadTo(a, b) => Segment::Quadratic(map(a), map(b)),
                                CubicTo(a, b, c) => Segment::Cubic(map(a), map(b), map(c)),
                                Close => {
                                    if let Some(c) = out.last_mut() {
                                        c.closed = true;
                                    }
                                    continue;
                                }
                            };
                            if let Some(c) = out.last_mut() {
                                c.segments.push(s);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        let tree =
            usvg::Tree::from_data(svg, &usvg::Options::default()).map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        visit(tree.root(), f64::from(tree.size().height()), &mut out);
        Self::checked(out)
    }

    pub fn data(&self) -> String {
        self.contours.iter().map(Contour::data).collect()
    }

    pub(super) fn bounds(&self) -> Option<(Point, Point)> {
        let mut points = self.contours.iter().flat_map(Contour::points);
        let p = points.next()?;
        Some(points.fold((p, p), |(lo, hi), p| {
            (
                Point::new(lo.x.min(p.x), lo.y.min(p.y)),
                Point::new(hi.x.max(p.x), hi.y.max(p.y)),
            )
        }))
    }

    /// Export opens as strokes so SVG's implicit closing edge cannot fill them.
    pub fn svg(&self) -> String {
        let (lo, hi) = self.bounds().unwrap_or((Point::ORIGIN, Point::new(1., 1.)));
        let (w, h) = (hi.x - lo.x, hi.y - lo.y);
        let pad = (w.max(h) * 0.02).max(0.001);
        let mut out = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}" viewBox="{} {} {} {}"><g transform="scale(1 -1)">"#,
            w + 2. * pad,
            h + 2. * pad,
            lo.x - pad,
            -hi.y - pad,
            w + 2. * pad,
            h + 2. * pad
        );
        for closed in [true, false] {
            let d: String = self
                .contours
                .iter()
                .filter(|c| c.closed == closed)
                .map(Contour::data)
                .collect();
            if d.is_empty() {
                continue;
            }
            if closed {
                let _ = write!(out, r#"<path fill-rule="evenodd" d="{d}"/>"#);
            } else {
                let _ = write!(
                    out,
                    r#"<path fill="none" stroke="black" stroke-width="{}" d="{d}"/>"#,
                    pad * 0.5
                );
            }
        }
        out.push_str("</g></svg>");
        out
    }
}
