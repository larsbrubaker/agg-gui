//! [`AccessTree`]: the reported nodes numbered, and what of them changed.
//!
//! A screen reader holds on to ids: the node it is reading must keep its id
//! from one update to the next, though apps rebuild whole lists after a small
//! change. So each update matches the walk's nodes to the last ones, among the
//! children of the same reported parent, and carries the ids over
//! (`access/matching.rs` says by what). A match can be less than sure
//! ([`Doubt`]): good enough to keep the reader's place, not to act on, so
//! [`AccessTree::perform`] refuses such a node until the next update. A node
//! that can be operated gets no id by a mere guess: the client may see no
//! difference between one "Delete" button and the next, and would go on
//! asking for the old one.
//! What matches nothing gets a new id, and an id that is gone is never used
//! again.

use super::matching::{carry_over, Candidate, Strength, What};
use super::node::{AccessAction, AccessActionKind, AccessNode, AccessNodeId};
use super::walk::{walk, Source};
use crate::geometry::Rect;
use crate::App;
use std::collections::HashMap;
use std::rc::Rc;

/// The window's id, the same in every tree.
const ROOT: AccessNodeId = AccessNodeId(1);

/// One node as a client is told of it.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct AccessSnapshotNode {
    pub id: AccessNodeId,
    /// What it is, resolved (see [`AccessNode`]).
    pub node: AccessNode,
    /// Its children in reading order.
    pub children: Vec<AccessNodeId>,
    /// How many items it holds, when those reported say so by their
    /// [`position`](AccessNode::position) and agree.
    pub item_count: Option<usize>,
    /// It can take the keyboard focus.
    pub focusable: bool,
    /// Where it is, in physical pixels from the window's top-left corner, y
    /// down (`y` is the top edge). Not clipped: something scrolled out of view
    /// lies outside its scroll area.
    pub bounds: Rect,
}

/// What changed since the last update, or everything ([`AccessTree::full`]).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct AccessUpdate {
    /// The new and changed nodes, parents before children. A node whose
    /// children changed is among them; one that is gone is only missing from
    /// its parent's children.
    pub nodes: Vec<AccessSnapshotNode>,
    /// The window's node.
    pub root: AccessNodeId,
    /// The focused node; the root when nothing has the focus.
    pub focus: AccessNodeId,
    /// `focus` is not the one last told.
    pub focus_changed: bool,
}

impl AccessUpdate {
    /// There is nothing to tell a client.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty() && !self.focus_changed
    }
}

/// An [`App`]'s accessibility tree, kept by its shell while a client listens
/// (see the module docs of [`access`](crate::access)).
pub struct AccessTree {
    next_id: u64,
    title: String,
    /// The last walk's nodes, numbered. A walk made to perform an action moves
    /// them past what the client was told.
    live: Vec<Live>,
    /// The focused node of the last walk.
    focus: AccessNodeId,
    /// What the client was told.
    told: HashMap<AccessNodeId, Rc<AccessSnapshotNode>>,
    /// The focus the client was told; `None` before the first update.
    told_focus: Option<AccessNodeId>,
}

/// A numbered node of the last walk.
struct Live {
    node: Rc<AccessSnapshotNode>,
    /// Its children's places in [`AccessTree::live`].
    children: Vec<usize>,
    source: Source,
    /// Whether it is what the client was told of under its id.
    doubt: Doubt,
}

/// How far a node, or one it hangs from, may be another thing than the one the
/// client was told of under its id at the last update.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Doubt {
    Sure,
    /// Known only by its name ([`Strength::Named`]).
    Likely,
    /// The best guess ([`Strength::Weak`]).
    Guess,
}

impl Default for AccessTree {
    fn default() -> Self {
        Self::new()
    }
}

impl AccessTree {
    pub fn new() -> Self {
        Self {
            next_id: ROOT.0 + 1,
            title: String::new(),
            live: Vec::new(),
            focus: ROOT,
            told: HashMap::new(),
            told_focus: None,
        }
    }

    /// Bring the tree up to date with `app` and return what changed. The first
    /// update holds every node. Call after [`App::paint`]: layout places the
    /// widgets, and painting moves them on with the on-screen keyboard's slide.
    pub fn update(&mut self, app: &App, window_title: &str) -> AccessUpdate {
        if self.title != window_title {
            self.title = window_title.to_owned();
        }
        self.sync(app);
        let mut nodes = Vec::new();
        let mut told = HashMap::with_capacity(self.live.len());
        for live in &mut self.live {
            live.doubt = Doubt::Sure;
            let id = live.node.id;
            if self.told.get(&id) != Some(&live.node) {
                nodes.push(AccessSnapshotNode::clone(&live.node));
            }
            told.insert(id, Rc::clone(&live.node));
        }
        self.told = told;
        let focus_changed = self.told_focus.replace(self.focus) != Some(self.focus);
        AccessUpdate {
            nodes,
            root: ROOT,
            focus: self.focus,
            focus_changed,
        }
    }

    /// Every node as of the last [`update`](Self::update), for a client that
    /// connects or connects again: call `update` first to have it current.
    /// `None` before the first update.
    pub fn full(&self) -> Option<AccessUpdate> {
        let focus = self.told_focus?;
        let mut nodes = Vec::with_capacity(self.told.len());
        let mut next = vec![ROOT];
        while let Some(id) = next.pop() {
            if let Some(node) = self.told.get(&id) {
                next.extend(node.children.iter().rev());
                nodes.push(AccessSnapshotNode::clone(node));
            }
        }
        Some(AccessUpdate {
            nodes,
            root: ROOT,
            focus,
            focus_changed: true,
        })
    }

    /// The node `id` as of the last [`update`](Self::update).
    pub fn node(&self, id: AccessNodeId) -> Option<&AccessSnapshotNode> {
        self.told.get(&id).map(Rc::as_ref)
    }

    /// Do `action` on the node `id` for the user of a client. Returns whether
    /// it was done.
    ///
    /// The widgets may have changed since the client was told of them, so the
    /// tree is walked again first. The node must still be there, offer the
    /// action (a disabled one offers none), bear the name the client was told,
    /// and be known to be the same thing. A widget rebuilt since the last
    /// update is that only by its `Widget::id`: the "Delete" button standing
    /// there now may delete something else, so the client has to hear of what
    /// is around it first. Refused too is anything behind an active modal.
    pub fn perform(&mut self, app: &mut App, id: AccessNodeId, action: &AccessAction) -> bool {
        let Some(told) = self.told.get(&id).cloned() else {
            return false;
        };
        if matches!(action, AccessAction::SetValue(value) if !value.is_finite()) {
            return false;
        }
        app.begin_access_action();
        self.sync(app);
        let Some(live) = self.live.iter().find(|live| live.node.id == id) else {
            return false;
        };
        let now = &live.node.node;
        if live.doubt != Doubt::Sure
            || now.name != told.node.name
            || !now.actions.contains(&action.kind())
        {
            return false;
        }
        match &live.source {
            Source::Window => false,
            Source::Widget { path, .. } => app.run_access_action(path, None, action),
            Source::Virtual { path, key } => app.run_access_action(path, Some(*key), action),
        }
    }

    /// Walk `app` and number the result, carrying ids over from the last walk.
    fn sync(&mut self, app: &App) {
        let walked = walk(app, &self.title);
        let mut nodes = walked.nodes;
        nodes[0].node.id = ROOT;
        // The nodes come parents first, so each has its id before its children
        // are matched.
        let old_places: HashMap<AccessNodeId, usize> = self
            .live
            .iter()
            .enumerate()
            .map(|(place, live)| (live.node.id, place))
            .collect();
        let mut doubts = vec![Doubt::Sure; nodes.len()];
        for place in 0..nodes.len() {
            let children = std::mem::take(&mut nodes[place].children);
            if children.is_empty() {
                continue;
            }
            let old_children: &[usize] = old_places
                .get(&nodes[place].node.id)
                .map_or(&[], |&at| &self.live[at].children);
            let old: Vec<Candidate<'_>> = old_children
                .iter()
                .map(|&at| candidate(&self.live[at].node, &self.live[at].source))
                .collect();
            let new: Vec<Candidate<'_>> = children
                .iter()
                .map(|&at| candidate(&nodes[at].node, &nodes[at].source))
                .collect();
            let carries = carry_over(&old, &new);
            let mut ids = Vec::with_capacity(children.len());
            for (&at, carry) in children.iter().zip(carries) {
                let kept = carry.and_then(|carry| {
                    let old = &self.live[old_children[carry.old]];
                    let doubt = match carry.strength {
                        Strength::Same => Doubt::Sure,
                        Strength::InParent => doubts[place],
                        Strength::Named => doubts[place].max(Doubt::Likely),
                        Strength::Weak => Doubt::Guess,
                    };
                    let doubt = doubt.max(old.doubt);
                    let operable = can_be_operated(&old.node) || can_be_operated(&nodes[at].node);
                    (doubt < Doubt::Guess || !operable).then_some((old.node.id, doubt))
                });
                let (id, doubt) = kept.unwrap_or_else(|| {
                    self.next_id += 1;
                    (AccessNodeId(self.next_id - 1), Doubt::Sure)
                });
                doubts[at] = doubt;
                nodes[at].node.id = id;
                ids.push(id);
            }
            nodes[place].children = children;
            nodes[place].node.children = ids;
        }
        self.focus = nodes[walked.focus].node.id;
        self.live = nodes
            .into_iter()
            .zip(doubts)
            .map(|(reported, doubt)| Live {
                node: Rc::new(reported.node),
                children: reported.children,
                source: reported.source,
                doubt,
            })
            .collect();
    }
}

/// It offers an action that does something: taking the focus and coming into
/// view do not.
pub(super) fn can_be_operated(node: &AccessSnapshotNode) -> bool {
    let actions = &node.node.actions;
    let does_nothing = [AccessActionKind::Focus, AccessActionKind::ScrollIntoView];
    actions.iter().any(|a| !does_nothing.contains(a))
}

/// `node`, standing for `source`, as matching sees it.
fn candidate<'a>(node: &'a AccessSnapshotNode, source: &'a Source) -> Candidate<'a> {
    let (what, id) = match source {
        Source::Widget { identity, id, .. } => (What::Widget(*identity), id.as_deref()),
        Source::Virtual { key, .. } => (What::Part(*key), None),
        // Only the root, which is nobody's child.
        Source::Window => (What::Part(0), None),
    };
    Candidate {
        what,
        role: node.node.role,
        id,
        name: node.node.name.as_deref(),
    }
}
