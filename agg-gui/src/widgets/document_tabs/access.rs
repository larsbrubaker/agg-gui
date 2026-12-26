//! What [`super::DocumentTabs`] says of itself to a screen reader, and the
//! tab or button one presses. The vocabulary is in `access/node.rs`.
//!
//! The strip is a tab list, which bears the name the app gives it. Each tab is
//! followed by a "Close" button for it, beside it and not inside, since a tab
//! is one thing to press; the + button comes last. While the context menu is
//! open only that is told (`document_tabs/menu.rs`).
//!
//! - The tabs are read from the provider at each walk, so an action asked of a
//!   tab the app has closed or renamed since is refused though no layout has
//!   run. A tab not laid out yet is told at the end of the strip.
//! - A part is known by its document's id: it stays the same as the tab moves
//!   and as others close. Of two tabs with one id nobody can say which was
//!   meant, so nothing is done to either.
//! - Unsaved, missing and preview are part of the name. Of what a platform is
//!   given only the name is always spoken: a description comes after a pause,
//!   or not at all, as the user has it set. The tooltip is the description, when
//!   it says more than the title.
//! - Those words and "Close" are the only ones the strip says itself;
//!   [`DocumentTabs::with_access_names`] replaces them.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use crate::access::{
    AccessAction, AccessActionKind, AccessNode, AccessPosition, AccessRole, AccessVirtualChild,
};
use crate::geometry::Rect;

use super::{DocumentTab, DocumentTabs, DocumentTabsEvent};

type TabNaming = Box<dyn Fn(&DocumentTab) -> String>;

/// How the strip calls a tab and its close button.
pub(super) struct Names {
    tab: TabNaming,
    close: TabNaming,
}

impl Default for Names {
    fn default() -> Self {
        Self {
            tab: Box::new(|tab| {
                let states = [
                    (tab.dirty, ", unsaved"),
                    (tab.missing, ", file missing"),
                    (tab.preview, ", preview"),
                ];
                let on = states.iter().filter(|(on, _)| *on);
                let words: String = on.map(|(_, word)| *word).collect();
                format!("{}{words}", tab.title)
            }),
            close: Box::new(|tab| format!("Close {}", tab.title)),
        }
    }
}

/// A part of the strip.
#[derive(Hash)]
enum Part {
    Tab(u64),
    Close(u64),
    New,
}

impl Part {
    /// Its key as a virtual child. Document ids can be any number, so they
    /// leave none free to tell a tab from its button by.
    fn key(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.hash(&mut hasher);
        hasher.finish()
    }
}

impl DocumentTabs {
    /// What a screen reader calls a tab and its close button, for an app in
    /// another language than English. By default they are "notes.txt, unsaved"
    /// (or "file missing", or "preview") and "Close notes.txt".
    ///
    /// `tab` must say which of [`dirty`](DocumentTab::dirty),
    /// [`missing`](DocumentTab::missing) and [`preview`](DocumentTab::preview)
    /// are on: nothing else tells the user. The + button is called by
    /// [`with_new_tab_tooltip`](Self::with_new_tab_tooltip).
    ///
    /// ```
    /// # use std::sync::Arc;
    /// # use agg_gui::{fonts::standard_ui_font, DocumentTab, DocumentTabs};
    /// # let font = Arc::new(standard_ui_font());
    /// let strip = DocumentTabs::new(font, || vec![DocumentTab::new(1, "a.txt")], |_| {})
    ///     .with_new_tab_tooltip("Neuer Tab")
    ///     .with_access_names(
    ///         |tab| {
    ///             let mut name = tab.title.clone();
    ///             for (on, word) in [
    ///                 (tab.dirty, ", nicht gespeichert"),
    ///                 (tab.missing, ", Datei fehlt"),
    ///                 (tab.preview, ", Vorschau"),
    ///             ] {
    ///                 name.push_str(if on { word } else { "" });
    ///             }
    ///             name
    ///         },
    ///         |tab| format!("{} schließen", tab.title),
    ///     );
    /// ```
    pub fn with_access_names(
        mut self,
        tab: impl Fn(&DocumentTab) -> String + 'static,
        close: impl Fn(&DocumentTab) -> String + 'static,
    ) -> Self {
        self.access_names = Names {
            tab: Box::new(tab),
            close: Box::new(close),
        };
        self
    }

    pub(super) fn describe_access(&self) -> AccessNode {
        if let Some(node) = self.menu_access_node(AccessRole::TabList) {
            return node;
        }
        let tabs = (self.provider)();
        let count = tabs.len();
        let button = |name: String| {
            AccessNode::new(AccessRole::Button)
                .with_name(name)
                .with_action(AccessActionKind::Click)
        };
        let mut node = AccessNode::new(AccessRole::TabList);
        for (index, tab) in tabs.iter().enumerate() {
            let (at, close_at) = self.places_of(index, tab.id);
            let mut told = AccessNode::new(AccessRole::Tab)
                .with_name((self.access_names.tab)(tab))
                .with_selected(tab.active)
                .with_position(AccessPosition::new(index, count))
                .with_action(AccessActionKind::Click);
            if tab.tooltip != tab.title {
                told.description = Some(tab.tooltip.clone());
            }
            let close = button((self.access_names.close)(tab));
            node = node
                .with_virtual_child(AccessVirtualChild::new(Part::Tab(tab.id).key(), at, told))
                .with_virtual_child(AccessVirtualChild::new(
                    Part::Close(tab.id).key(),
                    close_at,
                    close,
                ));
        }
        if self.new_button {
            node = node.with_virtual_child(AccessVirtualChild::new(
                Part::New.key(),
                self.plus_rect(),
                button(self.new_tab_tooltip.clone()),
            ));
        }
        node
    }

    /// Where the tab `id` and its close button are, as laid out. `index` is its
    /// place in the provider's list, mostly the one it was laid out at.
    fn places_of(&self, index: usize, id: u64) -> (Rect, Rect) {
        let laid_out = match self.id_at(index) == Some(id) {
            true => Some(index),
            false => self.tabs.iter().position(|t| t.id == id),
        };
        laid_out
            .and_then(|at| Some((self.tab_rect(at)?, self.close_rect(at)?)))
            .unwrap_or_else(|| {
                let end = Rect::new(self.tabs_w - self.scroll_x, 0.0, 0.0, self.bounds.height);
                (end, end)
            })
    }

    /// Press the part `part`, as a click does; an open menu's row while there
    /// is one.
    pub(super) fn run_access_action(&mut self, action: &AccessAction, part: Option<u64>) -> bool {
        if self.menu.is_some() {
            return self.menu_access_action(action, part);
        }
        let Some(part) = part.filter(|_| *action == AccessAction::Click) else {
            return false;
        };
        if self.new_button && part == Part::New.key() {
            self.emit(DocumentTabsEvent::New);
            return true;
        }
        let tabs = (self.provider)();
        let mut events = tabs.iter().enumerate().filter_map(|(index, tab)| {
            let id = tab.id;
            if part == Part::Tab(id).key() {
                Some(DocumentTabsEvent::Activate { index, id })
            } else if part == Part::Close(id).key() {
                Some(DocumentTabsEvent::Close { index, id })
            } else {
                None
            }
        });
        let (Some(event), None) = (events.next(), events.next()) else {
            return false;
        };
        self.emit(event);
        true
    }
}
