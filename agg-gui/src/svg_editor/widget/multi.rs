//! An empty-canvas drag previews the selected canonical anchors. The
//! snapshot lets a shrinking band and Escape restore the previous set.
use super::*;
use selection::Part;

pub(super) struct Band {
    from: Point,
    to: Point,
    extend: bool,
    before: BTreeSet<Slot>,
    focus: Option<Pick>,
}

impl Band {
    pub(super) fn paint(&self, ctx: &mut dyn DrawCtx, accent: Color) {
        if distance(self.from, self.to) < 3. {
            return;
        }
        let x = self.from.x.min(self.to.x);
        let y = self.from.y.min(self.to.y);
        let w = (self.from.x - self.to.x).abs();
        let h = (self.from.y - self.to.y).abs();
        ctx.set_fill_color(Color { a: 0.13, ..accent });
        ctx.begin_path();
        ctx.rect(x, y, w, h);
        ctx.fill();
        ctx.set_stroke_color(accent);
        ctx.set_line_width(1.);
        ctx.begin_path();
        ctx.rect(x, y, w, h);
        ctx.stroke();
    }
}

impl State {
    pub(super) fn select(&mut self, pick: Option<Pick>) {
        self.pick = pick;
        self.points.clear();
        if let Some(p) = pick.filter(|p| p.part == Part::Anchor) {
            self.points.insert((p.contour, p.index));
        }
    }

    fn focus_last(&mut self) {
        self.pick = self.points.last().map(|&(contour, index)| Pick {
            contour,
            index,
            part: Part::Anchor,
        });
    }

    pub(super) fn point_mode(&self) -> Option<Mode> {
        if self.points.len() > 1 {
            self.doc.common_mode(&self.points)
        } else {
            self.pick.and_then(|p| self.doc.mode(p))
        }
    }

    pub(super) fn select_all(&mut self) {
        self.points.clear();
        for (j, c) in self.doc.path.contours.iter().enumerate() {
            self.points.extend((0..c.anchor_count()).map(|i| (j, i)));
        }
        self.focus_last();
    }

    pub(super) fn press(&mut self, pos: Point, button: MouseButton, command: bool, shift: bool) {
        if button != MouseButton::Left {
            self.pan = Some(pos);
            return;
        }
        let picked = hit(&self.screen(), pos, self.pick);
        if let Some(p) = picked.filter(|p| p.part == Part::Anchor) {
            let key = (p.contour, p.index);
            if command || shift {
                if self.points.remove(&key) {
                    self.focus_last();
                } else {
                    self.points.insert(key);
                    self.pick = Some(p);
                }
                return;
            }
            if !self.points.contains(&key) {
                self.select(Some(p));
            } else {
                self.pick = Some(p);
            }
        } else if command {
            self.pan = Some(pos);
            return;
        } else if picked.is_none() {
            self.band = Some(Band {
                from: pos,
                to: pos,
                extend: shift,
                before: self.points.clone(),
                focus: self.pick,
            });
            if !shift {
                self.select(None);
            }
            return;
        } else {
            self.select(picked);
        }
        self.drag = Some((self.local(pos), self.doc.clone()));
    }

    pub(super) fn update_band(&mut self, pos: Point) {
        let Some(band) = self.band.as_mut() else {
            return;
        };
        band.to = pos;
        let from = band.from;
        self.points.clear();
        if band.extend {
            self.points.clone_from(&band.before);
        }
        if distance(from, pos) >= 3. {
            let x = from.x.min(pos.x)..=from.x.max(pos.x);
            let y = from.y.min(pos.y)..=from.y.max(pos.y);
            for (j, c) in self.screen().iter().enumerate() {
                for i in 0..c.anchor_count() {
                    let v = c.anchor(i);
                    if x.contains(&v.x) && y.contains(&v.y) {
                        self.points.insert((j, i));
                    }
                }
            }
        }
        self.focus_last();
    }

    pub(super) fn cancel_gesture(&mut self) {
        self.pan = None;
        if let Some(b) = self.band.take() {
            self.points = b.before;
            self.pick = b.focus;
        }
        if let Some((_, base)) = self.drag.take() {
            self.doc = base;
        }
        crate::animation::request_draw();
    }
}
