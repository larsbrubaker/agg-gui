//! Editable anchors, per-point constraints and the axes belong to the same
//! undo snapshot. Match the unmodified walks before applying each gesture.
use super::{
    selection::{Part, Pick},
    *,
};
use agg_path_edit::{Anchor, Contour as Walk, Point as P};
use std::collections::{BTreeMap, BTreeSet};
const EPS: f64 = 1e-8;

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
        if pick.part == Part::Body
            || pick.index > self.path.contours.get(pick.contour)?.segments.len()
        {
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

    pub fn toggle(&mut self, axis: usize, pick: Option<Pick>) -> Option<Pick> {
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
        self.reflect(axis, pick)
    }
    fn reflect(&mut self, axis: usize, pick: Option<Pick>) -> Option<Pick> {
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
        let selected = pick.filter(|p| p.part != Part::Body).map(|p| {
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
        let kept = selected
            .as_ref()
            .map(|a| a.position.x)
            .filter(|x| x.abs() > EPS)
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
                self.reflect(axis, None);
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

    /// Apply `op` to what `pick` grabs, and to its mirrored partners. For an anchor, `points` is
    /// the whole selection. For a fill, it names the contours that move or go as one rigid
    /// shape, by any slot in each; when empty, the picked contour alone.
    pub fn edit(&mut self, pick: Pick, op: Edit, points: &BTreeSet<Slot>) {
        let group = pick.part == Part::Anchor && points.len() > 1;
        let (j, i) = self.slot(pick);
        let mut members = BTreeSet::from([j]);
        if pick.part == Part::Body {
            members.extend(points.iter().map(|&(c, _)| c));
        }
        if let Edit::Drag(from, to, _) = op {
            if !group && self.axes == [None, None] && matches!(pick.part, Part::Body | Part::Anchor)
            {
                for contour in members {
                    self.path.contours[contour].drag(Pick { contour, ..pick }, from, to);
                }
                return;
            }
        }
        let (mut path, mut modes) = self.walks();
        let mut maps = vec![];
        for (axis, center) in self.axes.into_iter().enumerate() {
            if let Some(center) = center {
                let mut base = path.clone();
                frame(&mut base, axis, center, false);
                maps.push((axis, center, agg_path_edit::pairs(&base, EPS)));
            }
        }
        let mut slots = vec![(j, i)];
        if pick.part == Part::Body {
            slots = members.iter().map(|&c| (c, i)).collect();
        }
        if group {
            // Lead from the grabbed point. A reflected pair in the band
            // has a single leader, including the diagonal with both axes.
            slots.clear();
            let mut covered = BTreeSet::new();
            for slot in std::iter::once((j, i)).chain(points.iter().copied()) {
                if covered.contains(&slot) {
                    continue;
                }
                slots.push(slot);
                let mut orbit = vec![slot];
                for (_, _, map) in &maps {
                    for index in 0..orbit.len() {
                        let (c, k) = orbit[index];
                        if let Some(peer) = map[c].get(k) {
                            orbit.push((peer.contour, peer.index));
                        }
                    }
                }
                covered.extend(orbit);
            }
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
            Edit::Drag(from, to, tolerance) => {
                let (a, b) = (p(from), p(to));
                match pick.part {
                    Part::Body => {
                        let mut delta = P::new(b.x - a.x, b.y - a.y);
                        for (axis, _, map) in &maps {
                            // A contour that mirrors itself holds the whole shape on the axis.
                            if members
                                .iter()
                                .any(|&c| map[c].get(i).is_some_and(|p| p.contour == c))
                            {
                                if *axis == 0 {
                                    delta.x = 0.;
                                } else {
                                    delta.y = 0.;
                                }
                            }
                        }
                        slots.clear();
                        for &c in &members {
                            for (k, v) in path[c].anchors.iter_mut().enumerate() {
                                v.move_to(P::new(v.position.x + delta.x, v.position.y + delta.y));
                                slots.push((c, k));
                            }
                        }
                    }
                    Part::Anchor if group => {
                        for &(c, k) in &slots {
                            let v = &mut path[c].anchors[k];
                            v.move_to(offset_p(v.position, a, b));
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
                            && matches!(op, Edit::Drag(..))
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
                if pick.part == Part::Body {
                    path[c].anchors.clear();
                } else if pick.part == Part::Anchor {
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

#[derive(Clone, Copy)]
pub(super) enum Edit {
    Convert(Mode),
    Drag(Point, Point, f64),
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
