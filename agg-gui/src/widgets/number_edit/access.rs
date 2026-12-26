//! What a [`NumberEdit`](super::NumberEdit) is to a screen reader: its field,
//! as a number with a range that is typed, stepped and set.
//!
//! The field is the one node, because it has the focus and the text. The box
//! hands it its name at layout, and speaks for it here. A text that is set
//! ends as typed text does: in the field until Enter or the loss of focus
//! commits it, and committed at once in a box that does not have the focus.

use super::editor::NumberEditor;
use crate::access::{AccessAction, AccessActionKind, AccessNode, AccessRange, AccessRole};
use crate::widgets::text_field::AccessOwner;
use crate::widgets::TextField;

impl AccessOwner for NumberEditor {
    fn describe(&self, field: &TextField, mut node: AccessNode) -> AccessNode {
        node.name = self.tooltip.borrow().clone();
        // A masked number stays a password: its value would give it away.
        if node.role != AccessRole::TextInput {
            return node;
        }
        node.role = AccessRole::SpinButton;
        if self.steps_on_arrows(field) {
            node = node
                .with_action(AccessActionKind::Increment)
                .with_action(AccessActionKind::Decrement);
        }
        let st = self.state.borrow();
        // What a commit would make of the text.
        let value = st.peek_value(&field.text()).unwrap_or(st.last_value);
        let value = st.validate_range(value);
        let (min, max) = (st.min_value, st.max_value);
        // Platforms do arithmetic on a range, so none of it may be infinite.
        if ![value, min, max].iter().all(|v| v.is_finite()) {
            return node;
        }
        let mut range = AccessRange::new(value, min.min(max), min.max(max));
        range.step = Some(st.increment).filter(|step| step.is_finite() && *step > 0.0);
        if !field.read_only {
            node = node.with_action(AccessActionKind::SetValue);
        }
        node.with_range(range)
    }

    fn perform(&self, field: &mut TextField, action: &AccessAction) -> bool {
        match action {
            AccessAction::Increment if self.steps_on_arrows(field) => self.step(field, true),
            AccessAction::Decrement if self.steps_on_arrows(field) => self.step(field, false),
            AccessAction::SetValue(value) if !field.read_only => {
                let whole = !self.state.borrow().allow_decimals;
                let value = if whole { value.round() } else { *value };
                // Adding 0 takes the sign off a -0.
                self.commit_value(field, value + 0.0);
                true
            }
            _ => false,
        }
    }

    fn text_set(&self, field: &mut TextField) {
        self.commit_if_asked(field);
    }
}
