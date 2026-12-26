//! What an open [`PopupMenu`] tells an assistive technology, and what it does
//! for one ([`access`](crate::access)). The menu is no widget: the widget that
//! owns it reports it as a part of itself, whatever that widget is.
//!
//! A host that says nothing else of itself needs two methods:
//!
//! ```ignore
//! fn access_node(&self) -> Option<AccessNode> {
//!     Some(self.menu.host_access_node(AccessRole::Group, current_viewport()))
//! }
//! fn perform_access_action(&mut self, action: &AccessAction, part: Option<u64>) -> bool {
//!     let response = self.menu.perform_access_action(action, part, current_viewport());
//!     let done = response.is_some();
//!     self.run_menu_response(response.unwrap_or(MenuResponse::None));
//!     done
//! }
//! ```
//!
//! A host with child widgets returns the node always, not only while the menu
//! is open: the ids of all that is inside it go by the nodes above them, and a
//! node that came and went would give every one a new id each time. The role is
//! [`AccessRole::Unknown`] for a host that takes the focus, as it is reported
//! when it says nothing, else [`AccessRole::Group`].
//!
//! `run_menu_response` is what the host does with the response to an event, so
//! a row chosen here does exactly what a click on it does. One that has a node
//! of its own adds [`access_menu`](PopupMenu::access_menu) to it and names
//! [`access_active_part`](PopupMenu::access_active_part) as its active child.
//! It must also answer `has_active_modal` while the menu is open
//! (`popup_local.rs`): the highlighted row is then what a client hears as
//! focused, though the app's focus stays where it was.
//!
//! - The menu holds its rows, and a row the submenu it has open. Separators
//!   are not reported. A row scrolled out of its panel is, where it would be.
//! - A part's key is a hash of its place, its label and its action, and of the
//!   same of the rows it was opened from. Rows replaced under an open menu get
//!   new keys unless they say and do the same, so an action meant for one that
//!   is gone finds no row and is refused.
//! - A row that hosts a widget is reported as that widget describes itself, and
//!   passes actions on to it. The widgets inside it, and the parts it draws, are
//!   not reported.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use crate::access::{
    AccessAction, AccessActionKind, AccessNode, AccessPopup, AccessRole, AccessVirtualChild,
};
use crate::geometry::Size;
use crate::platform::{current_platform, Platform};
use crate::widgets::access_toggled;

use super::super::geometry::{item_at, item_at_path, PopupLayout};
use super::super::model::{MenuEntry, MenuItem, MenuSelection};
use super::super::row_widgets::text_row;
use super::super::state::MenuResponse;
use super::super::style::ShortcutFormat;
use super::PopupMenu;

impl PopupMenu {
    /// The node of a host widget that says nothing else of itself: one of
    /// `role`, holding the menu while it is open. A host with child widgets
    /// returns it always, so they keep their ids as the menu comes and goes
    /// (see the file's header).
    pub fn host_access_node(&self, role: AccessRole, viewport: Size) -> AccessNode {
        let node = AccessNode::new(role);
        match self.access_menu(None, viewport) {
            Some(menu) => node
                .with_virtual_child(menu)
                .with_active_child(self.access_active_part()),
            None => node,
        }
    }

    /// The open menu with its rows and open submenus, called `name` if given;
    /// `None` while it is closed. Bounds are in the host widget's local space,
    /// right from the first paint after the menu opened. `viewport` is the one
    /// the popup is laid out against (`current_viewport()` for an overlay
    /// popup).
    pub fn access_menu(&self, name: Option<&str>, viewport: Size) -> Option<AccessVirtualChild> {
        self.describe_level(&self.state.layouts(&self.items, viewport), name)
    }

    /// The key of the part the menu's keys act on: the highlighted row, else
    /// the text entry that is typed into, unless a submenu is open, else the
    /// deepest open menu. `None` while the menu is closed.
    pub fn access_active_part(&self) -> Option<u64> {
        if !self.is_open() {
            return None;
        }
        // A row that shows nothing is not reported, nor one the highlight was
        // left on when its level closed.
        let is_reported = |path: &[usize]| self.describe_row(path).is_some();
        let highlighted = self.state.hover_path.as_deref().filter(|path| {
            path.split_last()
                .is_some_and(|(_, level)| self.state.open_path.starts_with(level))
                && is_reported(path)
        });
        if let Some(path) = highlighted {
            return Some(self.row_key(path));
        }
        // The pointer leaving the rows takes the highlight, not the typing.
        let typed_into = text_row(&self.items)
            .map(|(index, _)| [index])
            .filter(|_| self.state.open_path.is_empty() && self.text_entry_focused())
            .filter(|path| is_reported(path));
        Some(match typed_into {
            Some(path) => self.row_key(&path),
            None => self.menu_key(&self.state.open_path),
        })
    }

    /// Do `action` on the part with the key `part`. The host then does with
    /// the response what it does after an event; `None` when the menu is
    /// closed, the key is none of its rows, or nothing was done.
    pub fn perform_access_action(
        &mut self,
        action: &AccessAction,
        part: Option<u64>,
        viewport: Size,
    ) -> Option<MenuResponse> {
        let path = self.shown_row(part?)?;
        let item = item_at_path(&self.items, &path)?;
        let hosted = item.widget_row;
        let open_before = self.state.open_path.clone();
        let response = match action {
            AccessAction::ScrollIntoView => {
                self.state.reveal_row(&self.items, &path, viewport);
                MenuResponse::None
            }
            AccessAction::Focus => {
                if !can_be_highlighted(item) {
                    return None;
                }
                self.state.highlight_row(&path);
                self.state.reveal_row(&self.items, &path, viewport);
                MenuResponse::None
            }
            _ => match (hosted, action) {
                (Some(row), _) => self
                    .row_widgets
                    .perform_access_action(row.id, action)
                    .then_some(MenuResponse::None)?,
                (None, AccessAction::Click) => self.state.click_row(&mut self.items, &path)?,
                (None, AccessAction::Expand) => self
                    .state
                    .open_submenu(&self.items, &path)
                    .then_some(MenuResponse::None)?,
                (None, AccessAction::Collapse) => self
                    .state
                    .close_submenu(&path)
                    .then_some(MenuResponse::None)?,
                _ => return None,
            },
        };
        // A button held since the menu opened still chooses where it is let
        // go, unless this chose a row or changed which menus are open.
        if *action == AccessAction::Click || self.state.open_path != open_before {
            self.state.forget_press();
        }
        self.sync_row_focus();
        Some(response)
    }

    /// The first of `levels` as a menu called `name`, the next one below the
    /// row it hangs from.
    fn describe_level(
        &self,
        levels: &[PopupLayout],
        name: Option<&str>,
    ) -> Option<AccessVirtualChild> {
        let (layout, deeper) = levels.split_first()?;
        let mut menu = AccessNode::new(AccessRole::Menu);
        menu.name = name.map(str::to_owned);
        for (path, item, rect) in self.rows_of(layout) {
            let Some(mut row) = self.describe_row(&path) else {
                continue;
            };
            // The widget says where its text is in its own space.
            let origin = item
                .widget_row
                .and_then(|hosted| self.row_widgets.origin_in(hosted.id, rect));
            if let (Some(text), Some(origin)) = (&mut row.text, origin) {
                text.offset.x += origin.x;
                text.offset.y += origin.y;
            }
            if deeper.first().is_some_and(|sub| sub.path_prefix == path) {
                row.virtual_children
                    .extend(self.describe_level(deeper, Some(&item.label)));
            }
            menu = menu.with_virtual_child(AccessVirtualChild::new(self.row_key(&path), rect, row));
        }
        let key = self.menu_key(&layout.path_prefix);
        Some(AccessVirtualChild::new(
            key,
            self.to_host(layout.rect),
            menu,
        ))
    }

    /// The row at `path`, without its open submenu; `None` for a separator and
    /// for a hosted widget that is nothing to a client.
    fn describe_row(&self, path: &[usize]) -> Option<AccessNode> {
        let item = item_at_path(&self.items, path)?;
        let mut node = match item.widget_row {
            Some(row) => self.row_widgets.access_node(row.id, row.keyboard_focus)?,
            None => self.describe_item(item, self.state.open_path.starts_with(path)),
        };
        // The highlight, and not the widget's own focus, is what moves here.
        node.actions.retain(|a| *a != AccessActionKind::Focus);
        if can_be_highlighted(item) {
            node = node.with_action(AccessActionKind::Focus);
        }
        Some(node.with_action(AccessActionKind::ScrollIntoView))
    }

    fn describe_item(&self, item: &MenuItem, open: bool) -> AccessNode {
        let (role, toggled) = match item.selection {
            MenuSelection::None => (AccessRole::MenuItem, None),
            MenuSelection::Check { selected } => (AccessRole::MenuItemCheckBox, Some(selected)),
            MenuSelection::Radio { selected } => (AccessRole::MenuItemRadio, Some(selected)),
        };
        let mut node = AccessNode::new(role)
            .with_name(item.label.as_str())
            .with_disabled(!item.enabled);
        node.toggled = toggled.map(access_toggled);
        node.description = item.description.clone().or_else(|| item.tooltip.clone());
        node.shortcut = self.shortcut_shown(item);
        if item.has_submenu() {
            node = node
                .with_popup(AccessPopup::Menu)
                .with_expanded(open)
                .with_action(AccessActionKind::Click)
                .with_action(match open {
                    true => AccessActionKind::Collapse,
                    false => AccessActionKind::Expand,
                });
        } else if item.action.is_some() {
            node = node.with_action(AccessActionKind::Click);
        }
        node
    }

    /// The shortcut as the menu draws it (`labels.rs`). Before the menu's font
    /// is known, as a font with every symbol would show it.
    fn shortcut_shown(&self, item: &MenuItem) -> Option<String> {
        let (platform, format) = (current_platform(), self.style.shortcut_format);
        match (self.state.painted_font(), format) {
            (Some(font), _) => item.shortcut_text_formatted(platform, font, format),
            (None, ShortcutFormat::Platform) => item.shortcut_text_for(platform),
            (None, ShortcutFormat::Plain) => item.shortcut_text_for(Platform::Other),
        }
    }

    /// The path of the row on show whose key is `key` now.
    fn shown_row(&self, key: u64) -> Option<Vec<usize>> {
        if !self.is_open() {
            return None;
        }
        let open_path = &self.state.open_path;
        (0..=open_path.len()).find_map(|depth| {
            let level = &open_path[..depth];
            let rows: &[MenuEntry] = match depth {
                0 => &self.items,
                _ => &item_at_path(&self.items, level)?.submenu,
            };
            (0..rows.len())
                .filter(|&index| item_at(rows, index).is_some())
                .map(|index| [level, &[index]].concat())
                .find(|path| self.row_key(path) == key)
        })
    }

    fn row_key(&self, path: &[usize]) -> u64 {
        self.key("row", path)
    }

    /// The key of the menu the row at `prefix` opened; of the whole menu for
    /// an empty one.
    fn menu_key(&self, prefix: &[usize]) -> u64 {
        self.key("menu", prefix)
    }

    fn key(&self, part: &str, path: &[usize]) -> u64 {
        let mut hasher = DefaultHasher::new();
        part.hash(&mut hasher);
        let mut items = self.items.as_slice();
        for &index in path {
            index.hash(&mut hasher);
            let Some(item) = item_at(items, index) else {
                break;
            };
            item.label.hash(&mut hasher);
            item.action.hash(&mut hasher);
            item.has_submenu().hash(&mut hasher);
            let widget = item.widget_row;
            widget
                .map(|row| (row.id, self.row_widgets.identity(row.id)))
                .hash(&mut hasher);
            items = &item.submenu;
        }
        hasher.finish()
    }
}

/// Up and Down can bring the highlight to `item`.
fn can_be_highlighted(item: &MenuItem) -> bool {
    item.enabled && item.widget_row.is_none_or(|row| row.keyboard_focus)
}
