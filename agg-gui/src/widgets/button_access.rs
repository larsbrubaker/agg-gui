//! What [`super::Button`] says of itself to a screen reader, and the press one
//! asks for. A child module of `button.rs`, like `button_events.rs`, for its
//! private fields; the vocabulary is in `access/node.rs`.
//!
//! The label child is part of the button, so it is folded into it. A button
//! showing only an icon has no words of its own and is called by its tooltip,
//! which the core falls back to.

use super::Button;
use crate::access::{AccessAction, AccessActionKind, AccessNode, AccessRole};
use crate::widgets::access_toggled;

impl Button {
    pub(super) fn describe_access(&self) -> AccessNode {
        let mut node = AccessNode::new(AccessRole::Button)
            .with_name(self.label_text.as_str())
            .with_children_folded()
            .with_action(AccessActionKind::Click);
        // Only a button told when it is active is a toggle; `is_active` is
        // true for every other one.
        node.toggled = self
            .active_fn
            .as_ref()
            .map(|active| access_toggled(active()));
        node
    }

    /// Click as Enter and Space do.
    pub(super) fn run_access_action(&mut self, action: &AccessAction) -> bool {
        if *action != AccessAction::Click {
            return false;
        }
        self.activate();
        true
    }
}
