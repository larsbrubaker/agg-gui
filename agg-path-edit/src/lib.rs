//! Geometry-only mirror operations. Hosts put the chosen axis at x = 0.
//! Pair by contour topology before changing any positions. Never re-run
//! nearest-point searches halfway through a drag.
mod cut;
mod seam;
use cut::rebuild;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}
impl Point {
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
    pub fn reflected(self) -> Self {
        Self::new(-self.x, self.y)
    }
    pub fn distance(self, b: Self) -> f64 {
        (self.x - b.x).hypot(self.y - b.y)
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Anchor {
    pub position: Point,
    pub incoming_handle: Option<Point>,
    pub outgoing_handle: Option<Point>,
    /// Host index for carrying point metadata. New intersections use -1.
    pub anchor_index: i64,
}
impl Anchor {
    pub fn new(position: Point, anchor_index: i64) -> Self {
        Self {
            position,
            anchor_index,
            incoming_handle: None,
            outgoing_handle: None,
        }
    }
    fn mirror(&self, rev: bool) -> Self {
        let mut a = self.clone();
        a.position = a.position.reflected();
        a.incoming_handle = a.incoming_handle.map(Point::reflected);
        a.outgoing_handle = a.outgoing_handle.map(Point::reflected);
        if rev {
            std::mem::swap(&mut a.incoming_handle, &mut a.outgoing_handle);
        }
        a
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Contour {
    pub anchors: Vec<Anchor>,
    pub is_closed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Partner {
    pub contour: usize,
    pub index: usize,
    pub reversed: bool,
}
pub type Pairing = Vec<Vec<Partner>>;

fn order(n: usize, start: usize, reversed: bool, i: usize) -> usize {
    if reversed {
        (start + n - i) % n
    } else {
        (start + i) % n
    }
}

/// Compare the whole walk, allowing a rotated start only for a closed path.
/// Opposite winding swaps incoming and outgoing controls.
fn alignment(a: &Contour, b: &Contour, eps: f64) -> Option<(usize, bool)> {
    let n = a.anchors.len();
    if a.is_closed != b.is_closed || n != b.anchors.len() || n == 0 {
        return None;
    }
    let mut best = None;
    let mut error = f64::INFINITY;
    for reversed in [true, false] {
        for start in 0..n {
            if !a.is_closed && start != if reversed { n - 1 } else { 0 } {
                continue;
            }
            if std::ptr::eq(a, b) && !reversed && (start * 2) % n != 0 {
                continue;
            }
            let mut score = 0.;
            for (i, p) in a.anchors.iter().enumerate() {
                let q = &b.anchors[order(n, start, reversed, i)];
                let r = p.mirror(reversed);
                let dist = r
                    .position
                    .distance(q.position)
                    .max(
                        r.incoming_handle
                            .unwrap_or(r.position)
                            .distance(q.incoming_handle.unwrap_or(q.position)),
                    )
                    .max(
                        r.outgoing_handle
                            .unwrap_or(r.position)
                            .distance(q.outgoing_handle.unwrap_or(q.position)),
                    );
                if dist > eps {
                    score = f64::INFINITY;
                    break;
                }
                score += dist;
                if score >= error {
                    break;
                }
            }
            if score < error {
                error = score;
                best = Some((start, reversed));
            }
            if error == 0. {
                return best;
            }
        }
    }
    best
}

/// Each contour is consumed at most once. Prefer a self-symmetric walk to
/// linking two coincident shapes. An empty row indicates no complete match.
pub fn pairs(path: &[Contour], eps: f64) -> Pairing {
    let mut out = vec![Vec::new(); path.len()];
    for (i, a) in path.iter().enumerate() {
        if !out[i].is_empty() {
            continue;
        }
        for (j, b) in path.iter().enumerate().skip(i) {
            if !out[j].is_empty() {
                continue;
            }
            let Some((start, reversed)) = alignment(a, b, eps) else {
                continue;
            };
            let n = a.anchors.len();
            out[i] = (0..n)
                .map(|k| Partner {
                    contour: j,
                    index: order(n, start, reversed, k),
                    reversed,
                })
                .collect();
            if i != j {
                let inverse = if reversed { start } else { (n - start) % n };
                out[j] = (0..n)
                    .map(|k| Partner {
                        contour: i,
                        index: order(n, inverse, reversed, k),
                        reversed,
                    })
                    .collect();
            }
            break;
        }
    }
    out
}

// Two detached rings can describe the same boundary with a different
// number of vertices. Compare reduced walks only for unmatched contours.
// Keep the original segmentation on the chosen side when rebuilding.
fn corners(c: &Contour, eps: f64) -> Contour {
    let mut out = c.clone();
    let n = c.anchors.len();
    let mut index = 0;
    out.anchors.retain(|b| {
        let i = index;
        index += 1;
        if n < 3 || (!c.is_closed && (i == 0 || i + 1 == n)) {
            return true;
        }
        let a = &c.anchors[(i + n - 1) % n];
        let d = &c.anchors[(i + 1) % n];
        if a.outgoing_handle.is_some()
            || b.incoming_handle.is_some()
            || b.outgoing_handle.is_some()
            || d.incoming_handle.is_some()
        {
            return true;
        }
        let span = a.position.distance(d.position);
        if span < eps {
            return true;
        }
        let dx = d.position.x - a.position.x;
        let dy = d.position.y - a.position.y;
        let x = b.position.x - a.position.x;
        let y = b.position.y - a.position.y;
        let t = (x * dx + y * dy) / (span * span);
        !(0.0..=1.0).contains(&t) || (x * dy - y * dx).abs() > eps * span
    });
    out
}

fn replaced_islands(path: &[Contour], map: &Pairing, kept: f64, eps: f64) -> Vec<bool> {
    let mut replaced = vec![false; path.len()];
    let unmatched: Vec<_> = path
        .iter()
        .enumerate()
        .filter(|(i, _)| map[*i].is_empty())
        .map(|(i, c)| (i, corners(c, eps)))
        .collect();
    for (_, a) in &unmatched {
        if !a.anchors.iter().all(|v| v.position.x * kept > eps) {
            continue;
        }
        for (j, b) in &unmatched {
            if !replaced[*j] && alignment(a, b, eps).is_some() {
                replaced[*j] = true;
                break;
            }
        }
    }
    replaced
}

/// Snap complete walks in place. Rebuild only the unmatched contours.
/// Returns true if the host must remap vertex indices.
pub fn symmetrize(path: &mut Vec<Contour>, kept: f64, eps: f64) -> bool {
    let map = pairs(path, eps);
    let replaced = replaced_islands(path, &map, kept, eps);
    let mut rebuilt = false;
    let mut result = Vec::new();
    for (i, c) in path.iter().enumerate() {
        if map[i].is_empty() {
            rebuilt = true;
            if !replaced[i] {
                result.extend(rebuild(c, kept, eps));
            }
            continue;
        }
        let mut snapped = c.clone();
        for (k, a) in snapped.anchors.iter_mut().enumerate() {
            let p = map[i][k];
            let other = &path[p.contour].anchors[p.index];
            let r = other.mirror(p.reversed);
            let same = i == p.contour && k == p.index;
            if same {
                a.position.x = 0.;
                if p.reversed {
                    if a.outgoing_handle.unwrap_or(a.position).x * kept
                        >= a.incoming_handle.unwrap_or(a.position).x * kept
                    {
                        a.incoming_handle = r.incoming_handle;
                    } else {
                        a.outgoing_handle = r.outgoing_handle;
                    }
                } else {
                    for h in [&mut a.incoming_handle, &mut a.outgoing_handle]
                        .into_iter()
                        .flatten()
                    {
                        h.x = 0.;
                    }
                }
            } else {
                let delta = (a.position.x - other.position.x) * kept;
                if delta < 0. || (delta == 0. && (i, k) > (p.contour, p.index)) {
                    a.position = r.position;
                    a.incoming_handle = r.incoming_handle;
                    a.outgoing_handle = r.outgoing_handle;
                }
            }
        }
        result.push(snapped);
    }
    *path = result;
    rebuilt
}
