//! What [`super::Window`] says of itself to a screen reader, and its title-bar
//! buttons, pressed by the mouse (`events.rs`) and by a screen reader alike.
//! The vocabulary is in `access/node.rs`.
//!
//! The title bar is not among the window's children, so its label is not
//! reported again beside the window's name, and the collapse, maximize and
//! close buttons are virtual children. A folded window's content is clipped
//! away, which leaves it out of the tree with no word from here.

use super::*;
use crate::access::{AccessAction, AccessActionKind, AccessNode, AccessRole, AccessVirtualChild};

/// A button of the window's own in its title bar, left to right. The number
/// is its key as a virtual child.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TitleButton {
    Collapse = 0,
    Maximize = 1,
    Close = 2,
}

impl TitleButton {
    const ALL: [Self; 3] = [Self::Collapse, Self::Maximize, Self::Close];
}

impl Window {
    pub(super) fn describe_access(&self) -> AccessNode {
        let role = if self.modal {
            AccessRole::Dialog
        } else {
            AccessRole::Group
        };
        // A closing window is still painted while it fades out, but it is
        // closed: its buttons must not close it again.
        let mut node = AccessNode::new(role)
            .with_name(self.title_bar_text())
            .with_modal(self.has_active_modal())
            .with_disabled(!self.requested_visible());
        for button in TitleButton::ALL {
            if let Some(bounds) = self.title_button_bounds(button) {
                node = node.with_virtual_child(AccessVirtualChild::new(
                    button as u64,
                    bounds,
                    AccessNode::new(AccessRole::Button)
                        .with_name(self.title_button_name(button))
                        .with_action(AccessActionKind::Click),
                ));
            }
        }
        node
    }

    pub(super) fn run_access_action(&mut self, action: &AccessAction, part: Option<u64>) -> bool {
        let button = TitleButton::ALL
            .into_iter()
            .find(|b| part == Some(*b as u64) && self.title_button_bounds(*b).is_some());
        match (action, button) {
            (AccessAction::Click, Some(button)) => {
                self.raise_on_press();
                self.press_title_button(button);
                true
            }
            _ => false,
        }
    }

    /// What pressing `button` does, whoever presses it.
    pub(super) fn press_title_button(&mut self, button: TitleButton) {
        match button {
            TitleButton::Collapse => {
                self.toggle_collapse();
                self.last_title_click = None;
            }
            TitleButton::Maximize => self.toggle_maximize(),
            TitleButton::Close => self.close(CloseReason::CloseButton),
        }
        crate::animation::request_draw();
    }

    /// Bring the window forward, as any direct press on it does.
    pub(super) fn raise_on_press(&mut self) {
        self.raise_request.set(true);
        // Z-order changes are visible; repaint.
        crate::animation::request_draw();
        if let Some(cb) = self.on_raised.as_mut() {
            cb(&self.title);
        }
    }

    fn title_button_name(&self, button: TitleButton) -> &'static str {
        match button {
            TitleButton::Collapse if self.collapsed => "Expand",
            TitleButton::Collapse => "Collapse",
            TitleButton::Maximize if self.maximized => "Restore",
            TitleButton::Maximize => "Maximize",
            TitleButton::Close => "Close",
        }
    }

    /// The box around where the mouse can press `button`, in window-local
    /// coordinates; `None` when the title bar does not show it.
    fn title_button_bounds(&self, button: TitleButton) -> Option<Rect> {
        let around = |c: Point| {
            let r = CLOSE_R + 3.0;
            Rect::new(c.x - r, c.y - r, r * 2.0, r * 2.0)
        };
        match button {
            TitleButton::Collapse => self.collapse_button_rect(),
            TitleButton::Maximize => {
                (self.chrome && self.maximizable).then(|| around(self.maximize_center()))
            }
            TitleButton::Close => self.chrome.then(|| around(self.close_center())),
        }
    }
}
