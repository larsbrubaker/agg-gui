//! What leads a drag of several points while a mirror guide is on: the points that move as the
//! mouse does. The rest of the selection, and every image that is not selected, follow as their
//! reflections (`document.rs`), so the drawing stays symmetric whatever is chosen here. The choice
//! is which way each thing goes, and whether it keeps its form.
//!
//! A contour that is selected whole moves as one, so its sides never bend because it reaches
//! across the guide:
//!
//! - What the mouse has hold of leads. Of any other contours that mirror each other, the one
//!   lying mostly on the side of the guide the mouse is on does.
//! - One that is its own mirror image can only slide along the guide. When a point is held and
//!   the shape it belongs to is its own image too, every such contour selected whole moves its
//!   halves apart or together instead. That shape is the held point's outline as
//!   [`shapes`](super::shapes) groups the path when the outline is selected whole, which for a
//!   point in a hole can be another contour's outline, and otherwise the held contour itself.
//! - A hole goes with its outline, when that is selected whole too.
//!
//! Where a contour is selected only in part, each point goes by the side it is on itself, except
//! the held point and both ends of a held edge, which go with the mouse.
use super::document::Slot;
use agg_path_edit::{Contour as Walk, Pairing, Point as P};
use std::collections::BTreeSet;

/// Positions closer together than this are the same.
pub(super) const EPS: f64 = 1e-8;

/// A mirror guide that is on: its axis, 0 for Left/Right, where it is, and the image of each point.
pub(super) type Guide = (usize, f64, Pairing);

/// What the mouse has hold of.
pub(super) struct Hold {
    pub slot: Slot,
    /// Where an edge or a fill was pressed, or `None` for a point.
    pub pressed: Option<P>,
    /// The point or the two ends of the edge held, which lead whatever else is selected. Of two
    /// ends that are each other's images, the one on the pressed side does.
    pub ends: Vec<Slot>,
}

/// A point that moves as the mouse does.
pub(super) struct Leader {
    pub slot: Slot,
    /// Whether it keeps its x, and its y: it then only slides along that guide.
    pub keeps: [bool; 2],
}

/// Which side of a mirror guide `at` is on, -1 or 1, or 0 on the guide itself.
fn side(at: P, axis: usize, center: f64) -> f64 {
    let x = if axis == 0 { at.x } else { at.y } - center;
    if x.abs() < EPS {
        0.
    } else {
        x.signum()
    }
}

/// The leaders of a drag. `shapes` groups the contours as [`shapes`](super::shapes) does, and may
/// be empty when none has a hole.
pub(super) fn of_drag(
    path: &[Walk],
    guides: &[Guide],
    points: &BTreeSet<Slot>,
    hold: &Hold,
    shapes: &[Vec<usize>],
) -> Vec<Leader> {
    let mut choice = Choice::new(path, guides, points, hold);
    choice.whole_contours(hold, shapes);
    for &end in &hold.ends {
        let images = choice.images(end);
        let paired = hold.ends.iter().any(|o| *o != end && images.contains(o));
        choice.single_point(end, !paired);
    }
    for &slot in points {
        choice.single_point(slot, false);
    }
    choice.leaders
}

/// One point of every set of points that mirror each other, for an edit that does the same to each.
pub(super) fn one_of_each(
    path: &[Walk],
    guides: &[Guide],
    points: &BTreeSet<Slot>,
    first: Slot,
) -> Vec<Slot> {
    let hold = Hold {
        slot: first,
        pressed: None,
        ends: vec![],
    };
    let mut choice = Choice::new(path, guides, points, &hold);
    choice.single_point(first, true);
    for &slot in points {
        choice.single_point(slot, false);
    }
    choice.leaders.into_iter().map(|l| l.slot).collect()
}

struct Choice<'a> {
    path: &'a [Walk],
    guides: &'a [Guide],
    points: &'a BTreeSet<Slot>,
    /// For each guide the side the mouse is on, -1 or 1.
    leading: Vec<f64>,
    leaders: Vec<Leader>,
    /// The leaders and everything that follows them.
    covered: BTreeSet<Slot>,
}

impl<'a> Choice<'a> {
    fn new(path: &'a [Walk], guides: &'a [Guide], points: &'a BTreeSet<Slot>, hold: &Hold) -> Self {
        let (contour, index) = hold.slot;
        // the half of an edge or a fill that is pressed is the one that has to follow the mouse,
        // whichever point stands for it
        let at = hold
            .pressed
            .unwrap_or(path[contour].anchors[index].position);
        let leading = guides.iter().map(|&(axis, center, _)| {
            // on the guide itself, the right or the upper side
            if side(at, axis, center) < 0. {
                -1.
            } else {
                1.
            }
        });
        Self {
            path,
            guides,
            points,
            leading: leading.collect(),
            leaders: vec![],
            covered: BTreeSet::new(),
        }
    }

    /// Whether `at` is across each guide from the mouse, Top/Bottom first: that is the order in
    /// which to prefer one place over another.
    fn across(&self, at: P) -> [bool; 2] {
        let mut across = [false; 2];
        for ((axis, center, _), leading) in self.guides.iter().zip(&self.leading) {
            across[1 - axis] = side(at, *axis, *center) == -leading;
        }
        across
    }

    /// `slot`, and its images across the guides and across both.
    fn images(&self, slot: Slot) -> Vec<Slot> {
        images(self.guides, slot)
    }

    fn contour_images(&self, contour: usize) -> Vec<usize> {
        let images = self.images((contour, 0)).into_iter();
        images.map(|(contour, _)| contour).collect()
    }

    /// For x and for y, whether the contour is its own image across that guide.
    fn own_image(&self, contour: usize) -> [bool; 2] {
        let mut own = [false; 2];
        for (axis, _, map) in self.guides {
            own[*axis] = map[contour].first().is_some_and(|q| q.contour == contour);
        }
        own
    }

    fn middle(&self, contour: usize) -> P {
        let (mut lo, mut hi) = (
            P::new(f64::INFINITY, f64::INFINITY),
            P::new(f64::NEG_INFINITY, f64::NEG_INFINITY),
        );
        for a in &self.path[contour].anchors {
            lo = P::new(lo.x.min(a.position.x), lo.y.min(a.position.y));
            hi = P::new(hi.x.max(a.position.x), hi.y.max(a.position.y));
        }
        P::new((lo.x + hi.x) / 2., (lo.y + hi.y) / 2.)
    }

    fn whole_contours(&mut self, hold: &Hold, shapes: &[Vec<usize>]) {
        let n = self.path.len();
        let mut counts = vec![0; n];
        for &(c, _) in self.points {
            counts[c] += 1;
        }
        let whole: Vec<bool> = (0..n)
            .map(|c| counts[c] > 0 && counts[c] == self.path[c].anchors.len())
            .collect();
        let mut outline: Vec<usize> = (0..n).collect();
        for shape in shapes {
            for &c in shape {
                outline[c] = shape[0];
            }
        }
        let held = hold.slot.0;
        let held_outline = outline[held];
        // a shape held by a point moves its halves apart or together, where it would not move at
        // all if it only could slide
        let opens = match hold.pressed {
            Some(_) => [false; 2],
            None if whole[held_outline] => self.own_image(held_outline),
            None => self.own_image(held),
        };

        // Outlines first: for each that leads, what it keeps.
        let mut leads: Vec<Option<[bool; 2]>> = vec![None; n];
        let mut done = vec![false; n];
        for c in std::iter::once(held_outline).chain(0..n) {
            if done[c] || !whole[c] || outline[c] != c {
                continue;
            }
            // The held one need not be selected whole: its image is, so all of it moves anyway.
            // Between two that lie on the guide the same way the first drawn leads.
            let leader = self.leader_of(c, |m| {
                let aside = self.across(self.middle(m));
                (whole[m] || m == held_outline).then_some((m != held_outline, aside, m))
            });
            let own = self.own_image(leader);
            let keeps = [own[0] && !opens[0], own[1] && !opens[1]];
            leads[leader] = Some(keeps);
            self.contour(leader, keeps, opens, &mut done);
        }
        for c in std::iter::once(held).chain(0..n) {
            if done[c] || !whole[c] {
                continue;
            }
            // the image of a hole that is in a leading outline goes with that, selected or not
            let leader = self.leader_of(c, |m| {
                let aside = self.across(self.middle(m));
                Some((leads[outline[m]].is_none(), m != held, !whole[m], aside, m))
            });
            let own = self.own_image(leader);
            let with = leads[outline[leader]].unwrap_or_default();
            let keeps = [0, 1].map(|i| with[i] || own[i] && !opens[i]);
            self.contour(leader, keeps, opens, &mut done);
        }
    }

    /// Of `contour` and its images, the one that ranks first. It has `contour` among its images in
    /// turn, so that that does follow.
    fn leader_of<K: Ord>(&self, contour: usize, rank: impl Fn(usize) -> Option<K>) -> usize {
        let images = self.contour_images(contour).into_iter();
        images
            .filter(|&m| self.contour_images(m).contains(&contour))
            .filter_map(|m| Some((rank(m)?, m)))
            .min()
            .map_or(contour, |(_, m)| m)
    }

    /// `contour` leads with all its points or, where it `opens` across a guide it is on, with the
    /// half on the mouse's side.
    fn contour(&mut self, contour: usize, keeps: [bool; 2], opens: [bool; 2], done: &mut [bool]) {
        let own = self.own_image(contour);
        for (index, anchor) in self.path[contour].anchors.iter().enumerate() {
            let [across_y, across_x] = self.across(anchor.position);
            if own[0] && opens[0] && across_x || own[1] && opens[1] && across_y {
                continue;
            }
            let mut keeps = keeps;
            for &(axis, center, _) in self.guides {
                keeps[axis] |= own[axis] && side(anchor.position, axis, center) == 0.;
            }
            self.leaders.push(Leader {
                slot: (contour, index),
                keeps,
            });
        }
        for c in self.contour_images(contour) {
            done[c] = true;
            self.covered
                .extend((0..self.path[c].anchors.len()).map(|k| (c, k)));
        }
    }

    /// A point that is not in a contour selected whole: the selected one on the mouse's side leads
    /// its images, unless it `leads` itself. One on a guide only slides along it, even where
    /// shapes meet there and its image is another shape's point.
    fn single_point(&mut self, slot: Slot, leads: bool) {
        if self.covered.contains(&slot) {
            return;
        }
        let at = |(c, k): Slot| self.path[c].anchors[k].position;
        let leader = if leads {
            slot
        } else {
            self.images(slot)
                .into_iter()
                // one that has this point among its images in turn, so that it does follow
                .filter(|&m| self.points.contains(&m) && self.images(m).contains(&slot))
                .min_by_key(|&m| (self.across(at(m)), m))
                .unwrap_or(slot)
        };
        let mut keeps = [false; 2];
        for &(axis, center, _) in self.guides {
            keeps[axis] = side(at(leader), axis, center) == 0.;
        }
        self.covered.extend(self.images(leader));
        self.leaders.push(Leader {
            slot: leader,
            keeps,
        });
    }
}

/// `slot`, and its images across the guides and across both.
pub(super) fn images(guides: &[Guide], slot: Slot) -> Vec<Slot> {
    let mut images = vec![slot];
    for (_, _, map) in guides {
        for i in 0..images.len() {
            let (c, k) = images[i];
            if let Some(image) = map[c].get(k) {
                images.push((image.contour, image.index));
            }
        }
    }
    images
}
