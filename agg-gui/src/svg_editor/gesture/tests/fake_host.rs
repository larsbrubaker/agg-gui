//! A small editor for the gesture tests, awkward in every way a real one is: its points are
//! numbers in one list for the whole drawing, handles and closes included; a closed contour that
//! ends in a curve has its start twice; handles can be selected; a drag may split the point it
//! moves, which renumbers the rest; and the drawing can be edited from elsewhere during a press.
use super::super::*;
use super::distance;
use crate::svg_editor::{Contour, Path, Segment};
use std::cell::Cell;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Vertex {
    /// The first point of a contour.
    Start(Point),
    /// The end of a side.
    End(Point),
    /// A control point, and whether it belongs to the anchor before it rather than the one after.
    Handle(Point, bool),
    /// The end of a closed contour. It has a number, but is no point.
    Close,
}

#[derive(Default)]
pub(super) struct Fake {
    list: Vec<Vertex>,
    pub selected: Vec<i64>,
    /// The drawing as each undo step found it.
    undo: Vec<Vec<Vertex>>,
    /// What the drag in progress began from, for its undo step and for cancelling it.
    base: Option<Vec<Vertex>>,
    edited_elsewhere: bool,
    renumbered_elsewhere: bool,
    /// Whether the next move of a point on its own splits it in two.
    pub splits: bool,
    split: bool,
    pub grabs: Vec<Grab<i64>>,
    pub view: Vec<(ViewMove, Travel)>,
    /// How often the outlines have been asked for.
    pub reads: Cell<usize>,
}

impl Fake {
    pub fn new(data: &str) -> Self {
        let mut list = Vec::new();
        for c in Path::parse(data).unwrap().contours {
            list.push(Vertex::Start(c.start));
            for s in c.segments {
                match s {
                    Segment::Line(p) => list.push(Vertex::End(p)),
                    Segment::Quadratic(h, p) => {
                        list.extend([Vertex::Handle(h, true), Vertex::End(p)]);
                    }
                    Segment::Cubic(h, k, p) => list.extend([
                        Vertex::Handle(h, true),
                        Vertex::Handle(k, false),
                        Vertex::End(p),
                    ]),
                }
            }
            if c.closed {
                list.push(Vertex::Close);
            }
        }
        Self {
            list,
            ..Self::default()
        }
    }

    pub fn at(&self, id: i64) -> Point {
        self.place(id).unwrap()
    }

    pub fn undo_steps(&self) -> usize {
        self.undo.len()
    }

    /// The place of every number, to compare drawings with.
    pub fn drawing(&self) -> Vec<Option<Point>> {
        (0..self.list.len() as i64).map(|i| self.place(i)).collect()
    }

    /// Someone else moves a point, so the drawing from before the press is gone.
    pub fn edit_elsewhere(&mut self, id: i64) {
        self.shift(&BTreeSet::from([id]), 1., 1.);
        self.base = Some(self.list.clone());
        self.edited_elsewhere = true;
    }

    /// Someone else adds a point after `id`, so every number past it means another point now.
    pub fn renumber_elsewhere(&mut self, id: i64) {
        let copy = Vertex::End(self.at(id));
        self.list.insert(id as usize + 1, copy);
        self.base = self.base.is_some().then(|| self.list.clone());
        self.edited_elsewhere = true;
        self.renumbered_elsewhere = true;
    }

    fn vertex(&self, id: i64) -> Option<Vertex> {
        self.list.get(usize::try_from(id).ok()?).copied()
    }

    fn place(&self, id: i64) -> Option<Point> {
        match self.vertex(id)? {
            Vertex::Start(p) | Vertex::End(p) | Vertex::Handle(p, _) => Some(p),
            Vertex::Close => None,
        }
    }

    fn is_anchor(&self, id: i64) -> bool {
        matches!(self.vertex(id), Some(Vertex::Start(_) | Vertex::End(_)))
    }

    /// First and last number of each contour's points, and whether it is closed.
    fn contours(&self) -> Vec<(i64, i64, bool)> {
        let mut out: Vec<(i64, i64, bool)> = Vec::new();
        for (i, v) in self.list.iter().enumerate() {
            let i = i as i64;
            match v {
                Vertex::Start(_) => out.push((i, i, false)),
                Vertex::Close => out.last_mut().unwrap().2 = true,
                _ => out.last_mut().unwrap().1 = i,
            }
        }
        out
    }

    /// Every anchor, the handles of a lone selected corner, and any handle that is itself selected.
    fn shows(&self, id: i64) -> bool {
        let owner = match self.vertex(id) {
            Some(Vertex::Handle(_, true)) => id - 1,
            Some(Vertex::Handle(_, false)) => id + 1,
            Some(Vertex::Close) | None => return false,
            _ => return true,
        };
        self.selected == [owner] || self.selected.contains(&id)
    }

    fn shift(&mut self, ids: &BTreeSet<i64>, dx: f64, dy: f64) {
        for &id in ids {
            if let Vertex::Start(p) | Vertex::End(p) | Vertex::Handle(p, _) =
                &mut self.list[id as usize]
            {
                *p = Point::new(p.x + dx, p.y + dy);
            }
        }
    }

    /// What moves when `id` does: both copies of it, and an anchor's handles.
    fn carry(&self, id: i64, repeats: &[(i64, i64)], moved: &mut BTreeSet<i64>) {
        let twin = repeats.iter().find(|r| r.0 == id || r.1 == id);
        for id in twin.map_or([id, id], |r| [r.0, r.1]) {
            moved.insert(id);
            if self.is_anchor(id) {
                if let Some(Vertex::Handle(_, true)) = self.vertex(id + 1) {
                    moved.insert(id + 1);
                }
                if let Some(Vertex::Handle(_, false)) = self.vertex(id - 1) {
                    moved.insert(id - 1);
                }
            }
        }
    }
}

impl GestureHost for Fake {
    type Id = i64;

    fn selection(&self) -> Vec<i64> {
        self.selected.clone()
    }
    fn set_selection(&mut self, points: Vec<i64>) {
        self.selected = points;
    }
    fn point_at(&self, at: Point) -> Option<i64> {
        (0..self.list.len() as i64)
            .filter(|&id| self.shows(id))
            .filter_map(|id| Some((id, distance(self.place(id)?, at))))
            .filter(|&(_, d)| d <= 5.)
            .reduce(|a, b| if b.1 < a.1 { b } else { a })
            .map(|(id, _)| id)
    }
    fn outlines(&self) -> Option<Outlines<i64>> {
        self.reads.set(self.reads.get() + 1);
        let mut outlines = Outlines {
            contours: Vec::new(),
            anchors: Vec::new(),
        };
        let repeats = self.repeats();
        for (first, last, closed) in self.contours() {
            let mut contour = Contour::new(self.place(first)?);
            contour.closed = closed;
            let mut names = vec![first];
            let mut handles = Vec::new();
            for id in first + 1..=last {
                let p = self.place(id)?;
                if !self.is_anchor(id) {
                    handles.push(p);
                    continue;
                }
                contour.segments.push(match handles[..] {
                    [] => Segment::Line(p),
                    [h] => Segment::Quadratic(h, p),
                    [h, k] => Segment::Cubic(h, k, p),
                    _ => return None,
                });
                handles.clear();
                if !repeats.iter().any(|r| r.0 == id) {
                    names.push(id);
                }
            }
            outlines.contours.push(contour);
            outlines.anchors.push(names);
        }
        Some(outlines)
    }
    /// Both copies of a point stored twice, as a plain walk over the list gives them.
    fn anchors(&self) -> Vec<(i64, Point)> {
        (0..self.list.len() as i64)
            .filter(|&id| self.is_anchor(id))
            .map(|id| (id, self.at(id)))
            .collect()
    }
    fn positions(&self, points: &[i64]) -> Vec<Option<Point>> {
        points.iter().map(|&id| self.place(id)).collect()
    }
    fn contours_of(&self, points: &[i64]) -> Vec<Option<usize>> {
        let contours = self.contours();
        points
            .iter()
            .map(|id| contours.iter().position(|c| (c.0..=c.1).contains(id)))
            .collect()
    }
    fn repeats(&self) -> Vec<(i64, i64)> {
        self.contours()
            .into_iter()
            .filter(|&(first, last, closed)| {
                closed && last > first && self.place(first) == self.place(last)
            })
            .map(|(first, last, _)| (last, first))
            .collect()
    }
    /// Splits the straight side at `at`.
    fn insert_point(&mut self, at: Point) -> Option<i64> {
        let outlines = self.outlines()?;
        let ShapeHit::Edge {
            contour,
            segment,
            t,
        } = hit_shape(&outlines.contours, at, 5.)?
        else {
            return None;
        };
        let c = &outlines.contours[contour];
        let n = outlines.anchors[contour].len();
        let (a, b) = (c.anchor(segment), c.anchor((segment + 1) % n));
        let id = outlines.anchors[contour][segment] + 1;
        self.undo.push(self.list.clone());
        let p = Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
        self.list.insert(id as usize, Vertex::End(p));
        Some(id)
    }
    fn begin_drag(&mut self, grab: &Grab<i64>) {
        self.grabs.push(*grab);
        self.base = Some(self.list.clone());
        self.edited_elsewhere = false;
        self.renumbered_elsewhere = false;
        self.split = false;
    }
    fn drag(&mut self, grab: &Grab<i64>, travel: Travel) -> Option<i64> {
        let mut renamed = None;
        let mut leader = grab.leader;
        if std::mem::take(&mut self.splits) && !grab.whole_selection {
            let copy = self.list[leader as usize];
            self.list.insert(leader as usize + 1, copy);
            leader += 1;
            self.split = true;
            self.selected = vec![leader];
            renamed = Some(leader);
        }
        let repeats = self.repeats();
        let mut moved = BTreeSet::new();
        if grab.whole_selection {
            for &id in &self.selected {
                self.carry(id, &repeats, &mut moved);
            }
        } else {
            self.carry(leader, &repeats, &mut moved);
        }
        let (dx, dy) = (travel.to.x - travel.from.x, travel.to.y - travel.from.y);
        self.shift(&moved, dx, dy);
        renamed
    }
    fn end_drag(&mut self, _: &Grab<i64>) {
        if let Some(base) = self.base.take() {
            if base != self.list {
                self.undo.push(base);
            }
        }
    }
    fn cancel_drag(&mut self, grab: &Grab<i64>) -> Names {
        if self.edited_elsewhere {
            self.end_drag(grab);
            return if self.renumbered_elsewhere {
                Names::Lost
            } else {
                Names::Kept
            };
        }
        if let Some(base) = self.base.take() {
            self.list = base;
        }
        if self.split {
            Names::Lost
        } else {
            Names::Kept
        }
    }
    fn move_view(&mut self, how: ViewMove, travel: Travel) {
        self.view.push((how, travel));
    }
}
