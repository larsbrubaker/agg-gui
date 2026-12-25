//! What [`super::RadioGroup`] says of itself to a screen reader, and the
//! choice one asks for. The vocabulary is in `access/node.rs`.
//!
//! The group draws its options' dots itself, so each option is a virtual child
//! keyed by its index, and the `Label` children are folded into them. The
//! arrow keys work on the group as a whole, from the selected option, so that
//! one is the active child and no option lists `Focus`: moving on to another
//! without selecting it is not something the group can do.

use super::{row_h, RadioGroup, DOT_R, LEFT_INSET};
use crate::access::{AccessAction, AccessActionKind, AccessNode, AccessRole, AccessVirtualChild};
use crate::geometry::Rect;
use crate::widgets::access_toggled;

impl RadioGroup {
    pub(super) fn describe_access(&self) -> AccessNode {
        let selected = self.live_selected();
        let mut node = AccessNode::new(AccessRole::RadioGroup)
            .with_children_folded()
            .with_active_child((selected < self.options.len()).then_some(selected as u64));
        for (i, text) in self.options.iter().enumerate() {
            node = node.with_virtual_child(AccessVirtualChild::new(
                i as u64,
                self.option_rect(i),
                AccessNode::new(AccessRole::RadioButton)
                    .with_name(text.as_str())
                    .with_toggled(access_toggled(i == selected))
                    .with_action(AccessActionKind::Click),
            ));
        }
        node
    }

    /// Choose the option `part` as a mouse press on it does.
    pub(super) fn run_access_action(&mut self, action: &AccessAction, part: Option<u64>) -> bool {
        let option = part
            .and_then(|key| usize::try_from(key).ok())
            .filter(|&i| i < self.options.len());
        match (action, option) {
            (AccessAction::Click, Some(i)) => {
                self.select(i);
                true
            }
            _ => false,
        }
    }

    /// Where option `i` is, from its dot to the end of its label, as laid out.
    fn option_rect(&self, i: usize) -> Rect {
        let dot_end = LEFT_INSET + DOT_R * 2.0;
        let mut rect = if self.horizontal {
            self.hwrap_items
                .get(i)
                .map_or(Rect::default(), |item| item.4)
        } else {
            let cy = self.row_center_y(i, self.bounds.height);
            Rect::new(0.0, cy - row_h() * 0.5, dot_end, row_h())
        };
        // The label is measured with the live system font, which may be wider
        // than the one a wrapped slot was sized with.
        let label_end = self.children.get(i).map_or(0.0, |c| c.bounds().right());
        rect.width = rect.width.max(label_end - rect.x);
        rect
    }
}
