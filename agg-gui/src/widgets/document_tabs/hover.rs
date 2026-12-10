//! The hover of [`DocumentTabs`]: which tab (and whether its ×) or the +
//! button is under the pointer, and the tooltip that goes with it.
//!
//! The strip keeps the last pointer position rather than a hovered tab, and
//! hit-tests it again at every layout (`refresh_hover`, also run when paint
//! refreshes the tabs' flags). Tabs move under a resting pointer: a drop, a
//! keyboard move, a close by ×, or the app changing its list. Re-hit-testing
//! makes the hover and the tooltip follow the tab now there (or nothing),
//! instead of naming whatever used to be at that index. The tooltip text is
//! rebuilt from the hovered tab each time, so it also follows a change to
//! that tab (a file deleted on disk), and its key is the tab's id.

use crate::geometry::Point;

use super::{contains, DocumentTabs};

impl DocumentTabs {
    /// The tab under `pos`, and whether `pos` is on its close button.
    pub(super) fn hit(&self, pos: Point) -> Option<(usize, bool)> {
        (0..self.slots.len()).find_map(|i| {
            let r = self.tab_rect(i)?;
            if !contains(r, pos) || r.x + r.width <= 0.0 {
                return None;
            }
            let on_close = self.close_rect(i).is_some_and(|c| contains(c, pos));
            Some((i, on_close))
        })
    }

    /// The pointer is at `pos` over the strip (`None`: it left).
    pub(super) fn update_hover(&mut self, pos: Option<Point>) {
        self.pointer = pos;
        self.refresh_hover();
    }

    /// Drop the hover until the next layout re-hit-tests the pointer: the
    /// tabs are about to change under it.
    pub(super) fn forget_hover(&mut self) {
        self.hover = None;
        self.hover_close = false;
        self.hover_plus = false;
        self.tooltip = None;
        crate::animation::request_draw();
    }

    /// Hit-test the last pointer position against the tabs as laid out now.
    /// Nothing is hovered while a tab is lifted or the menu is open.
    pub(super) fn refresh_hover(&mut self) {
        let pos = self
            .pointer
            .filter(|_| self.drag.is_none() && self.menu.is_none());
        let (hover, hover_close) = match pos.and_then(|p| self.hit(p)) {
            Some((i, c)) => (Some(i), c),
            None => (None, false),
        };
        let hover_plus = hover.is_none()
            && self.new_button
            && pos.is_some_and(|p| contains(self.plus_rect(), p));
        let tooltip = match (hover, hover_plus) {
            (Some(i), _) => self.tabs.get(i).map(|t| {
                if t.tooltip.is_empty() {
                    t.title.clone()
                } else {
                    t.tooltip.clone()
                }
            }),
            (None, true) => Some(self.new_tab_tooltip.clone()),
            _ => None,
        };
        if hover != self.hover
            || hover_close != self.hover_close
            || hover_plus != self.hover_plus
            || tooltip != self.tooltip
        {
            self.hover = hover;
            self.hover_close = hover_close;
            self.hover_plus = hover_plus;
            self.tooltip = tooltip;
            crate::animation::request_draw();
        }
    }
}
