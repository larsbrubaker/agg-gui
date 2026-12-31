//! Moves outline edges between corners in line off triangles without width, so
//! that they get the fade other edges have.
//!
//! Where corners of a shape are in line, such as the ends of an 'H's bar and
//! the corners of its stem, tess2 makes triangles whose three corners are in
//! that line.  They fill the outline exactly, so a mesh drawn opaque is right,
//! but [`super::aa_texture_mesh`] fades each outline edge towards the inside of
//! the one triangle it is a side of.  On a triangle without width that fade
//! has nowhere to go, and the triangle next to it, none of whose sides is
//! flagged, is opaque right up to the outline: a hard, stepped edge.
//!
//! [`absorb_slivers`] works on the triangles and their edge flags alone.  A
//! mesh without such an edge costs one look at the flagged triangles.
//!
//! A triangle that is thin but has some width is not touched, though its fade
//! is cut short too: the flat side of a half disc with a finely divided arc
//! stays hard where it lies on such triangles.

/// A triangle no higher than this over its longest side, in pixels, is a
/// sliver.  Coordinates are `f32`, whose steps are 0.0001 to 0.0002 pixels at
/// 1000 to 4000, so corners in line before a rotation are off by about that
/// after it; and an outline moved by this much looks the same.
const SLIVER: f64 = 1e-3;

/// The room an outline edge's fade needs inside the shape, in pixels: coverage
/// goes from a half at the edge to all of it half a pixel in.
const FADE: f64 = 0.5;

/// A triangle no higher than this, in pixels, about a step of an `f32` at 2000
/// to 4000, has no side `aa_texture_mesh` can tell for its inside.  The half of
/// the fade that belongs outside an edge may then be drawn on the inside.
const FLAT: f64 = 2e-4;

/// Lost fade is counted in whole steps of this many square pixels, so that
/// sums of it are exact.
const LOSS_STEP: f64 = 1e-4;

/// Rearranges the triangles around slivers that have a side on the outline, so
/// that triangles with some height have that side, where that leaves more of
/// the outline its fade.
///
/// `verts` is flat `x, y`; `flags` runs parallel to `indices` and is 1 where
/// the side starting at that corner is on the outline.  Vertices are neither
/// moved nor added, and the triangles that remain share whole sides as before.
///
/// Only two things are done:
/// - A sliver within [`SLIVER`] of an edge of the shape's own outline is
///   removed, and its other sides are the outline there.  The distance is to
///   the edge as tess2 gave it, however many slivers went before, so nothing
///   farther than that inside the outline is ever taken away.
/// - A sliver and the triangle across its longest side are divided the other
///   way, which covers the same points but for a sliver's height.
///
/// Slivers joined to nothing but slivers are a hairline, which is all there is
/// to see of that shape, and stay as they are.  A whisker as thin on a solid
/// shape stays where only its end, no longer than [`SLIVER`], is on the solid.
/// One in line with an edge of the solid is part of the slivers along that
/// edge, and goes with them.
///
/// False if it stopped at the bound on its steps, with a mesh as sound as
/// before but perhaps an edge left to do.
pub(super) fn absorb_slivers(verts: &[f32], indices: &mut Vec<u32>, flags: &mut Vec<u8>) -> bool {
    let corners = indices.len();
    if !corners.is_multiple_of(3)
        || flags.len() != corners
        || indices.iter().any(|&i| i as usize * 2 + 1 >= verts.len())
    {
        return true;
    }
    let points = Points(verts);
    let mut pending: Vec<usize> = (0..corners / 3)
        .filter(|&t| {
            let at = t * 3;
            let triangle = Triangle {
                corners: [indices[at], indices[at + 1], indices[at + 2]],
                outline: [flags[at] != 0, flags[at + 1] != 0, flags[at + 2] != 0],
            };
            points.is_starved(&triangle)
        })
        .collect();
    if pending.is_empty() {
        return true;
    }
    let Some(mut mesh) = Mesh::new(points, indices, flags) else {
        return true;
    };
    mesh.drop_hairlines(&mut pending);
    let finished = mesh.absorb(pending);

    indices.clear();
    flags.clear();
    for t in (0..corners / 3).filter(|&t| !mesh.removed[t]) {
        let triangle = mesh.triangle(t);
        indices.extend(triangle.corners);
        flags.extend(triangle.outline.map(u8::from));
    }
    finished
}

/// A triangle by its vertices, and which of its sides are on the outline: side
/// `k` runs from corner `k` to the next.
#[derive(Clone, Copy)]
struct Triangle {
    corners: [u32; 3],
    outline: [bool; 3],
}

impl Triangle {
    fn side(&self, k: usize) -> [u32; 2] {
        [self.corners[k], self.corners[(k + 1) % 3]]
    }
}

/// The vertices, and what is measured on them.
#[derive(Clone, Copy)]
struct Points<'a>(&'a [f32]);

impl Points<'_> {
    fn at(&self, vertex: u32) -> [f64; 2] {
        let i = vertex as usize * 2;
        [f64::from(self.0[i]), f64::from(self.0[i + 1])]
    }

    fn length_squared(&self, [a, b]: [u32; 2]) -> f64 {
        let (a, b) = (self.at(a), self.at(b));
        (b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)
    }

    fn doubled_area(&self, triangle: &Triangle) -> f64 {
        let [a, b, c] = triangle.corners.map(|vertex| self.at(vertex));
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    }

    fn longest_side(&self, triangle: &Triangle) -> usize {
        let lengths = [0, 1, 2].map(|k| self.length_squared(triangle.side(k)));
        let longer = |a: usize, b: usize| if lengths[b] > lengths[a] { b } else { a };
        longer(longer(0, 1), 2)
    }

    fn longest(&self, triangle: &Triangle) -> f64 {
        self.length_squared(triangle.side(self.longest_side(triangle)))
    }

    fn is_sliver(&self, triangle: &Triangle) -> bool {
        self.doubled_area(triangle).powi(2) <= SLIVER * SLIVER * self.longest(triangle)
    }

    /// How far inside outline side `k` its fade goes before the triangle ends:
    /// to the third corner if that is the only outline side and the corner is
    /// over it, and to the incentre otherwise, as `aa_texture_mesh` draws it.
    /// None at all in a sliver, but over its short end.
    fn room(&self, triangle: &Triangle, k: usize) -> f64 {
        let doubled_area = self.doubled_area(triangle).abs();
        let [a, b, p] = [0, 1, 2].map(|i| self.at(triangle.corners[(k + i) % 3]));
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let along = (p[0] - a[0]) * dx + (p[1] - a[1]) * dy;
        let is_only = triangle.outline.iter().filter(|&&outline| outline).count() == 1;
        let room = if is_only && (0.0..=dx * dx + dy * dy).contains(&along) {
            doubled_area / dx.hypot(dy)
        } else {
            let around = [0, 1, 2].map(|k| self.length_squared(triangle.side(k)).sqrt());
            doubled_area / around.iter().sum::<f64>()
        };
        if room > SLIVER {
            room
        } else {
            0.0
        }
    }

    /// The fade outline side `k` goes without on the inside: its length times
    /// the room it lacks.
    fn lost_inside(&self, triangle: &Triangle, k: usize) -> f64 {
        let lacking = (FADE - self.room(triangle, k)).max(0.0);
        self.length_squared(triangle.side(k)).sqrt() * lacking
    }

    /// A sliver with an outline side that goes without its fade.
    fn is_starved(&self, triangle: &Triangle) -> bool {
        triangle.outline != [false; 3]
            && self.is_sliver(triangle)
            && (0..3).any(|k| triangle.outline[k] && self.lost_inside(triangle, k) > LOSS_STEP)
    }

    /// The vertex is within a sliver's height of the segment.
    fn is_beside(&self, vertex: u32, segment: [u32; 2]) -> bool {
        let ([a, b], p) = (segment.map(|end| self.at(end)), self.at(vertex));
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let length_squared = dx * dx + dy * dy;
        let along = if length_squared > 0.0 {
            (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length_squared).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (x, y) = (p[0] - a[0] - along * dx, p[1] - a[1] - along * dy);
        x * x + y * y <= SLIVER * SLIVER
    }
}

/// What is on the other side of a triangle's side.
#[derive(Clone, Copy, PartialEq)]
enum Across {
    /// The neighbour's side at this corner, which runs the other way.
    Side(usize),
    /// Nothing: the side is on the outline, on or within a sliver's height of
    /// this edge of the outline tess2 gave.
    Outline([u32; 2]),
}

struct Mesh<'a> {
    points: Points<'a>,
    /// Side `i` runs from corner `i` to the next corner of triangle `i / 3`.
    corners: Vec<u32>,
    across: Vec<Across>,
    removed: Vec<bool>,
    /// 1 if the triangles run counter-clockwise, -1 if clockwise.
    turn: f64,
}

fn next(side: usize) -> usize {
    side / 3 * 3 + (side + 1) % 3
}

fn prev(side: usize) -> usize {
    side / 3 * 3 + (side + 2) % 3
}

impl<'a> Mesh<'a> {
    /// `None` if a side inside the shape has no one neighbour, which makes it
    /// no mesh to rearrange.
    fn new(points: Points<'a>, indices: &[u32], flags: &[u8]) -> Option<Self> {
        let end = |side: usize| indices[next(side)];
        let mut across: Vec<Across> = (0..indices.len())
            .map(|side| Across::Outline([indices[side], end(side)]))
            .collect();
        let mut inner: Vec<(u32, u32, usize)> = (0..indices.len())
            .filter(|&side| flags[side] == 0)
            .map(|side| {
                let (a, b) = (indices[side], end(side));
                (a.min(b), a.max(b), side)
            })
            .collect();
        inner.sort_unstable();
        let mut pairs = inner.chunks_exact(2);
        for pair in &mut pairs {
            let ((a, b, one), (c, d, other)) = (pair[0], pair[1]);
            if (a, b) != (c, d) || indices[one] == indices[other] {
                return None;
            }
            across[one] = Across::Side(other);
            across[other] = Across::Side(one);
        }
        if !pairs.remainder().is_empty() {
            return None;
        }
        let mut mesh = Self {
            points,
            corners: indices.to_vec(),
            across,
            removed: vec![false; indices.len() / 3],
            turn: 1.0,
        };
        let area: f64 = (0..indices.len() / 3)
            .map(|t| points.doubled_area(&mesh.triangle(t)))
            .sum();
        mesh.turn = area.signum();
        Some(mesh)
    }

    fn triangle(&self, t: usize) -> Triangle {
        let sides = [t * 3, t * 3 + 1, t * 3 + 2];
        Triangle {
            corners: sides.map(|side| self.corners[side]),
            outline: sides.map(|side| matches!(self.across[side], Across::Outline(_))),
        }
    }

    /// Keeps the slivers from which a triangle with some height can be reached
    /// through others.
    fn drop_hairlines(&self, slivers: &mut Vec<usize>) {
        const UNSEEN: usize = usize::MAX;
        let mut group_of = vec![UNSEEN; self.removed.len()];
        let mut is_solid = Vec::new();
        let mut open = Vec::new();
        for &start in slivers.iter() {
            if group_of[start] != UNSEEN {
                continue;
            }
            let group = is_solid.len();
            is_solid.push(false);
            group_of[start] = group;
            open.push(start);
            while let Some(t) = open.pop() {
                for across in &self.across[t * 3..t * 3 + 3] {
                    let Across::Side(side) = *across else {
                        continue;
                    };
                    let neighbour = side / 3;
                    if !self.points.is_sliver(&self.triangle(neighbour)) {
                        is_solid[group] = true;
                    } else if group_of[neighbour] == UNSEEN {
                        group_of[neighbour] = group;
                        open.push(neighbour);
                    }
                }
            }
        }
        slivers.retain(|&t| is_solid[group_of[t]]);
    }

    /// Works through the slivers, and those that turn up on the way.
    ///
    /// It ends by itself: a removal leaves a triangle less, and between two of
    /// those each division is better than the one before it by
    /// [`Self::divides_better`].  The bound on the steps only guards against
    /// a mesh that takes unreasonably many.
    fn absorb(&mut self, slivers: Vec<usize>) -> bool {
        let mut steps = self.corners.len() * 4;
        // Slivers nothing could be done about when they were looked at.  On very
        // finely divided arcs a later change further off would free a few more.
        let mut stuck = vec![false; self.removed.len()];
        // A triangle here is worked on while it has a side to give away, or
        // regardless where it stands in the way of the one under it.
        let mut pending: Vec<(usize, bool)> = slivers.into_iter().map(|t| (t, false)).collect();
        while let Some((t, in_the_way)) = pending.pop() {
            let triangle = self.triangle(t);
            if self.removed[t] || stuck[t] || !(in_the_way || self.points.is_starved(&triangle)) {
                continue;
            }
            if steps == 0 {
                return false;
            }
            steps -= 1;
            if let Some(edge) = self.outline_beside(&triangle, t) {
                self.removed[t] = true;
                for side in t * 3..t * 3 + 3 {
                    if let Across::Side(other) = self.across[side] {
                        self.across[other] = Across::Outline(edge);
                        stuck[other / 3] = false;
                        pending.push((other / 3, false));
                    }
                }
                continue;
            }
            let k = self.points.longest_side(&triangle);
            let Across::Side(across) = self.across[t * 3 + k] else {
                stuck[t] = true;
                continue;
            };
            let neighbour = across / 3;
            let other = self.triangle(neighbour);
            let longer = self.points.longest(&other) > self.points.longest(&triangle);
            if longer && !stuck[neighbour] && self.points.is_sliver(&other) {
                // A longer sliver on the same line goes first: dividing it
                // here would only make another of that length.
                pending.push((t, in_the_way));
                pending.push((neighbour, true));
            } else if self.divide_other_way(t * 3 + k, across) {
                stuck[neighbour] = false;
                pending.push((t, false));
                pending.push((neighbour, false));
            } else {
                stuck[t] = true;
            }
        }
        true
    }

    /// The edge of the outline a sliver can be removed for: it is all beside
    /// that edge, and another side, longer than an end, takes the edge's place.
    fn outline_beside(&self, triangle: &Triangle, t: usize) -> Option<[u32; 2]> {
        let is_long = |k: &usize| self.points.length_squared(triangle.side(*k)) > SLIVER * SLIVER;
        if !(0..3).any(|k| !triangle.outline[k] && is_long(&k)) {
            return None;
        }
        (0..3).filter(is_long).find_map(|k| {
            let Across::Outline(edge) = self.across[t * 3 + k] else {
                return None;
            };
            let third = triangle.corners[(k + 2) % 3];
            let is_beside = self.points.is_beside(third, triangle.side(k))
                && self.points.is_beside(third, edge);
            is_beside.then_some(edge)
        })
    }

    /// The fade the triangle's outline sides go without, in [`LOSS_STEP`]s.
    fn lost_fade(&self, triangle: &Triangle) -> u64 {
        // From the same corner each time, so that a triangle always comes to
        // the same number.
        let first = (0..3).min_by_key(|&k| triangle.corners[k]).unwrap_or(0);
        let mut triangle = *triangle;
        triangle.corners.rotate_left(first);
        triangle.outline.rotate_left(first);
        let points = self.points;
        let height = points.doubled_area(&triangle) * self.turn / points.longest(&triangle).sqrt();
        (0..3)
            .filter(|&k| triangle.outline[k])
            .map(|k| match points.lost_inside(&triangle, k) {
                lost if lost > 0.0 && height <= FLAT => {
                    points.length_squared(triangle.side(k)).sqrt() * 2.0 * FADE
                }
                lost => lost,
            })
            .map(|lost| (lost / LOSS_STEP).round() as u64)
            .fold(0, u64::saturating_add)
    }

    /// Divides a sliver a, b, c, whose longest side a-b is `long`, and its
    /// neighbour b, a, d across it into c, a, d and b, c, d instead, if that is
    /// better.  `across` is the neighbour's side b-a.
    fn divide_other_way(&mut self, long: usize, across: usize) -> bool {
        let (bc, ca) = (next(long), prev(long));
        let (ad, db) = (next(across), prev(across));
        let [a, b, c, d] = [long, bc, ca, db].map(|corner| self.corners[corner]);
        let (one, two) = (long / 3 * 3, across / 3 * 3);
        let on_outline = |side: usize| matches!(self.across[side], Across::Outline(_));
        let before = [self.triangle(one / 3), self.triangle(two / 3)];
        let after = [
            Triangle {
                corners: [c, a, d],
                outline: [on_outline(ca), on_outline(ad), false],
            },
            Triangle {
                corners: [b, c, d],
                outline: [on_outline(bc), false, on_outline(db)],
            },
        ];
        if c == d || !self.divides_better(before, after, [a, b], [c, d]) {
            return false;
        }
        // Where each of the four outer sides goes, for one that is across from
        // another of them.
        let places = [(ca, one), (ad, one + 1), (bc, two), (db, two + 2)];
        let outer = places.map(|(from, _)| self.across[from]);
        self.corners[one..one + 3].copy_from_slice(&after[0].corners);
        self.corners[two..two + 3].copy_from_slice(&after[1].corners);
        for ((_, place), across) in places.into_iter().zip(outer) {
            self.across[place] = match across {
                Across::Side(side) => {
                    let moved = places.iter().find(|(from, _)| *from == side);
                    let side = moved.map_or(side, |&(_, to)| to);
                    self.across[side] = Across::Side(place);
                    Across::Side(side)
                }
                outline => outline,
            };
        }
        self.across[one + 2] = Across::Side(two + 1);
        self.across[two + 1] = Across::Side(one + 2);
        true
    }

    /// The division `after` leaves the outline more of its fade, or as much and
    /// fewer slivers, or as much and as many with a shorter side between the
    /// two.  Neither triangle is turned over.
    fn divides_better(
        &self,
        before: [Triangle; 2],
        after: [Triangle; 2],
        old_side: [u32; 2],
        new_side: [u32; 2],
    ) -> bool {
        let points = self.points;
        let faults = |pair: &[Triangle; 2]| {
            let [one, two] = pair.each_ref().map(|t| self.lost_fade(t));
            let slivers = pair.iter().filter(|t| points.is_sliver(t)).count();
            (one.saturating_add(two), slivers)
        };
        let turned_over =
            |t: &Triangle| points.doubled_area(t) * self.turn < 0.0 && !points.is_sliver(t);
        let shorter = points.length_squared(new_side) < points.length_squared(old_side);
        let (was, is) = (faults(&before), faults(&after));
        (is < was || (is == was && shorter)) && !after.iter().any(turned_over)
    }
}
