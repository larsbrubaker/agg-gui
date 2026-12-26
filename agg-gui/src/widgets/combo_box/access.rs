//! What [`super::ComboBox`] says of itself to a screen reader, and what one can
//! ask of it; the vocabulary is in `access/node.rs`.
//!
//! The choice is the combo's value and never its name: "Bold" alone does not
//! say what is bold, so a combo the app did not name has no name. The text
//! shown while nothing is chosen is a description, which no one takes for a
//! choice.
//!
//! The options are parts of the combo, below a list box, and only while the
//! list is open: a closed font picker with 1,500 faces says one line. Open, it
//! describes them all on every update, from their texts alone; no label is laid
//! out and no font asked for.
//!
//! An option is known by its text, and by which it is of how many with that
//! text, so a list replaced behind the reader's back is not taken for the old
//! one. The highlight is the row Enter picks (`key_highlight`). The painted one
//! (`hovered_item`) is that row or none, as after opening with the mouse.

use super::*;
use crate::access::{
    AccessAction, AccessActionKind, AccessNode, AccessPopup, AccessPosition, AccessRole,
    AccessVirtualChild,
};
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

/// The key of the open list, among the hashes that are its options' keys.
const LIST: u64 = 0;

impl ComboBox {
    pub(super) fn describe_access(&self) -> AccessNode {
        let open = self.has_active_modal();
        let mut node = AccessNode::new(AccessRole::ComboBox)
            .with_popup(AccessPopup::ListBox)
            .with_expanded(open)
            .with_action(AccessActionKind::Click)
            .with_action(match open {
                true => AccessActionKind::Collapse,
                false => AccessActionKind::Expand,
            });
        match self.selected_text() {
            Some(text) => node.value = Some(text.to_owned()),
            None => node.description = Some(self.placeholder.clone()),
        }
        if !open {
            return node;
        }
        let keys = self.option_keys();
        // On a disabled row Enter picks nothing: the keys are the list's then.
        let highlighted = self.key_highlight;
        let active = keys
            .get(highlighted)
            .filter(|_| self.item_enabled(highlighted));
        node.active_child = Some(active.copied().unwrap_or(LIST));
        let mut list = AccessNode::new(AccessRole::ListBox);
        list.virtual_children = (0..self.options.len())
            .zip(keys)
            .map(|(i, key)| {
                let at = self.popup_rect_to_local(self.row_rect(i));
                AccessVirtualChild::new(key, at, self.describe_option(i))
            })
            .collect();
        let at = Rect::new(0.0, self.popup_bottom(), self.popup_width(), self.popup_h());
        node.with_virtual_child(AccessVirtualChild::new(
            LIST,
            self.popup_rect_to_local(at),
            list,
        ))
    }

    fn describe_option(&self, i: usize) -> AccessNode {
        let mut node = AccessNode::new(AccessRole::ListBoxOption)
            .with_name(self.options[i].as_str())
            .with_selected(self.selected_index() == Some(i))
            .with_position(AccessPosition::new(i, self.options.len()))
            .with_disabled(!self.item_enabled(i))
            .with_action(AccessActionKind::Click)
            .with_action(AccessActionKind::Focus)
            .with_action(AccessActionKind::ScrollIntoView);
        node.description = self
            .item_tooltips
            .as_ref()
            .and_then(|tips| tips.get(i).cloned());
        node
    }

    /// Each option's key.
    fn option_keys(&self) -> Vec<u64> {
        let mut counts: HashMap<&str, (u32, u32)> = HashMap::with_capacity(self.options.len());
        for text in &self.options {
            counts.entry(text).or_default().1 += 1;
        }
        self.options
            .iter()
            .map(|text| {
                let (nth, of) = counts.entry(text).or_default();
                let mut hasher = DefaultHasher::new();
                (text, *nth, *of).hash(&mut hasher);
                *nth += 1;
                hasher.finish()
            })
            .collect()
    }

    /// Do `action` as the mouse and the keyboard do.
    pub(super) fn run_access_action(&mut self, action: &AccessAction, part: Option<u64>) -> bool {
        let Some(key) = part else {
            let open = match action {
                AccessAction::Click => !self.open,
                AccessAction::Expand if !self.open => true,
                AccessAction::Collapse if self.open => false,
                _ => return false,
            };
            match open {
                true => self.open_list(true),
                false => self.close_list(),
            }
            return true;
        };
        let option = self.option_keys().iter().position(|k| *k == key);
        let Some(i) = option.filter(|&i| self.open && self.item_enabled(i)) else {
            return false;
        };
        match action {
            AccessAction::Click => return self.pick(i, true),
            AccessAction::Focus => self.highlight(i),
            AccessAction::ScrollIntoView => self.ensure_index_visible(i),
            _ => return false,
        }
        true
    }
}
