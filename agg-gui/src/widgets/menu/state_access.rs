//! A menu row worked by an assistive technology, on [`PopupMenuState`]: it is
//! named by its path, with no pointer over it and no key pressed. Each method
//! ends in the code a click or a key on the row runs (`state.rs`); which row is
//! asked for, and whether it is still there, is `widget/popup_access.rs`.
//!
//! No press is behind any of this, so none of it leaves a release to swallow
//! or to activate with: that would take the user's next real click.

use super::super::geometry::item_at_path;
use super::super::model::MenuEntry;
use super::{MenuResponse, PopupMenuState};

impl PopupMenuState {
    /// Do what a click on the row at `path` does. A row that opens a submenu
    /// opens it as Enter does, with the focus going into it, or closes it as a
    /// tap does. `None` when nothing was done: the row is disabled, has no
    /// action, or is the radio choice that is already made.
    pub(in super::super) fn click_row(
        &mut self,
        items: &mut [MenuEntry],
        path: &[usize],
    ) -> Option<MenuResponse> {
        let item = item_at_path(items, path).filter(|item| item.enabled)?;
        if item.has_submenu() {
            let done = self.close_submenu(path) || self.open_submenu(items, path);
            return done.then_some(MenuResponse::None);
        }
        let action = item.action.clone()?;
        let close = item.close_on_activate;
        let (_, response) = self.activate_action(items, path, action, close, false);
        if response == MenuResponse::None {
            return None;
        }
        if self.open {
            self.highlight_row(path);
        }
        Some(response)
    }

    /// Open the submenu of the row at `path`, as Right does; false when it has
    /// none, is disabled, or has it open.
    pub(in super::super) fn open_submenu(&mut self, items: &[MenuEntry], path: &[usize]) -> bool {
        !self.open_path.starts_with(path) && self.enter_submenu(items, path.to_vec())
    }

    /// Close the submenu of the row at `path` and those below it, back to the
    /// row, as Left does; false when it is not open.
    pub(in super::super) fn close_submenu(&mut self, path: &[usize]) -> bool {
        if path.is_empty() || !self.open_path.starts_with(path) {
            return false;
        }
        self.open_path.truncate(path.len() - 1);
        self.hover_path = Some(path.to_vec());
        crate::animation::request_draw();
        true
    }

    /// Put the highlight on the row at `path`, which is on show. As when the
    /// pointer comes to it, a submenu another row of its level has open closes
    /// and its own stays.
    pub(in super::super) fn highlight_row(&mut self, path: &[usize]) {
        if !self.open_path.starts_with(path) {
            self.open_path.truncate(path.len().saturating_sub(1));
        }
        self.aim.clear();
        self.hover_path = Some(path.to_vec());
        crate::animation::request_draw();
    }

    /// Forget a press whose release would still be swallowed or activate the
    /// row under it: the menu it was made on has changed since.
    pub(in super::super) fn forget_press(&mut self) {
        self.suppress_next_mouse_up = false;
        self.activate_on_mouse_up = false;
    }

    /// The font the menu paints with, once known.
    pub(in super::super) fn painted_font(&self) -> Option<&crate::text::Font> {
        self.fit_measure.as_ref().map(|m| m.font.as_ref())
    }
}
