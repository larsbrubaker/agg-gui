//! What [`super::TabView`] says of itself to a screen reader, and the tab or
//! the button one presses. The vocabulary is in `access/node.rs`.
//!
//! The view is a group of the tab list, the action button and the page on show,
//! with the sidebar while that shows. The bar is drawn by the view, so the
//! first two are virtual children; the page and the sidebar are its child
//! widgets. The group bears the name the app gives, once: it stands for the
//! page as much as for the tabs, and the list inside it stays unnamed.
//!
//! The tab told as selected is the one whose page is on show. A selection the
//! app has written to the shared cell since the last layout is told with its
//! page, after the next one.
//!
//! While the view has the focus it is told on the part that has the keys
//! (`tab_view/keys.rs`): the selected tab or the action button. Those two can
//! be asked for; another tab can't, for its keys would show its page. While the
//! view has no focus, or its page has it, the part named is the one the keys
//! would start on, and nothing is told of it.
//!
//! A view with no size shows no bar and tells of none.

use super::keys::BarPart;
use super::TabView;
use crate::access::{
    AccessAction, AccessActionKind, AccessNode, AccessPosition, AccessRole, AccessVirtualChild,
};
use crate::geometry::Rect;
use crate::widgets::access_toggled;

/// The keys of the parts that are no tab; a tab's is its index.
const LIST: u64 = u64::MAX;
const ACTION: u64 = u64::MAX - 1;

impl TabView {
    pub(super) fn describe_access(&self) -> AccessNode {
        let mut node = AccessNode::new(AccessRole::Group);
        if self.bounds.width <= 0.0 || self.bounds.height <= 0.0 {
            return node;
        }
        let (bar_y, bar_h) = (self.content_height(), self.bar_height());
        let count = self.tab_labels.len();
        node.active_child = self.bar_part().map(|part| match part {
            BarPart::Tab(i) => i as u64,
            BarPart::Action => ACTION,
        });
        if count > 0 {
            let mut list = AccessNode::new(AccessRole::TabList);
            for (i, label) in self.tab_labels.iter().enumerate() {
                let mut tab = AccessNode::new(AccessRole::Tab)
                    .with_name(label.as_str())
                    .with_selected(i == self.active_tab)
                    .with_position(AccessPosition::new(i, count))
                    .with_action(AccessActionKind::Click);
                if i == self.active_tab {
                    tab = tab.with_action(AccessActionKind::Focus);
                }
                let bounds = self.part_rect(BarPart::Tab(i));
                list = list.with_virtual_child(AccessVirtualChild::new(i as u64, bounds, tab));
            }
            let bounds = Rect::new(0.0, bar_y, self.tabs_width(), bar_h);
            node = node.with_virtual_child(AccessVirtualChild::new(LIST, bounds, list));
        }
        if let Some(label) = &self.action_label {
            node = node.with_virtual_child(AccessVirtualChild::new(
                ACTION,
                self.part_rect(BarPart::Action),
                AccessNode::new(AccessRole::Button)
                    .with_name(label.as_str())
                    .with_toggled(access_toggled(self.action_active))
                    .with_action(AccessActionKind::Click)
                    .with_action(AccessActionKind::Focus),
            ));
        }
        node
    }

    /// Press the tab or the action button `part`, as the mouse does, or put the
    /// keys on it, once the `App` has given the view the focus.
    pub(super) fn run_access_action(&mut self, action: &AccessAction, part: Option<u64>) -> bool {
        let focus = match action {
            AccessAction::Click => false,
            AccessAction::Focus => true,
            _ => return false,
        };
        if part == Some(ACTION) && self.action_label.is_some() {
            match focus {
                true => self.move_keys(true),
                false => self.press_action(),
            }
            return true;
        }
        let tab = part.and_then(|key| usize::try_from(key).ok());
        let Some(tab) = tab.filter(|&i| i < self.tab_labels.len()) else {
            return false;
        };
        if focus {
            if tab == self.active_tab {
                self.move_keys(false);
            }
            return tab == self.active_tab;
        }
        self.press_tab(tab);
        true
    }
}
