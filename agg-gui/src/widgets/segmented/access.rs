//! What [`super::SegmentedControl`] says of itself to a screen reader, and the
//! choice one asks for. The vocabulary is in `access/node.rs`.
//!
//! It is a radio group, as macOS presents its own segmented controls, and says
//! so with the words of [`RadioGroup`](crate::widgets::RadioGroup)
//! (`radio_group/access.rs`): the segments are virtual children keyed by their
//! index, the labels are folded into them, and the keys act on the control as a
//! whole, from the selected segment.

use super::SegmentedControl;
use crate::access::{AccessAction, AccessNode};
use crate::widgets::radio_group::access::{clicked_option, describe_options, Choice};

impl SegmentedControl {
    pub(super) fn describe_access(&self) -> AccessNode {
        let segments = self.labels.iter().enumerate().map(|(i, name)| Choice {
            name,
            bounds: self.segments.get(i).copied().unwrap_or_default(),
            enabled: self.segment_enabled(i),
        });
        describe_options(segments, self.selected())
    }

    /// Choose the segment `part` as a click on it does.
    pub(super) fn run_access_action(&mut self, action: &AccessAction, part: Option<u64>) -> bool {
        let segment = clicked_option(action, part, self.labels.len());
        match segment.filter(|&i| self.segment_enabled(i)) {
            Some(i) => {
                self.choose(i);
                true
            }
            None => false,
        }
    }
}
