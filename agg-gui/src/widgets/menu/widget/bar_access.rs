//! What [`MenuBar`] tells a screen reader and does for one, and what the bar
//! does with an open menu's response, whoever chose the row. The open menu's own
//! part is `popup_access.rs`.
//!
//! The titles are drawn by the bar, so each is a virtual child, with the open
//! menu below it; the [`MenuTitle`](super::MenuTitle) children, which stand for
//! the same titles in the widget tree, are folded away. The bar takes no
//! keyboard focus and has an active part only while a menu is open, so closed
//! it is read but never focused.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use super::super::super::state::MenuResponse;
use super::MenuBar;
use crate::access::{
    AccessAction, AccessActionKind, AccessNode, AccessPopup, AccessRole, AccessVirtualChild,
};
use crate::widget::current_viewport;

impl MenuBar {
    /// Do what follows the open menu's `response`: tell the app the action,
    /// keep the marks it changed for the next opening, and forget a menu that
    /// has closed.
    pub(super) fn run_menu_response(&mut self, response: MenuResponse) {
        match response {
            MenuResponse::Action(action) => {
                if let Some(idx) = self.open_index {
                    self.menus[idx].items = self.popup.items.clone();
                }
                (self.on_action)(&action);
                if !self.popup.is_open() {
                    self.open_index = None;
                    self.cache.invalidate();
                }
            }
            MenuResponse::Closed => {
                self.open_index = None;
                // Suppress the hover highlight on the menu the cursor
                // is still over — without this, click-to-close-toggle
                // leaves the bar item painted in the hover tint and
                // reads as "still selected".  Cleared once the cursor
                // moves to a different top-menu (or off the bar).
                self.suppress_hover_for = self.hover_index;
                self.cache.invalidate();
            }
            MenuResponse::None => {}
        }
    }

    /// [`MenuBar::open_menu`] for a menu no press opens. It is sized for the
    /// mouse (unless the device is a phone or tablet), whatever the last press
    /// was.
    pub(super) fn open_menu_without_press(&mut self, idx: usize) -> bool {
        let opened = self.open_menu(idx);
        if opened {
            self.popup
                .state
                .set_touch_sized(crate::input_profile::is_mobile_touch());
            self.sync_popup_measure();
        }
        opened
    }

    pub(super) fn describe_access(&self) -> AccessNode {
        let mut bar = AccessNode::new(AccessRole::MenuBar)
            .with_children_folded()
            .with_active_child(self.popup.access_active_part());
        for (idx, menu) in self.menus.iter().enumerate() {
            let open = self.is_menu_open(idx);
            let mut title = AccessNode::new(AccessRole::MenuItem)
                .with_name(menu.label.as_str())
                .with_popup(AccessPopup::Menu)
                .with_expanded(open)
                .with_action(AccessActionKind::Click)
                .with_action(match open {
                    true => AccessActionKind::Collapse,
                    false => AccessActionKind::Expand,
                });
            if open {
                let popup = self
                    .popup
                    .access_menu(Some(&menu.label), current_viewport());
                title.virtual_children.extend(popup);
            }
            bar = bar.with_virtual_child(AccessVirtualChild::new(
                self.title_key(idx),
                menu.rect,
                title,
            ));
        }
        bar
    }

    /// Do `action` on the title or the open menu's row `part`.
    pub(super) fn run_access_action(&mut self, action: &AccessAction, part: Option<u64>) -> bool {
        // Rows on their way in replace the ones the user was told of.
        self.apply_items_update();
        let Some(key) = part else {
            return false;
        };
        let title = (0..self.menus.len()).find(|&idx| self.title_key(idx) == key);
        let done = match title {
            Some(idx) => self.run_title_action(idx, action),
            None => {
                self.sync_popup_measure();
                let viewport = current_viewport();
                let response = self.popup.perform_access_action(action, part, viewport);
                let done = response.is_some();
                self.run_menu_response(response.unwrap_or(MenuResponse::None));
                done
            }
        };
        if done && !self.popup.is_open() {
            // Opening tinted the title as hovered, but no pointer came to it.
            self.hover_index = None;
            self.suppress_hover_for = None;
        }
        done
    }

    /// Open or close the menu of title `idx`; whether anything was done. One
    /// whose menu is empty declines, but a click on it closes the menu another
    /// has open, as a press does.
    fn run_title_action(&mut self, idx: usize, action: &AccessAction) -> bool {
        match (action, self.is_menu_open(idx)) {
            (AccessAction::Click | AccessAction::Collapse, true) => {
                self.popup.close();
                self.run_menu_response(MenuResponse::Closed);
                true
            }
            (AccessAction::Click | AccessAction::Expand, false) => {
                if self.open_menu_without_press(idx) {
                    return true;
                }
                let closes = *action == AccessAction::Click && self.popup.is_open();
                if closes {
                    self.close_open_menu();
                }
                closes
            }
            _ => false,
        }
    }

    fn is_menu_open(&self, idx: usize) -> bool {
        self.open_index == Some(idx) && self.popup.is_open()
    }

    /// The key of title `idx`: its place and what it is called.
    fn title_key(&self, idx: usize) -> u64 {
        let menu = &self.menus[idx];
        let mut hasher = DefaultHasher::new();
        ("title", idx, menu.title_id(), &menu.label).hash(&mut hasher);
        hasher.finish()
    }
}
