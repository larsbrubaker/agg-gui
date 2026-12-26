//! What [`TreeView`] says of itself to a screen reader, and what one can ask
//! of it; the vocabulary is in `access/node.rs`.
//!
//! The rows are parts of the tree, side by side, each saying how deep it is
//! and which of how many: the rows within a page of the viewport and the
//! cursor's row. However large the tree, an update tells of a few dozen, and a
//! reader stepping past the edge asks for the row to be scrolled into view,
//! which brings the next ones. The `TreeRow` widgets are folded into the tree.
//!
//! A row is known by the labels from its root down, and at each level by which
//! it is of how many siblings with that label. So it stays the same row when
//! others are added or removed, and when the app builds the tree anew. Nobody
//! can say which of two rows "Cube" is left when one goes, though, or which
//! came: whenever their number changes all of them, and what is below them,
//! are new rows, and a request for an old one is refused. The siblings of the
//! rows told, and of their ancestors, are read for that on each update: every
//! node once, at worst.
//!
//! `nodes` is public, and an app may change it after a layout. The rows and
//! their nesting are those of the last layout, what they say is read live, and
//! an index that is out of range by now is a row that is gone. An action finds
//! its row again among the rows as they are then, or is refused.
//!
//! A click is one press of the mouse: it selects the row, and opens or closes it
//! where `toggle_on_row_click` says so. On the selected row it does no more: the
//! platforms ask for a row to be deselected with a click too, which must not
//! open a file. Enter activates the row, for a reader's user as for everyone:
//! moving to a row puts the cursor there. Expanding by request is for Windows
//! alone, since AccessKit offers it on no other platform; on macOS and Linux,
//! where a click only selects, the user opens a row with the Right arrow.

use super::{FlatRow, ScrollAlign, TreeView, SCROLLBAR_W};
use crate::access::{
    AccessAction, AccessActionKind, AccessNode, AccessPosition, AccessRole, AccessVirtualChild,
};
use crate::geometry::Rect;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

/// A label's count, by label. The labels of all siblings are looked up, so
/// with a fast hash.
type LabelCounts<'a> = HashMap<&'a str, u32, foldhash::fast::FixedState>;

/// Which a node is of its siblings with the same label, and how many they are.
type Namesakes = HashMap<usize, (u32, u32)>;

/// A row a screen reader is told of.
struct ToldRow {
    key: u64,
    /// Its place among the display rows.
    index: usize,
    row: FlatRow,
}

impl TreeView {
    pub(super) fn describe_access(&self) -> AccessNode {
        let mut node = AccessNode::new(AccessRole::Tree).with_children_folded();
        let count = self.display_len();
        for ToldRow { key, index, row } in self.told_rows() {
            if self.cursor_node == Some(row.node_idx) {
                node.active_child = Some(key);
            }
            let width = (self.bounds.width - SCROLLBAR_W).max(0.0);
            let at = Rect::new(0.0, self.row_y(index), width, self.row_height);
            let described = self
                .describe_row(&row)
                .with_position(AccessPosition::new(index, count));
            node.virtual_children
                .push(AccessVirtualChild::new(key, at, described));
        }
        node
    }

    fn describe_row(&self, row: &FlatRow) -> AccessNode {
        let mut node = AccessNode::new(AccessRole::TreeItem)
            .with_level(row.depth as usize + 1)
            .with_action(AccessActionKind::Click)
            .with_action(AccessActionKind::Focus)
            .with_action(AccessActionKind::ScrollIntoView);
        let Some(from) = self.nodes.get(row.node_idx) else {
            return node;
        };
        node.name = Some(from.label.clone());
        node.selected = Some(from.is_selected);
        if row.has_children {
            node.expanded = Some(from.is_expanded);
            node = node.with_action(match from.is_expanded {
                true => AccessActionKind::Collapse,
                false => AccessActionKind::Expand,
            });
        }
        // A tip that only repeats the name, for when it is cut short, would be
        // read out twice.
        let tip = from.tooltip.as_deref();
        let tip = tip.filter(|tip| tip.trim() != from.label.trim());
        let more = [from.secondary_text.as_deref(), tip];
        let more: Vec<&str> = more
            .into_iter()
            .flatten()
            .filter(|text| !text.is_empty())
            .collect();
        node.description = (!more.is_empty()).then(|| more.join(", "));
        node
    }

    /// The rows to tell of, in display order: those within a page of the
    /// viewport, and the cursor's.
    fn told_rows(&self) -> Vec<ToldRow> {
        let dragged = self.drag_skip();
        let count = self.display_len();
        let (first, end) = self.rows_in_view();
        let page = end - first;
        let mut places: Vec<usize> =
            (first.saturating_sub(page)..end.saturating_add(page).min(count)).collect();
        let cursor = self
            .cursor_node
            .and_then(|node| self.flat.position_of(node))
            .filter(|&at| Some(at) != dragged)
            .map(|at| at - usize::from(dragged.is_some_and(|dragged| at > dragged)));
        if let Some(cursor) = cursor {
            if let Err(at) = places.binary_search(&cursor) {
                places.insert(at, cursor);
            }
        }
        let rows: Vec<(usize, FlatRow)> = places
            .into_iter()
            .filter_map(|index| {
                let flat = index + usize::from(dragged.is_some_and(|dragged| index >= dragged));
                let row = *self.flat.rows.get(flat)?;
                (row.node_idx < self.nodes.len()).then_some((index, row))
            })
            .collect();
        let nodes: Vec<usize> = rows.iter().map(|(_, row)| row.node_idx).collect();
        self.row_keys(&nodes)
            .into_iter()
            .zip(rows)
            .map(|(key, (index, row))| ToldRow { key, index, row })
            .collect()
    }

    /// The key of each of `nodes`.
    fn row_keys(&self, nodes: &[usize]) -> Vec<u64> {
        // The nodes and all above them, by parent: siblings are counted
        // together, in one pass.
        let mut namesakes = Namesakes::new();
        let mut families: HashMap<Option<usize>, Vec<usize>> = HashMap::new();
        for &node in nodes {
            let mut next = Some(node);
            while let Some(node) = next.filter(|node| !namesakes.contains_key(node)) {
                namesakes.insert(node, (0, 0));
                next = self.flat.siblings(node).0;
                families.entry(next).or_default().push(node);
            }
        }
        for family in families.values() {
            self.count_namesakes(family, &mut namesakes);
        }
        let mut keys = HashMap::new();
        nodes
            .iter()
            .map(|&node| self.row_key(node, &namesakes, &mut keys))
            .collect()
    }

    /// Fill in `namesakes` for `family`, all siblings.
    fn count_namesakes(&self, family: &[usize], namesakes: &mut Namesakes) {
        let label = |node: usize| self.nodes.get(node).map(|n| n.label.as_str());
        let mut counts = LabelCounts::default();
        counts.extend(family.iter().filter_map(|&node| Some((label(node)?, 0))));
        let siblings = family.first().map(|&node| self.flat.siblings(node).1);
        for &node in siblings.unwrap_or_default() {
            if let Some(count) = label(node).and_then(|label| counts.get_mut(label)) {
                if let Some((nth, _)) = namesakes.get_mut(&node) {
                    *nth = *count;
                }
                *count += 1;
            }
        }
        for node in family {
            let count = label(*node).and_then(|label| counts.get(label));
            if let (Some((_, of)), Some(count)) = (namesakes.get_mut(node), count) {
                *of = *count;
            }
        }
    }

    /// The key of `node`: its own label and namesakes on top of its parent's key.
    /// `keys` holds those worked out so far.
    fn row_key(&self, node: usize, namesakes: &Namesakes, keys: &mut HashMap<usize, u64>) -> u64 {
        // Up to the nearest node with a key, then down again.
        let mut path = Vec::new();
        let mut above = None;
        let mut next = Some(node);
        while let Some(node) = next {
            above = keys.get(&node).copied();
            if above.is_some() {
                break;
            }
            path.push(node);
            next = self.flat.siblings(node).0;
        }
        let mut key = above.unwrap_or_default();
        for node in path.into_iter().rev() {
            let mut hasher = DefaultHasher::new();
            key.hash(&mut hasher);
            self.nodes.get(node).map(|n| &n.label).hash(&mut hasher);
            namesakes.get(&node).hash(&mut hasher);
            key = hasher.finish();
            keys.insert(node, key);
        }
        key
    }

    /// Do `action` on the row with this key as the mouse and the keyboard do.
    pub(super) fn run_access_action(&mut self, action: &AccessAction, part: Option<u64>) -> bool {
        self.refresh_flat();
        let told = self.told_rows();
        let Some(row) = told.iter().find(|t| Some(t.key) == part).map(|t| t.row) else {
            return false;
        };
        let node = row.node_idx;
        let expanded = self.is_expanded(node);
        match action {
            AccessAction::Click => {
                if row.has_children && self.toggle_on_row_click {
                    self.toggle_expanded_by_user(node);
                }
                if self.set_single_selection(node) {
                    self.emit_selection_changed();
                }
            }
            AccessAction::Focus => {
                let at = self.flat.position_of(node);
                if at.is_some_and(|at| self.move_cursor_to(at)) {
                    self.emit_selection_changed();
                }
            }
            AccessAction::Expand if row.has_children && !expanded => {
                self.toggle_expanded_by_user(node);
            }
            AccessAction::Collapse if row.has_children && expanded => {
                self.collapse_with_cursor(node);
            }
            AccessAction::ScrollIntoView => {
                self.scroll_node_into_view(node, ScrollAlign::Minimal);
            }
            _ => return false,
        }
        true
    }

    /// Collapse `node`; a cursor hidden by that moves to it, as it does when
    /// the mouse collapses it, and the reader's focus with it.
    fn collapse_with_cursor(&mut self, node: usize) {
        let shown = |tree: &Self| {
            let cursor = tree.cursor_node?;
            tree.flat.position_of(cursor)
        };
        let was_shown = shown(self).is_some();
        self.toggle_expanded_by_user(node);
        self.refresh_flat();
        if was_shown && shown(self).is_none() && self.set_single_selection(node) {
            self.emit_selection_changed();
        }
    }
}
