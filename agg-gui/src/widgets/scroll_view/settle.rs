//! How a [`ScrollView`] and its content agree on a width while a `Solid` bar
//! takes its room from the content.
//!
//! The width depends on whether the vertical bar shows, that on the content's
//! height, and that on the width. Content that is no shorter where it is
//! narrower, as words are, always comes to an agreement. A picture scaled to
//! its row need not: at some heights it overflows at the full width, which
//! brings the bar, and fits beside the bar, which sends it away. Left at that,
//! the view would show the other of the two with every layout, for ever. So
//! there the bar stays and the content is laid out beside it: all of it is
//! seen, and the bar's thumb is as long as its track.
//!
//! This settles content whose height follows the width it is offered. Content
//! whose height follows what [`ScrollView::with_viewport_cell`] publishes goes
//! by the view of the layout before, which nothing here can settle: it can
//! still change with every layout, for ever.

use super::*;
use crate::widgets::scrollbar::OVERFLOW_TOLERANCE;

impl ScrollView {
    /// Measure the content at the width the bars leave it, and settle whether
    /// the vertical bar shows.
    ///
    /// The first width comes from the last layout's content (none at all on
    /// the first). When measuring changes the bar's room, the child is laid
    /// out again at the new width, so this pass is already right. Whether the
    /// bar has to be kept for content that fits beside it is found anew here
    /// each time: kept from the last layout, that bar could stay after a
    /// resize that needs none.
    pub(super) fn settle_content(&mut self) {
        self.keeps_v_bar = false;
        let mut width = self.viewport().0;
        for _ in 0..3 {
            self.layout_content(width);
            let left = self.viewport().0;
            if self.h.enabled || left == width {
                return;
            }
            width = left;
        }
        // `width` is what the last pass asks for: the room beside the bar, or
        // the full width when that pass was the one beside it.
        self.keeps_v_bar = true;
        let beside = self.viewport().0;
        if width == beside {
            self.layout_content(beside);
        }
    }

    /// The vertical axis as its bar shows it. A bar kept for content that fits
    /// ([`Self::settle_content`]) is that of content a hair taller than the
    /// view, since a bar shows for nothing less.
    pub(super) fn v_bar_axis(&self) -> ScrollbarAxis {
        let mut axis = self.v;
        if self.keeps_v_bar {
            let (_, view) = self.viewport();
            axis.content = axis.content.max(view + 2.0 * OVERFLOW_TOLERANCE);
        }
        axis
    }
}
