//! What an open caret suggestion list says to a screen reader, and what one
//! can ask of it, shared by the editors that show the list; the vocabulary is
//! in `access/node.rs`.
//!
//! The list is drawn by its editor, so it is a part of the editor's node: a
//! list box, and below it the rows in view, each told its place among all of
//! them. A list that is closed says nothing.
//!
//! The keyboard is the editor's while the list shows, and so is the focus a
//! screen reader is told of, or it would stop reading what is typed. Only once
//! the user has gone to a row (`State::on_row`: an arrow key, or the client's
//! own request) is that row the editor's active part. The next edit or caret
//! move asks the provider again, and that gives the focus back to the text; so
//! does a client's request on the text itself.
//!
//! While the focus is on the text, the user still has to hear which row the
//! accepting key would take. So the list is then called by the highlighted row
//! and is `live`: that is spoken as the list opens and as another row takes the
//! place, and not again while the words stay the same. The list says it, and
//! not the row, as a row that was there before is not spoken on Linux when it
//! becomes live; nor is there a part for it that a user would come upon.
//!
//! No row is told as selected: the highlight is where the keys are, and not a
//! choice. Windows would neither select nor invoke a row that is selected
//! already, so the first one could not be picked.
//!
//! A row is known by what it shows and inserts, and by which it is of how many
//! alike, so a list replaced behind the reader's back is not taken for the old
//! one, and a row that stays while the user types stays the same part.

use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use super::{State, SuggestKey, TextSuggestion, TextSuggestionController};
use crate::access::{
    clean, AccessAction, AccessActionKind, AccessNode, AccessPopup, AccessPosition, AccessRole,
    AccessVirtualChild,
};

/// The key of the open list, among the hashes that are its rows' keys.
const LIST: u64 = 0;

impl TextSuggestionController {
    /// `node`, the editor's own, with the open list as a part of it.
    pub(crate) fn describe_access(&self, mut node: AccessNode) -> AccessNode {
        let st = self.state.borrow();
        if !st.is_open {
            return node;
        }
        let count = st.suggestions.suggestions.len();
        let mut list = AccessNode::new(AccessRole::ListBox);
        for (i, key) in st.rows_in_view() {
            let (Some(row), Some(at)) = (st.suggestions.suggestions.get(i), st.row_bounds_local(i))
            else {
                continue;
            };
            let mut option = AccessNode::new(AccessRole::ListBoxOption)
                .with_name(row.label.as_str())
                .with_position(AccessPosition::new(i, count))
                .with_action(AccessActionKind::Click)
                .with_action(AccessActionKind::Focus)
                .with_action(AccessActionKind::ScrollIntoView);
            option.description = row.detail.clone();
            list = list.with_virtual_child(AccessVirtualChild::new(key, at, option));
            if st.on_row && i == st.highlight {
                node.active_child = Some(key);
            }
        }
        // On a row the focus says it already.
        let next = st.suggestions.suggestions.get(st.highlight);
        if let Some(row) = next.filter(|_| !st.on_row) {
            // Only what has words, or a comma is left over.
            let parts = [Some(&row.label), row.detail.as_ref()]
                .into_iter()
                .flatten();
            let parts: Vec<_> = parts.filter_map(|part| clean(part)).collect();
            list.name = Some(parts.join(", "));
            list.live = true;
        }
        node.with_popup(AccessPopup::ListBox)
            .with_expanded(true)
            .with_action(AccessActionKind::Collapse)
            .with_virtual_child(AccessVirtualChild::new(LIST, st.rect, list))
    }

    /// A client did something to the text, so the focus it is told of is there
    /// again, even where nothing changed and the provider is not asked.
    pub(crate) fn back_to_text(&self) {
        self.state.borrow_mut().on_row = false;
    }

    /// Do `action`, asked of the editor or of its part `part`, as far as it is
    /// the list's, and answer as for a key: the editor accepts the row or
    /// places the list again. [`SuggestKey::Pass`] is not the list's to do,
    /// which for a part means that it is not a row in view (any more).
    pub(crate) fn access_action(&self, action: &AccessAction, part: Option<u64>) -> SuggestKey {
        let mut st = self.state.borrow_mut();
        if !st.is_open {
            return SuggestKey::Pass;
        }
        let Some(part) = part else {
            return match action {
                AccessAction::Collapse => {
                    st.close();
                    SuggestKey::Closed
                }
                AccessAction::Focus => {
                    st.on_row = false;
                    SuggestKey::Moved
                }
                _ => SuggestKey::Pass,
            };
        };
        let row = st.rows_in_view().into_iter().find(|(_, key)| *key == part);
        let Some((row, _)) = row else {
            return SuggestKey::Pass;
        };
        match action {
            AccessAction::Click => SuggestKey::Accept(row),
            AccessAction::Focus => {
                st.highlight = row;
                st.on_row = true;
                SuggestKey::Moved
            }
            // Only rows in view are told of.
            AccessAction::ScrollIntoView => SuggestKey::Moved,
            _ => SuggestKey::Pass,
        }
    }
}

impl State {
    /// The rows in view, each with its key.
    fn rows_in_view(&self) -> Vec<(usize, u64)> {
        let rows = &self.suggestions.suggestions;
        let shown = |row: &TextSuggestion| {
            let mut hasher = DefaultHasher::new();
            (&row.label, &row.insert_text, row.caret_offset).hash(&mut hasher);
            hasher.finish()
        };
        let hashes: Vec<u64> = rows.iter().map(shown).collect();
        let mut alike: HashMap<u64, (u32, u32)> = HashMap::with_capacity(rows.len());
        for hash in &hashes {
            alike.entry(*hash).or_default().1 += 1;
        }
        let keyed = hashes.into_iter().enumerate().map(|(i, hash)| {
            let (nth, of) = alike.entry(hash).or_default();
            let mut hasher = DefaultHasher::new();
            (hash, *nth, *of).hash(&mut hasher);
            *nth += 1;
            (i, hasher.finish())
        });
        keyed
            .skip(self.first_visible_row)
            .take(self.visible_row_count())
            .collect()
    }
}
