//! The words behind a card's `!` badge (`draw_error.rs`): an invisible widget lying over the badge
//! whose tooltip is the node's error or warning. It is a child of the hosted card
//! (`hosted_card.rs`) and of the plain node's title bar (`nodes.rs`), and never takes the pointer,
//! so a press on the badge still selects and drags the card; the app's tooltip controller finds
//! the tip of a child that takes no pointer.

use agg_gui::{DrawCtx, Event, EventResult, Point, Rect, Size, Widget};

use crate::draw_error::ERROR_BADGE_RADIUS;

/// The badge's tooltip.
pub(crate) struct BadgeTip {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    reason: String,
}

impl BadgeTip {
    /// Over the badge centred on `center` (parent-local) and drawn at `scale`, saying `reason`.
    pub(crate) fn new(center: [f64; 2], scale: f64, reason: &str) -> Self {
        let r = ERROR_BADGE_RADIUS * scale;
        Self {
            bounds: Rect::new(center[0] - r, center[1] - r, 2.0 * r, 2.0 * r),
            children: Vec::new(),
            reason: reason.to_string(),
        }
    }
}

impl Widget for BadgeTip {
    fn type_name(&self) -> &'static str {
        "NodeBadgeTip"
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, bounds: Rect) {
        self.bounds = bounds;
    }
    fn children(&self) -> &[Box<dyn Widget>] {
        &self.children
    }
    fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
        &mut self.children
    }
    fn enforce_integer_bounds(&self) -> bool {
        false
    }
    fn hit_test(&self, _local_pos: Point) -> bool {
        false
    }
    fn layout(&mut self, _available: Size) -> Size {
        Size::new(self.bounds.width, self.bounds.height)
    }
    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _event: &Event) -> EventResult {
        EventResult::Ignored
    }
    fn tooltip_text(&self) -> Option<&str> {
        Some(&self.reason)
    }
}
