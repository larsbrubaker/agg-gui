//! Menu rows as named automation targets: [`PopupMenu::named_row_targets`]
//! reports each row on show of an open popup (every open level) whose name
//! matches, so a host widget can hand them out through
//! [`Widget::find_named_targets`](crate::Widget::find_named_targets) and GUI
//! automation can click a row by name.
//!
//! A row's name is agg-sharp's: the item's own automation name when it has one
//! (`MenuItemModel.AutomationName`, set as the row's `Name` by
//! `MenuModelPopupBuilder`), else `PopupMenu.CreateMenuItem` and
//! `CreateSubMenu`'s `"{Text} Menu Item"` (`Gui/Menu/PopupMenu.cs`).
//! Separators and widget rows (whose hosted widget is the clickable thing)
//! are not reported. A scrolled panel's rows are cut to the panel, and rows
//! scrolled wholly out of it are left out.
//!
//! [`MenuBar`](super::MenuBar) reports its open menu's rows this way; a widget
//! that hosts its own [`PopupMenu`] (`popup_local.rs`) does the same from its
//! `find_named_targets`.

use crate::geometry::{Rect, Size};
use crate::NamedTarget;

use super::super::geometry::{item_at_path, PopupLayout};
use super::super::model::MenuItem;
use super::PopupMenu;

/// The automation name of a menu row: its
/// [`automation_name`](MenuItem::automation_name) when set (C#
/// `MenuItemModel.AutomationName`), else C#'s `"{Text} Menu Item"`.
pub fn menu_row_name(item: &MenuItem) -> String {
    match &item.automation_name {
        Some(name) => name.clone(),
        None => format!("{} Menu Item", item.label),
    }
}

impl PopupMenu {
    /// Push a [`NamedTarget`] for every row on show named `name` onto
    /// `out`, in the host widget's local space (the popup's space less its
    /// [`root_origin`](Self::root_origin)). `viewport` is the one the popup
    /// is laid out against (`current_viewport()` for an overlay popup). The
    /// target carries the row's enabled flag and its item path
    /// (`Vec<usize>`) as its object. Nothing while the popup is closed.
    pub fn named_row_targets(&self, name: &str, viewport: Size, out: &mut Vec<NamedTarget>) {
        for layout in self.state.layouts(&self.items, viewport) {
            let panel = self.to_host(layout.rect);
            for (path, item, row) in self.rows_of(&layout) {
                if item.widget_row.is_some() || menu_row_name(item) != name {
                    continue;
                }
                let bottom = row.y.max(panel.y);
                let top = (row.y + row.height).min(panel.y + panel.height);
                if top <= bottom {
                    continue;
                }
                let rect = Rect::new(row.x, bottom, row.width, top - bottom);
                out.push(
                    NamedTarget::new(rect)
                        .with_enabled(item.enabled)
                        .with_object(std::rc::Rc::new(path)),
                );
            }
        }
    }

    /// The rows of the open level `layout`, separators left out: each one's
    /// path, its item, and where it is in the host widget's local space, not
    /// cut to a panel that scrolls. `popup_access.rs` reports the same rows.
    pub(super) fn rows_of<'a>(
        &'a self,
        layout: &'a PopupLayout,
    ) -> impl Iterator<Item = (Vec<usize>, &'a MenuItem, Rect)> + 'a {
        layout.rows.iter().filter_map(|row| {
            let mut path = layout.path_prefix.clone();
            path.push(row.item_index?);
            let item = item_at_path(&self.items, &path)?;
            Some((path, item, self.to_host(row.rect)))
        })
    }

    /// `rect` of the popup's space in the host widget's local space.
    pub(super) fn to_host(&self, rect: Rect) -> Rect {
        let origin = self.root_origin();
        Rect::new(
            rect.x - origin.x,
            rect.y - origin.y,
            rect.width,
            rect.height,
        )
    }
}
