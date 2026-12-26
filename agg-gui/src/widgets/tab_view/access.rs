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
//! page, after the next one. A view with no size shows no bar and tells of none.

use super::{TabView, ACTION_BTN_W};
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
        if count > 0 {
            let tab_w = self.tabs_width() / count as f64;
            let mut list = AccessNode::new(AccessRole::TabList);
            for (i, label) in self.tab_labels.iter().enumerate() {
                list = list.with_virtual_child(AccessVirtualChild::new(
                    i as u64,
                    Rect::new(i as f64 * tab_w, bar_y, tab_w, bar_h),
                    AccessNode::new(AccessRole::Tab)
                        .with_name(label.as_str())
                        .with_selected(i == self.active_tab)
                        .with_position(AccessPosition::new(i, count))
                        .with_action(AccessActionKind::Click),
                ));
            }
            let bounds = Rect::new(0.0, bar_y, self.tabs_width(), bar_h);
            node = node.with_virtual_child(AccessVirtualChild::new(LIST, bounds, list));
        }
        if let Some(label) = &self.action_label {
            node = node.with_virtual_child(AccessVirtualChild::new(
                ACTION,
                Rect::new(self.tabs_width(), bar_y, ACTION_BTN_W, bar_h),
                AccessNode::new(AccessRole::Button)
                    .with_name(label.as_str())
                    .with_toggled(access_toggled(self.action_active))
                    .with_action(AccessActionKind::Click),
            ));
        }
        node
    }

    /// Press the tab or the action button `part`, as the mouse does.
    pub(super) fn run_access_action(&mut self, action: &AccessAction, part: Option<u64>) -> bool {
        if *action != AccessAction::Click {
            return false;
        }
        if part == Some(ACTION) && self.action_label.is_some() {
            self.press_action();
            return true;
        }
        let tab = part.and_then(|key| usize::try_from(key).ok());
        let Some(tab) = tab.filter(|&i| i < self.tab_labels.len()) else {
            return false;
        };
        self.switch_to(tab);
        // `switch_to` has nothing to do for the page on show, but the app may
        // have asked for another since the last layout: the user's word is the
        // later one.
        if let Some(cell) = &self.active_tab_cell {
            cell.set(tab);
        }
        true
    }
}
