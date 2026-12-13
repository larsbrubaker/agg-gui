//! A merge and a split operate on canonical slots, including the closing edge.
//! Never join different contours, non-neighbours, or the ends of an open walk.
use super::*;

impl Anchor {
    pub fn move_to(&mut self, target: Point) {
        for h in [&mut self.incoming_handle, &mut self.outgoing_handle]
            .into_iter()
            .flatten()
        {
            h.x += target.x - self.position.x;
            h.y += target.y - self.position.y;
        }
        self.position = target;
    }
    pub fn reflection(&self, reversed: bool) -> Self {
        self.mirror(reversed)
    }
}

impl Contour {
    pub fn merge(&mut self, i: usize, j: usize, y: f64) -> bool {
        let n = self.anchors.len();
        if i >= n || j >= n || i == j || n <= if self.is_closed { 3 } else { 2 } {
            return false;
        }
        let next = i + 1 == j || (self.is_closed && i + 1 == n && j == 0);
        let prev = j + 1 == i || (self.is_closed && j + 1 == n && i == 0);
        if !next && !prev {
            return false;
        }
        let a = &mut self.anchors[i];
        a.move_to(Point::new(0., y));
        if next {
            a.outgoing_handle = a.incoming_handle.map(Point::reflected);
        } else {
            a.incoming_handle = a.outgoing_handle.map(Point::reflected);
        }
        self.anchors.remove(j);
        true
    }

    pub fn split(&mut self, i: usize, to: Point, eps: f64) -> bool {
        let n = self.anchors.len();
        if i >= n || n < 2 || (!self.is_closed && (i == 0 || i + 1 == n)) || to.x.abs() <= eps {
            return false;
        }
        let a = &self.anchors[i];
        if a.position.x.abs() > eps
            || self.anchors.iter().enumerate().any(|(k, b)| {
                k != i && b.position.x.abs() <= eps && (b.position.y - a.position.y).abs() <= eps
            })
        {
            return false;
        }
        let prev = self.anchors[(i + n - 1) % n].position;
        let next = self.anchors[(i + 1) % n].position;
        let outgoing = a
            .outgoing_handle
            .or_else(|| a.incoming_handle.map(Point::reflected));
        let incoming = outgoing.map(Point::reflected);
        let mut dx = next.x - prev.x;
        if dx.abs() <= eps {
            dx = outgoing.unwrap_or(next).x - incoming.unwrap_or(prev).x;
        }
        if dx.abs() <= eps {
            return false;
        }
        let mut leaving = Anchor::new(Point::new(0., a.position.y), a.anchor_index);
        leaving.outgoing_handle = outgoing;
        leaving.move_to(Point::new(to.x.abs().copysign(dx), to.y));
        self.anchors[i] = leaving.mirror(true);
        self.anchors.insert(i + 1, leaving);
        true
    }
}
