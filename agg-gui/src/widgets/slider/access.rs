//! What [`super::Slider`] says of itself to a screen reader, and the value
//! changes one asks for. The vocabulary is in `access/node.rs`.
//!
//! A range is only reported when all of it is finite: platform APIs do
//! arithmetic on it (a percentage), which an infinite end turns into
//! nonsense. Without one the value is read from its text, and the slider can
//! be stepped but not set.

use super::Slider;
use crate::access::{AccessAction, AccessActionKind, AccessNode, AccessRange, AccessRole};

impl Slider {
    pub(super) fn describe_access(&self) -> AccessNode {
        let mut node = AccessNode::new(AccessRole::Slider)
            .with_value(self.format_value())
            .with_vertical(self.is_vertical())
            .with_action(AccessActionKind::Increment)
            .with_action(AccessActionKind::Decrement);
        if let Some(range) = self.access_range() {
            node = node
                .with_range(range)
                .with_action(AccessActionKind::SetValue);
        }
        node
    }

    fn access_range(&self) -> Option<AccessRange> {
        let p = &self.props;
        if ![p.value, p.min, p.max].iter().all(|v| v.is_finite()) {
            return None;
        }
        // An integer slider rounds where a step lands.
        let step = if self.integer { p.step.round() } else { p.step };
        let range = AccessRange::new(p.value, p.min.min(p.max), p.min.max(p.max));
        Some(if step.is_finite() && step > 0.0 {
            range.with_step(step)
        } else {
            range
        })
    }

    pub(super) fn run_access_action(&mut self, action: &AccessAction) -> bool {
        let value = match action {
            AccessAction::Increment => self.nudge(self.raising_dir()),
            AccessAction::Decrement => self.nudge(-self.raising_dir()),
            AccessAction::SetValue(value) => self.commit(*value),
            _ => return false,
        };
        self.edit(value);
        true
    }

    /// The [`nudge`](Self::nudge) direction that raises the number. A step is
    /// added to the value, but without one a nudge moves the thumb along the
    /// track, and there a range running from high to low falls.
    fn raising_dir(&self) -> f64 {
        if self.props.step <= 0.0 && self.props.min > self.props.max {
            -1.0
        } else {
            1.0
        }
    }
}
