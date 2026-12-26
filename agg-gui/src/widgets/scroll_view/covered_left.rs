//! Content that keeps something in place over the left of a [`ScrollView`],
//! while the rest scrolls sideways under it: a
//! [`Table`](crate::widgets::Table)'s frozen columns.
//!
//! What scrolls is seen only right of that, so the fades that hint at more on
//! the sides keep to it, and a press on the sideways bar's track goes a page
//! of it. The bar itself needs nothing: the offset and its range are those of
//! the whole content.

use std::cell::Cell;
use std::rc::Rc;

use super::ScrollView;
use crate::geometry::Point;

impl ScrollView {
    /// Take the width of the view that is covered from `width`, read when it
    /// is needed; 0 for none.
    pub(crate) fn with_covered_left_cell(mut self, width: Rc<Cell<f64>>) -> Self {
        self.covered_left = Some(width);
        self
    }

    fn covered_left(&self) -> f64 {
        self.covered_left.as_ref().map_or(0.0, |w| w.get())
    }

    /// Left end and length of the left and the right fade, for a fade of
    /// `size`.
    pub(super) fn side_fades(&self, size: f64) -> [(f64, f64); 2] {
        let (vw, _) = self.viewport();
        let left = self.covered_left();
        let size = if left > 0.0 {
            size.min((vw - left).max(0.0))
        } else {
            size
        };
        [(left, size), (vw - size, size)]
    }

    /// A press at `pos` on the sideways bar, off its thumb; whether it
    /// scrolled.
    pub(super) fn page_sideways(&mut self, pos: Point) -> bool {
        let (vw, _) = self.viewport();
        let before = self.h.offset;
        let geometry = self.h_scrollbar_geometry();
        if !self.h.page_at(pos, vw, self.style, geometry) {
            return false;
        }
        let left = self.covered_left();
        if left > 0.0 {
            let page = (vw - left - 16.0).max(20.0);
            self.h.offset = self.h.offset.clamp(before - page, before + page);
            self.h.clamp_offset(vw);
        }
        true
    }
}
