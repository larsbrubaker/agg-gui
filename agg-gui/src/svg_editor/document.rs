//! Editable anchors, per-point constraints and the axes belong to the same
//! undo snapshot. Match the unmodified walks before applying each gesture.
use super::{
    leaders::{self, Guide, Hold, EPS},
    selection::{Part, Pick},
    Grabbed, *,
};
use agg_path_edit::{Anchor, Contour as Walk, Point as P};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Mode {
    Sharp,
    Matched,
    Aligned,
    Free,
}
impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Sharp => "Sharp",
            Self::Matched => "Matched",
            Self::Aligned => "Aligned",
            Self::Free => "Free",
        }
    }
    pub fn named(name: &str) -> Option<Self> {
        [Self::Sharp, Self::Matched, Self::Aligned, Self::Free]
            .into_iter()
            .find(|m| m.label() == name)
    }
}

pub(super) type Slot = (usize, usize);
#[derive(Default, Clone, PartialEq)]
pub(super) struct Document {
    pub path: Path,
    pub axes: [Option<f64>; 2],
    modes: BTreeMap<Slot, Mode>,
}

fn p(v: Point) -> P {
    P::new(v.x, v.y)
}
fn point(v: P) -> Point {
    Point::new(v.x, v.y)
}
fn along(a: P, b: P, t: f64) -> P {
    P::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}
fn infer(a: &Anchor) -> Mode {
    match (a.incoming_handle, a.outgoing_handle) {
        (None, None) => Mode::Sharp,
        (Some(h), Some(k)) => {
            let o = a.position;
            if along(h, k, 0.5).distance(o) < EPS {
                Mode::Matched
            } else if along(o, h, -o.distance(k) / o.distance(h)).distance(k) < EPS {
                Mode::Aligned
            } else {
                Mode::Free
            }
        }
        _ => Mode::Free,
    }
}

fn convert(c: &mut Walk, i: usize, mode: Mode) {
    let n = c.anchors.len();
    let o = c.anchors[i].position;
    let prev = (i > 0 || c.is_closed).then(|| c.anchors[(i + n - 1) % n].position);
    let next = (i + 1 < n || c.is_closed).then(|| c.anchors[(i + 1) % n].position);
    let a = &mut c.anchors[i];
    if mode == Mode::Sharp {
        a.incoming_handle = None;
        a.outgoing_handle = None;
        return;
    }
    let l = prev.map_or(0., |v| {
        a.incoming_handle
            .map_or(o.distance(v) / 3., |h| h.distance(o))
    });
    let r = next.map_or(0., |v| {
        a.outgoing_handle
            .map_or(o.distance(v) / 3., |h| h.distance(o))
    });
    let len = if l > 0. && r > 0. {
        (l + r) * 0.5
    } else {
        l.max(r)
    };
    let tangent = offset_p(o, prev.unwrap_or(o), next.unwrap_or(o));
    let dir = a
        .outgoing_handle
        .or_else(|| a.incoming_handle.map(|h| along(o, h, -1.)))
        .unwrap_or(tangent);
    let dir = if o.distance(dir) < EPS {
        P::new(o.x + 1., o.y)
    } else {
        dir
    };
    let scale = |v: f64| along(o, dir, v / o.distance(dir));
    let free = mode == Mode::Free;
    if prev.is_some() && !(free && a.incoming_handle.is_some()) {
        a.incoming_handle = Some(scale(-if mode == Mode::Matched { len } else { l }));
    }
    if next.is_some() && !(free && a.outgoing_handle.is_some()) {
        a.outgoing_handle = Some(scale(if mode == Mode::Matched { len } else { r }));
    }
}
fn offset_p(o: P, a: P, b: P) -> P {
    P::new(o.x + (b.x - a.x), o.y + (b.y - a.y))
}

fn frame(path: &mut [Walk], axis: usize, center: f64, inverse: bool) {
    for a in path.iter_mut().flat_map(|c| &mut c.anchors) {
        for v in std::iter::once(&mut a.position)
            .chain(&mut a.incoming_handle)
            .chain(&mut a.outgoing_handle)
        {
            if inverse {
                v.x += center;
            }
            if axis == 1 {
                std::mem::swap(&mut v.x, &mut v.y);
            }
            if !inverse {
                v.x -= center;
            }
        }
    }
}

impl Document {
    pub fn new(path: Path) -> Self {
        Self {
            path,
            ..Default::default()
        }
    }
    fn slot(&self, pick: Pick) -> Slot {
        let c = &self.path.contours[pick.contour];
        let i = pick.index + usize::from(pick.part == Part::Second);
        (
            pick.contour,
            if c.welded() && i == c.segments.len() {
                0
            } else {
                i
            },
        )
    }
    fn walks(&self) -> (Vec<Walk>, Vec<Option<Mode>>) {
        let mut modes = vec![];
        let walks = self
            .path
            .contours
            .iter()
            .enumerate()
            .map(|(j, c)| {
                let n = c.segments.len() + 1 - usize::from(c.welded());
                let mut anchors: Vec<_> = (0..n)
                    .map(|i| {
                        let id = modes.len();
                        modes.push(self.modes.get(&(j, i)).copied());
                        Anchor::new(p(c.anchor(i)), id as i64)
                    })
                    .collect();
                for (i, s) in c.segments.iter().enumerate() {
                    let k = (i + 1) % n;
                    let (o, b) = (anchors[i].position, anchors[k].position);
                    let (h, t) = match *s {
                        Segment::Line(_) => continue,
                        Segment::Quadratic(q, _) => {
                            (along(o, p(q), 2. / 3.), along(b, p(q), 2. / 3.))
                        }
                        Segment::Cubic(h, t, _) => (p(h), p(t)),
                    };
                    anchors[i].outgoing_handle = (h != o).then_some(h);
                    anchors[k].incoming_handle = (t != b).then_some(t);
                }
                Walk {
                    anchors,
                    is_closed: c.closed,
                }
            })
            .collect();
        (walks, modes)
    }

    fn write(&mut self, walks: Vec<Walk>, modes: &[Option<Mode>]) {
        self.modes.clear();
        self.path.contours.clear();
        for c in walks {
            let n = c.anchors.len();
            if n < 2 {
                continue;
            }
            let mut out = Contour::new(point(c.anchors[0].position));
            out.closed = c.is_closed;
            for (i, a) in c.anchors.iter().enumerate() {
                if let Some(Some(m)) = modes.get(a.anchor_index as usize) {
                    self.modes.insert((self.path.contours.len(), i), *m);
                }
                if i + 1 == n && !c.is_closed {
                    break;
                }
                let b = &c.anchors[(i + 1) % n];
                if a.outgoing_handle.is_some() || b.incoming_handle.is_some() {
                    out.segments.push(Segment::Cubic(
                        point(a.outgoing_handle.unwrap_or(a.position)),
                        point(b.incoming_handle.unwrap_or(b.position)),
                        point(b.position),
                    ));
                } else if i + 1 < n {
                    out.segments.push(Segment::Line(point(b.position)));
                }
            }
            self.path.contours.push(out);
        }
    }

    pub fn mode(&self, pick: Pick) -> Option<Mode> {
        if pick.index > self.path.contours.get(pick.contour)?.segments.len() {
            return None;
        }
        let (j, i) = self.slot(pick);
        Some(
            self.modes
                .get(&(j, i))
                .copied()
                .unwrap_or_else(|| infer(&self.walks().0[j].anchors[i])),
        )
    }

    /// Turns a mirror guide on or off. One turned on makes the drawing symmetric: it keeps the
    /// half that everything selected is in or, when that says nothing, the fuller one. Returns
    /// where that leaves `pick`, if it is still there.
    pub fn toggle(
        &mut self,
        axis: usize,
        pick: Option<Pick>,
        points: &BTreeSet<Slot>,
    ) -> Option<Pick> {
        if self.axes[axis].take().is_some() {
            return pick;
        }
        let (a, b) = self
            .path
            .bounds()
            .unwrap_or((Point::ORIGIN, Point::new(100., 100.)));
        self.axes[axis] = Some(if axis == 0 {
            (a.x + b.x) / 2.
        } else {
            (a.y + b.y) / 2.
        });
        self.reflect(axis, pick, points)
    }
    fn reflect(
        &mut self,
        axis: usize,
        pick: Option<Pick>,
        points: &BTreeSet<Slot>,
    ) -> Option<Pick> {
        let center = self.axes[axis]?;
        let (mut path, modes) = self.walks();
        frame(&mut path, axis, center, false);
        // Already symmetric: toggling a guide must leave the original
        // SVG commands, coordinates and selection bit-for-bit intact.
        if agg_path_edit::pairs(&path, EPS)
            .iter()
            .all(|row| !row.is_empty())
        {
            return pick;
        }
        let selected = pick.map(|p| {
            let (j, i) = self.slot(p);
            path[j].anchors[i].clone()
        });
        let balance: i64 = path
            .iter()
            .flat_map(|c| &c.anchors)
            .map(|a| {
                if a.position.x.abs() < EPS {
                    0
                } else {
                    a.position.x.signum() as i64
                }
            })
            .sum();
        // the points on the line itself are in either half
        let mut sides = points
            .iter()
            .map(|&(c, k)| path[c].anchors[k].position.x)
            .chain(selected.as_ref().map(|a| a.position.x))
            .filter(|x| x.abs() > EPS)
            .map(f64::signum);
        let kept = sides
            .next()
            .filter(|&first| sides.all(|s| s == first))
            .unwrap_or(balance as f64);
        agg_path_edit::symmetrize(&mut path, if kept < 0. { -1. } else { 1. }, EPS);
        let result = selected.and_then(|s| {
            path.iter().enumerate().find_map(|(j, c)| {
                c.anchors
                    .iter()
                    .position(|a| {
                        a.anchor_index == s.anchor_index && a.position.distance(s.position) < EPS
                    })
                    .map(|index| Pick {
                        contour: j,
                        index,
                        part: Part::Anchor,
                    })
            })
        });
        frame(&mut path, axis, center, true);
        self.write(path, &modes);
        result
    }
    pub fn append(&mut self, c: Contour) {
        self.path.contours.push(c);
        for axis in 0..2 {
            if self.axes[axis].is_some() {
                self.reflect(axis, None, &BTreeSet::new());
            }
        }
    }

    pub fn common_mode(&self, points: &BTreeSet<Slot>) -> Option<Mode> {
        let (path, _) = self.walks();
        let mut modes = points.iter().map(|&(c, k)| {
            self.modes
                .get(&(c, k))
                .copied()
                .unwrap_or_else(|| infer(&path[c].anchors[k]))
        });
        let first = modes.next()?;
        modes.all(|m| m == first).then_some(first)
    }

    fn guides(&self, path: &[Walk]) -> Vec<Guide> {
        let axes = self.axes.into_iter().enumerate();
        axes.filter_map(|(axis, center)| {
            let center = center?;
            let mut base = path.to_vec();
            frame(&mut base, axis, center, false);
            Some((axis, center, agg_path_edit::pairs(&base, EPS)))
        })
        .collect()
    }

    fn leaders(
        &self,
        path: &[Walk],
        guides: &[Guide],
        hold: &Hold,
        points: &BTreeSet<Slot>,
    ) -> Vec<leaders::Leader> {
        let shapes = if path.len() > 1 {
            shapes(&self.path.contours)
        } else {
            vec![]
        };
        leaders::of_drag(path, guides, points, hold, &shapes)
    }

    /// Where the point is that stands for an edge or a fill pressed at `pressed` and moves as the
    /// mouse does: `pick` or, when a mirror guide has that follow from the other side, its image.
    pub fn led(
        &self,
        pick: Pick,
        pressed: Point,
        held: Grabbed,
        points: &BTreeSet<Slot>,
    ) -> Option<Point> {
        let (path, _) = self.walks();
        let guides = self.guides(&path);
        let slot = self.slot(pick);
        let hold = hold(&path, slot, pressed, held);
        let leading = self.leaders(&path, &guides, &hold, points);
        let leading: BTreeSet<_> = leading.into_iter().map(|l| l.slot).collect();
        let images = leaders::images(&guides, slot).into_iter();
        let (c, k) = images.into_iter().find(|s| leading.contains(s))?;
        Some(point(path[c].anchors[k].position))
    }

    /// Apply `op` to what `pick` grabs, and to its mirrored partners. For an anchor, `points` is
    /// the whole selection, which goes along.
    pub fn edit(&mut self, pick: Pick, op: Edit, points: &BTreeSet<Slot>) {
        let group = pick.part == Part::Anchor && points.len() > 1;
        let (j, i) = self.slot(pick);
        if let Edit::Drag { from, to, .. } = op {
            if pick.part == Part::Anchor && self.axes == [None, None] {
                if group {
                    for (c, contour) in self.path.contours.iter_mut().enumerate() {
                        contour.drag_anchors(|k| points.contains(&(c, k)), from, to);
                    }
                } else {
                    self.path.contours[j].drag(pick, from, to);
                }
                return;
            }
        }
        let (mut path, mut modes) = self.walks();
        let maps = self.guides(&path);
        let mut slots = vec![(j, i)];
        let mut leading = vec![];
        if group {
            slots = if let Edit::Drag { from, held, .. } = op {
                let hold = hold(&path, (j, i), from, held);
                leading = self.leaders(&path, &maps, &hold, points);
                leading.iter().map(|l| l.slot).collect()
            } else {
                leaders::one_of_each(&path, &maps, points, (j, i))
            };
        }
        let mode = if group {
            self.common_mode(points)
        } else {
            self.mode(pick)
        };
        // Unlocking existing controls changes the constraint only. Avoid a
        // coordinate round trip through both axis frames for a metadata edit.
        if let Edit::Convert(next) = op {
            if mode == Some(next)
                || matches!(
                    (mode, next),
                    (Some(Mode::Matched), Mode::Aligned | Mode::Free)
                        | (Some(Mode::Aligned), Mode::Free)
                )
            {
                for (_, _, map) in &maps {
                    for (c, k) in slots.clone() {
                        if let Some(p) = map[c].get(k) {
                            slots.push((p.contour, p.index));
                        }
                    }
                }
                for slot in slots {
                    self.modes.insert(slot, next);
                }
                return;
            }
        }
        let incoming = pick.part == Part::Second;
        match op {
            Edit::Convert(m) => {
                for &(c, k) in &slots {
                    convert(&mut path[c], k, m);
                    modes[path[c].anchors[k].anchor_index as usize] = Some(m);
                }
            }
            Edit::Delete => {}
            Edit::Drag {
                from,
                to,
                merge: tolerance,
                ..
            } => {
                let (a, b) = (p(from), p(to));
                match pick.part {
                    Part::Anchor if group => {
                        for leader in &leading {
                            let (c, k) = leader.slot;
                            let v = &mut path[c].anchors[k];
                            let mut to = offset_p(v.position, a, b);
                            if leader.keeps[0] {
                                to.x = v.position.x;
                            }
                            if leader.keeps[1] {
                                to.y = v.position.y;
                            }
                            v.move_to(to);
                        }
                    }
                    Part::Anchor => {
                        let target = offset_p(path[j].anchors[i].position, a, b);
                        if let [(axis, center, map)] = maps.as_slice() {
                            if let Some(peer) = map[j].get(i).filter(|p| p.contour == j) {
                                let t = if *axis == 0 {
                                    P::new(target.x - center, target.y)
                                } else {
                                    P::new(target.y - center, target.x)
                                };
                                frame(&mut path, *axis, *center, false);
                                let changed = if peer.index == i {
                                    t.x.abs() > tolerance && path[j].split(i, t, EPS)
                                } else {
                                    let x = path[j].anchors[i].position.x;
                                    (t.x.abs() < tolerance || x * t.x < 0.)
                                        && path[j].merge(i, peer.index, t.y)
                                };
                                frame(&mut path, *axis, *center, true);
                                if changed {
                                    self.write(path, &modes);
                                    return;
                                }
                            }
                        }
                        path[j].anchors[i].move_to(target);
                    }
                    Part::First | Part::Second => {
                        let v = &mut path[j].anchors[i];
                        let (h, k) = if incoming {
                            (&mut v.incoming_handle, &mut v.outgoing_handle)
                        } else {
                            (&mut v.outgoing_handle, &mut v.incoming_handle)
                        };
                        let o = v.position;
                        let q = offset_p(h.unwrap_or(o), a, b);
                        *h = Some(q);
                        if let Some(other) = k {
                            match mode {
                                Some(Mode::Matched) => *other = along(o, q, -1.),
                                Some(Mode::Aligned) if q.distance(o) > EPS => {
                                    *other = along(o, q, -o.distance(*other) / o.distance(q))
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
        // Use only pre-gesture partners. Both axes also update the diagonal.
        let mut affected: BTreeSet<_> = slots.iter().copied().collect();
        for (axis, center, map) in maps {
            frame(&mut path, axis, center, false);
            let sources = slots.clone();
            for &(c, k) in &sources {
                let Some(peer) = map[c].get(k) else {
                    continue;
                };
                let dest = (peer.contour, peer.index);
                if dest == (c, k) {
                    let v = &mut path[c].anchors[k];
                    v.move_to(P::new(0., v.position.y));
                    if peer.reversed {
                        if matches!(mode, Some(Mode::Matched | Mode::Aligned))
                            && matches!(op, Edit::Drag { .. })
                        {
                            for h in [&mut v.incoming_handle, &mut v.outgoing_handle]
                                .into_iter()
                                .flatten()
                            {
                                h.y = v.position.y;
                            }
                        }
                        if incoming {
                            v.outgoing_handle = v.incoming_handle.map(P::reflected);
                        } else {
                            v.incoming_handle = v.outgoing_handle.map(P::reflected);
                        }
                    }
                } else if affected.insert(dest) {
                    let mut copy = path[c].anchors[k].reflection(peer.reversed);
                    let target = &mut path[dest.0].anchors[dest.1];
                    modes[target.anchor_index as usize] = modes[copy.anchor_index as usize];
                    copy.anchor_index = target.anchor_index;
                    *target = copy;
                    slots.push(dest);
                }
            }
            frame(&mut path, axis, center, true);
        }
        if matches!(op, Edit::Delete) {
            slots.sort_unstable();
            for (c, k) in slots.into_iter().rev() {
                if pick.part == Part::Anchor {
                    path[c].anchors.remove(k);
                } else {
                    convert(&mut path[c], k, Mode::Sharp);
                    modes[path[c].anchors[k].anchor_index as usize] = Some(Mode::Sharp);
                }
            }
        }
        self.write(path, &modes);
    }

    pub fn anchor_pick(&self, pick: Pick) -> Pick {
        let (contour, index) = self.slot(pick);
        Pick {
            contour,
            index,
            part: Part::Anchor,
        }
    }
}

/// What a press at `from` on `slot` has hold of. An edge is the one from `slot` to the next point.
fn hold(path: &[Walk], slot: Slot, from: Point, held: Grabbed) -> Hold {
    let (contour, index) = slot;
    let next = (contour, (index + 1) % path[contour].anchors.len());
    let (pressed, ends) = match held {
        Grabbed::Point => (None, vec![slot]),
        Grabbed::Edge => (Some(p(from)), vec![slot, next]),
        Grabbed::Fill => (Some(p(from)), vec![]),
    };
    Hold {
        slot,
        pressed,
        ends,
    }
}

#[derive(Clone, Copy)]
pub(super) enum Edit {
    Convert(Mode),
    Drag {
        from: Point,
        to: Point,
        /// How close to a mirror line an anchor on its own merges with its image.
        merge: f64,
        /// What the mouse has hold of, pressed at `from`. By an edge or a fill a contour selected
        /// whole keeps its form even when it is its own mirror image.
        held: Grabbed,
    },
    Delete,
}

impl Document {
    pub(super) fn subdivide(&mut self, j: usize, i: usize, t: f64) -> bool {
        if !self.path.contours[j].subdivide(i, t) {
            return false;
        }
        self.modes = std::mem::take(&mut self.modes)
            .into_iter()
            .map(|((c, k), m)| ((c, k + usize::from(c == j && k > i)), m))
            .collect();
        true
    }
    pub(super) fn fit_curves(&mut self, points: &BTreeSet<Slot>, tolerance: f64) -> bool {
        let before = self.path.clone();
        if !self.path.fit_curves(points, tolerance) {
            return false;
        }
        self.modes = std::mem::take(&mut self.modes)
            .into_iter()
            .filter_map(|((c, k), m)| {
                let old = &before.contours[c];
                let new = &self.path.contours[c];
                let i = (0..new.anchor_count()).find(|&i| new.anchor(i) == old.anchor(k))?;
                Some(((c, i), m))
            })
            .collect();
        true
    }
}
