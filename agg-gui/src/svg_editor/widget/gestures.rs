//! This editor as the gestures drive it (`GestureHost`): what they decide about a press, a drag or
//! a click is in `../gesture.rs`, and this is where the points are, which are selected, and how the
//! drawing follows a drag. Every move starts again from the drawing as the press found it, so a
//! merge or a grid step can be taken back by moving on, and a drag is one undo step.
//!
//! A point is named by its [`Pick`]: the anchor's slot, or a curve handle. The selection is a set of
//! anchors, or one handle by itself. `State::pick` is the one of them the X and Y fields, the point
//! modes and the grid go by.
use super::super::gesture::{
    Gesture, GestureHost, Grab, Grabbed, Names, Outlines, Travel, ViewMove,
};
use super::*;
use selection::Part;

impl State {
    /// Passes an event on to the gesture in progress, which drives this editor in turn.
    pub(super) fn gesture<R>(&mut self, act: impl FnOnce(&mut Gesture<Pick>, &mut Self) -> R) -> R {
        let mut gesture = self.gesture.take();
        let result = act(&mut gesture, self);
        self.gesture = gesture;
        result
    }

    /// Selects nothing when moving `moved` since `old` merged or split points of its contour, since
    /// the slots selected are other points now. It counts anchors and not segments: a mirrored edit
    /// leaves out a straight side back to the start, which is no point.
    pub(super) fn drop_renumbered(&mut self, old: &Document, moved: Pick) {
        let anchors = |doc: &Document| {
            let contour = doc.path.contours.get(moved.contour);
            contour.map(Contour::anchor_count)
        };
        if anchors(old) != anchors(&self.doc) {
            self.select(None);
        }
    }

    pub(super) fn select(&mut self, pick: Option<Pick>) {
        self.set_selection(pick.into_iter().collect());
    }

    pub(super) fn point_mode(&self) -> Option<Mode> {
        if self.points.len() > 1 {
            self.doc.common_mode(&self.points)
        } else {
            self.pick.and_then(|p| self.doc.mode(p))
        }
    }

    pub(super) fn select_all(&mut self) {
        let all = self.anchors().into_iter().map(|(pick, _)| pick).collect();
        self.set_selection(all);
    }

    /// Where a point is in the drawing, if it still means one.
    pub(super) fn place(&self, pick: Pick) -> Option<Point> {
        let c = self.doc.path.contours.get(pick.contour)?;
        match (pick.part, c.segments.get(pick.index)) {
            (Part::Anchor, _) => (pick.index <= c.segments.len()).then(|| c.anchor(pick.index)),
            (Part::First, Some(&(Segment::Cubic(h, _, _) | Segment::Quadratic(h, _))))
            | (Part::Second, Some(&Segment::Cubic(_, h, _))) => Some(h),
            _ => None,
        }
    }

    /// Whether a contour's curve handles are on screen: those of the picked point's contour are,
    /// and those of every contour that is selected whole.
    pub(super) fn shows_handles(&self, contour: usize) -> bool {
        self.pick.is_some_and(|p| p.contour == contour)
            || self.doc.path.contours.get(contour).is_some_and(|c| {
                let selected = self.points.range((contour, 0)..(contour + 1, 0));
                selected.count() == c.anchor_count()
            })
    }

    fn anchor_names(&self) -> Vec<Vec<Pick>> {
        let contours = self.doc.path.contours.iter().enumerate();
        contours
            .map(|(contour, c)| {
                let name = |index| anchor((contour, index));
                (0..c.anchor_count()).map(name).collect()
            })
            .collect()
    }
}

fn anchor((contour, index): Slot) -> Pick {
    Pick {
        contour,
        index,
        part: Part::Anchor,
    }
}

impl GestureHost for State {
    type Id = Pick;

    fn selection(&self) -> Vec<Pick> {
        match self.pick.filter(|p| p.part != Part::Anchor) {
            Some(handle) => vec![handle],
            None => self.points.iter().copied().map(anchor).collect(),
        }
    }

    /// Beside an anchor a handle is left out: moving its anchor moves it already. Of handles alone
    /// the first picked stays, since only one can be selected.
    fn set_selection(&mut self, picks: Vec<Pick>) {
        let anchors = || picks.iter().filter(|p| p.part == Part::Anchor);
        self.points = anchors().map(|p| (p.contour, p.index)).collect();
        self.pick = anchors().next_back().or(picks.first()).copied();
    }

    fn point_at(&self, at: Point) -> Option<Pick> {
        hit(&self.screen(), at, |c| self.shows_handles(c))
    }

    fn outlines(&self) -> Option<Outlines<Pick>> {
        Some(Outlines {
            contours: self.screen(),
            anchors: self.anchor_names(),
        })
    }

    fn positions(&self, picks: &[Pick]) -> Vec<Option<Point>> {
        let on_screen = |&pick| Some(self.on_screen(self.place(pick)?));
        picks.iter().map(on_screen).collect()
    }

    fn contours_of(&self, picks: &[Pick]) -> Vec<Option<usize>> {
        picks.iter().map(|pick| Some(pick.contour)).collect()
    }

    fn insert_point(&mut self, at: Point) -> Option<Pick> {
        match hit_shape(&self.screen(), at, 5.)? {
            ShapeHit::Edge {
                contour,
                segment,
                t,
            } => self.insert(contour, segment, t),
            ShapeHit::Body { .. } => None,
        }
    }

    fn begin_drag(&mut self, grab: &Grab<Pick>) {
        self.pick = Some(grab.leader);
        self.base = Some(self.doc.clone());
        self.snapping = None;
    }

    fn drag(&mut self, grab: &Grab<Pick>, travel: Travel) -> Option<Pick> {
        self.doc = self.base.clone()?;
        let from = self.local(travel.pressed);
        let mut to = self.local(travel.to);
        if self.grid.is_some() && self.snapping.is_none() {
            let led = grab.on != Grabbed::Point && self.doc.axes != [None, None];
            let led = led.then(|| self.doc.led(grab.leader, from, grab.on, &self.points));
            self.snapping = Some(led.flatten().or_else(|| self.place(grab.leader)));
        }
        if let (Some(step), Some(Some(leader))) = (self.grid, self.snapping) {
            let q = offset(leader, from, to);
            to = offset(
                from,
                leader,
                Point::new((q.x / step).round() * step, (q.y / step).round() * step),
            );
        }
        let edit = Edit::Drag {
            from,
            to,
            merge: 4. / self.zoom,
            held: grab.on,
        };
        self.doc.edit(grab.leader, edit, &self.points);
        None
    }

    fn end_drag(&mut self, grab: &Grab<Pick>) {
        let Some(old) = self.base.take() else {
            return;
        };
        self.drop_renumbered(&old, grab.leader);
        self.record(old);
    }

    fn cancel_drag(&mut self, _: &Grab<Pick>) -> Names {
        if let Some(base) = self.base.take() {
            self.doc = base;
        }
        Names::Kept
    }

    fn move_view(&mut self, how: ViewMove, travel: Travel) {
        match how {
            ViewMove::Pan => self.origin = offset(self.origin, travel.from, travel.to),
            ViewMove::Zoom => {
                self.zoom_about(travel.pressed, 1.01_f64.powf(travel.to.y - travel.from.y));
            }
        }
        crate::animation::request_draw();
    }
}

impl State {
    /// Adds a point part way along a segment, and one to each mirror image of it, as one undo step.
    fn insert(&mut self, contour: usize, segment: usize, t: f64) -> Option<Pick> {
        let old = self.doc.clone();
        if !self.doc.subdivide(contour, segment, t) {
            return None;
        }
        let at = self.doc.path.contours[contour].anchor(segment + 1);
        let mut images = vec![at];
        for (axis, center) in self.doc.axes.into_iter().enumerate() {
            if let Some(center) = center {
                for i in 0..images.len() {
                    let mut q = images[i];
                    if axis == 0 {
                        q.x = 2. * center - q.x;
                    } else {
                        q.y = 2. * center - q.y;
                    }
                    images.push(q);
                }
            }
        }
        for q in images.into_iter().skip(1) {
            if self
                .doc
                .path
                .contours
                .iter()
                .any(|c| (0..c.anchor_count()).any(|i| distance(c.anchor(i), q) < 1e-8))
            {
                continue;
            }
            if let Some(ShapeHit::Edge {
                contour,
                segment,
                t,
            }) = hit_shape(&self.doc.path.contours, q, 1. / self.zoom)
            {
                self.doc.subdivide(contour, segment, t);
            }
        }
        let c = &self.doc.path.contours[contour];
        let index = (0..c.anchor_count())
            .find(|&i| c.anchor(i) == at)
            .unwrap_or(segment + 1);
        self.record(old);
        Some(anchor((contour, index)))
    }
}
