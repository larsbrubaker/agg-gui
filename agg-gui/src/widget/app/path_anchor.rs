//! Identity anchors that keep [`App`]'s stored widget paths pointing at the
//! same widgets when a parent reorders its children.
//!
//! `App` addresses the focused, hovered, pointer-captured and
//! gesture-captured widgets (and the enter/leave hover chain) by child-index path (`Vec<usize>`). A path alone
//! goes stale the moment a parent reorders its children — a tab strip moving
//! the dragged tab past a neighbour, a list re-sorting — and the rest of the
//! drag (moves *and* the release) would land on whichever widget now sits at
//! the old index. So every time one of those paths is assigned, this module
//! also records an *anchor*: the identity of each widget along the path. Before
//! the paths are used again ([`App::resolve_tracked_paths`], run after every
//! layout pass and at the start of each input entry point) each path is
//! re-resolved against its anchor, following its widgets to their new indices.
//!
//! `widget_id.rs` says what a widget's identity is and how a widget that moved
//! is told from one built since at its address. No widget opts in: any reorder
//! of an existing child (swap, remove + insert, rebuild of the `Vec` from the
//! same boxes) is followed. So is a page a `TabView` puts away in its attic
//! (`widgets/tab_view/attic.rs`), there and back: it is still in the tree, and
//! hears how the focus, the hover and a press ended, as any widget that is
//! hidden does. The attic notes the pages as the view
//! moves them, so one filled anew before that is followed as well. Nowhere else is a widget looked for, not in an app's own
//! hidden container either: what a rebuild put there may have the address of
//! a dropped widget.
//!
//! A widget that was dropped has no new index: when its path now indexes past
//! the tree, a hover path is dropped (hover falls back to what the pointer is
//! over), and a capture path is cut back to the deepest widget along it that
//! is still the one anchored there (a list rebuilt with fewer tiles mid-drag
//! keeps the capture on the list), so the rest of the press reaches a widget
//! that saw it start; only when nothing below the root survives is the
//! capture dropped. When another widget now sits at its indices, the path
//! names that widget. The current index is checked first, so a path whose
//! widgets did not move resolves in O(depth) without searching.
//!
//! Each anchor also follows what is in its widgets: a row whose contents are
//! made anew is still recognized by them when it moves later.
//!
//! Focus is then checked against the widget that was told it has focus
//! (`focus_change.rs`): a replacement at the focused place is told, and
//! focus clears when nothing focusable stands there.
//!
//! [`WidgetAnchor`] exposes the same anchoring for code outside `App` (GUI
//! automation's widget handles).
//!
//! `maybe_bring_to_front` (in `app.rs`) still shifts the paths itself when it
//! raises a window; the anchors stay valid across that because identities do
//! not change.

use super::widget_id::Anchored;
use crate::widget::{App, Widget};
use crate::widgets::tab_view::{is_attic, was_moved_by_view};

/// The identity of each widget along one stored path (one entry per path
/// element). Empty when the slot holds no path.
pub(super) type Anchor = Vec<Anchored>;

/// Anchors for the index paths [`App`] keeps between events.
#[derive(Default)]
pub(super) struct TrackedAnchors {
    focus: Anchor,
    hovered: Anchor,
    captured: Anchor,
    gesture_captured: Anchor,
    /// The hovered chain the last enter/leave notification described (see
    /// `hover_chain.rs`); differs from `hovered` while pointer capture holds.
    pub(super) hover_chain: Anchor,
}

/// Record the identity of every widget along `path`. Stops at the first index
/// that does not exist (the anchor then covers the valid prefix).
pub(super) fn anchor_of(root: &dyn Widget, path: Option<&[usize]>) -> Anchor {
    let mut anchor = Vec::new();
    let Some(path) = path else {
        return anchor;
    };
    let mut node = root;
    for &idx in path {
        let Some(child) = node.children().get(idx) else {
            break;
        };
        node = child.as_ref();
        anchor.push(Anchored::of(node));
    }
    anchor
}

/// Re-point `path` at the widgets recorded in `anchor`, level by level. At
/// each level the current index is kept when it still holds the anchored
/// widget; otherwise the parent's children are searched for it. A page its
/// `TabView` put away in its attic, or took out of there, is followed too, and
/// the attic joins or leaves `path` and `anchor`. The entries of the widgets
/// found are brought up to date with what is in them.
/// Resolution stops (leaving the rest of the path untouched) at a level whose
/// widget is gone.
pub(super) fn resolve(root: &dyn Widget, path: &mut Vec<usize>, anchor: &mut Anchor) {
    // The widgets above the level being resolved, root first.
    let mut above = vec![root];
    loop {
        let depth = above.len() - 1;
        let (Some(&index), Some((want, below))) = (
            path.get(depth),
            anchor.get(depth..).and_then(<[_]>::split_first),
        ) else {
            return;
        };
        let moved_into = |children: &[Box<dyn Widget>]| {
            let mut children = children.iter();
            children.position(|c| want.moved_as(c.as_ref(), below))
        };
        // As it stood in its place when the view moved it, whatever is in it now.
        let by_view = |attic: &dyn Widget, children: &[Box<dyn Widget>]| {
            let mut children = children.iter();
            children.position(|c| was_moved_by_view(attic, want, c.as_ref()))
        };
        let node = above[depth];
        let children = node.children();
        let in_place = children
            .get(index)
            .is_some_and(|c| want.stands_as(c.as_ref()));
        if let Some(found) = in_place.then_some(index).or_else(|| moved_into(children)) {
            path[depth] = found;
            anchor[depth] = Anchored::of(children[found].as_ref());
            above.push(children[found].as_ref());
            continue;
        }
        let put_away = children.iter().enumerate().find_map(|(at, child)| {
            let found = is_attic(child.as_ref()).then(|| {
                moved_into(child.children()).or_else(|| by_view(child.as_ref(), child.children()))
            })??;
            Some((at, found))
        });
        if let Some((at, found)) = put_away {
            // The page itself comes next, now in its place.
            path.splice(depth..=depth, [at, found]);
            anchor.insert(depth, Anchored::of(children[at].as_ref()));
            above.push(children[at].as_ref());
            continue;
        }
        // Not where it was put away: its parent may have it back.
        let back = match depth.checked_sub(1) {
            Some(parent) if is_attic(node) => {
                let siblings = above[parent].children();
                moved_into(siblings).or_else(|| by_view(node, siblings))
            }
            _ => None,
        };
        let Some(found) = back else {
            return;
        };
        path.splice(depth - 1..=depth, [found]);
        anchor.remove(depth - 1);
        above.pop();
    }
}

/// The longest prefix of `path` whose widgets are still the ones `anchor`
/// recorded, or `None` when not even the first level survives (only the root
/// would be left).
fn surviving_ancestor(
    root: &dyn Widget,
    path: Option<&[usize]>,
    anchor: &[Anchored],
) -> Option<Vec<usize>> {
    let path = path?;
    let now = anchor_of(root, Some(path));
    let kept = now
        .iter()
        .zip(anchor)
        .take_while(|(now, then)| now == then)
        .count();
    (kept > 0).then(|| path[..kept].to_vec())
}

impl App {
    /// Follow every stored path (focus, hover, pointer capture, gesture
    /// capture, the enter/leave hover chain) to where its widgets now sit, after any reordering of
    /// children since the path was recorded.
    ///
    /// A hover path that no longer names a widget at all (its widget, or an
    /// ancestor, was removed from the tree) is dropped: using it would
    /// address a widget that does not exist. A capture path in that state
    /// moves to its deepest surviving ancestor (see
    /// [`drop_stale_paths`](Self::drop_stale_paths)). Focus is kept on the
    /// widget told it has focus, or handed to its replacement, or cleared
    /// (see [`follow_focused_widget`](Self::follow_focused_widget)). The
    /// hover chain is left alone: its enter/leave diff already skips widgets
    /// that left the tree (see `hover_chain.rs`).
    pub(super) fn resolve_tracked_paths(&mut self) {
        let root = self.root.as_ref();
        let anchors = &mut self.anchors;
        for (path, anchor) in [
            (&mut self.focus, &mut anchors.focus),
            (&mut self.hovered, &mut anchors.hovered),
            (&mut self.captured, &mut anchors.captured),
            (&mut self.gesture_captured, &mut anchors.gesture_captured),
            (&mut self.hover_chain, &mut anchors.hover_chain),
        ] {
            if let Some(path) = path {
                resolve(root, path, anchor);
            }
        }
        self.drop_stale_paths();
        self.follow_focused_widget();
    }

    /// Clear the stored hover path when it indexes past the tree, and move a
    /// pointer or gesture capture path in that state to its deepest
    /// surviving ancestor (see
    /// [`resolve_tracked_paths`](Self::resolve_tracked_paths)).
    ///
    /// A capture is kept rather than dropped because dropping it silently
    /// sends the remaining moves and the release to whatever is under the
    /// pointer: nothing that saw the press start would hear it end. The
    /// surviving ancestor (the list whose pressed tile was rebuilt away) is
    /// the widget that owns the gesture now; it gets the moves, the release
    /// and any later `MouseCaptureLost`, bubbling as usual. The root alone
    /// does not hold a capture: it is the whole window, not a widget that
    /// took part in the press, and capturing on it would only keep the
    /// widgets under the pointer from seeing moves until the release.
    fn drop_stale_paths(&mut self) {
        let root = self.root.as_ref();
        let stale = |p: &Option<Vec<usize>>| {
            p.as_deref()
                .is_some_and(|p| anchor_of(root, Some(p)).len() != p.len())
        };
        let hovered_stale = stale(&self.hovered);
        let captured = stale(&self.captured)
            .then(|| surviving_ancestor(root, self.captured.as_deref(), &self.anchors.captured));
        let gesture = stale(&self.gesture_captured).then(|| {
            surviving_ancestor(
                root,
                self.gesture_captured.as_deref(),
                &self.anchors.gesture_captured,
            )
        });
        if hovered_stale {
            self.store_hovered(None);
        }
        if let Some(path) = captured {
            self.store_captured(path);
        }
        if let Some(path) = gesture {
            self.store_gesture_captured(path);
        }
    }

    /// Whether the stored focus path still names the widgets it was anchored
    /// to (one without a `WidgetBase` that was rebuilt there at the same address
    /// passes). `focus_change.rs` uses it for focused widgets
    /// without a `WidgetBase`, and to re-anchor focus after an ancestor
    /// swap. Call after [`resolve_tracked_paths`](Self::resolve_tracked_paths).
    pub(super) fn focus_is_anchored(&self) -> bool {
        self.focus
            .as_deref()
            .is_some_and(|p| anchor_of(self.root.as_ref(), Some(p)) == self.anchors.focus)
    }

    /// The identity of the focused widget when focus was last stored.
    pub(super) fn anchors_focus_leaf(&self) -> Option<&Anchored> {
        self.anchors.focus.last()
    }

    /// Store the focus path and anchor it to the widgets it names now.
    pub(super) fn store_focus(&mut self, path: Option<Vec<usize>>) {
        self.anchors.focus = anchor_of(self.root.as_ref(), path.as_deref());
        self.focus = path;
    }

    /// Store the hover path and anchor it to the widgets it names now.
    pub(super) fn store_hovered(&mut self, path: Option<Vec<usize>>) {
        self.anchors.hovered = anchor_of(self.root.as_ref(), path.as_deref());
        self.hovered = path;
    }

    /// Store the pointer-capture path and anchor it to the widgets it names
    /// now.
    pub(super) fn store_captured(&mut self, path: Option<Vec<usize>>) {
        self.anchors.captured = anchor_of(self.root.as_ref(), path.as_deref());
        self.captured = path;
    }

    /// Store the gesture-capture path and anchor it to the widgets it names
    /// now.
    pub(super) fn store_gesture_captured(&mut self, path: Option<Vec<usize>>) {
        self.anchors.gesture_captured = anchor_of(self.root.as_ref(), path.as_deref());
        self.gesture_captured = path;
    }
}

/// A widget's place in a tree that follows the widget, not its indices: the
/// child-index path to it plus the identity of each widget along that path
/// (the same anchoring [`App`] uses for its focus, hover and capture paths).
///
/// GUI automation holds one per found widget (agg-gui-automation's
/// `WidgetHandle`) across frames: [`resolve`](Self::resolve) follows the
/// widget when a parent reorders its children, and reports it gone once it
/// (or any ancestor) has left the tree. Only a widget without a
/// [`WidgetBase`](crate::WidgetBase) can read as still present once dropped,
/// when another was built in its place that got its address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WidgetAnchor {
    path: Vec<usize>,
    identities: Vec<Anchored>,
}

impl WidgetAnchor {
    /// Anchor the widget at `path` under `root` (an empty path is `root`
    /// itself). `None` when the path does not name a widget.
    pub fn new(root: &dyn Widget, path: &[usize]) -> Option<Self> {
        let identities = anchor_of(root, Some(path));
        (identities.len() == path.len()).then(|| Self {
            path: path.to_vec(),
            identities,
        })
    }

    /// The path recorded when the anchor was made (or last re-anchored).
    pub fn path(&self) -> &[usize] {
        &self.path
    }

    /// The widget's current path under `root`, following any reordering of
    /// its ancestors' children, and a `TabView`'s page that is not on show;
    /// `None` when it or an ancestor is gone.
    pub fn resolve(&self, root: &dyn Widget) -> Option<Vec<usize>> {
        self.follow(root).map(|now| now.path)
    }

    /// [`resolve`](Self::resolve), also storing the resolved path so the next
    /// resolve starts from it.
    pub fn refresh(&mut self, root: &dyn Widget) -> Option<&[usize]> {
        *self = self.follow(root)?;
        Some(&self.path)
    }

    /// The anchor as it is now, `None` when the widget is gone.
    fn follow(&self, root: &dyn Widget) -> Option<Self> {
        let mut now = self.clone();
        resolve(root, &mut now.path, &mut now.identities);
        (anchor_of(root, Some(&now.path)) == now.identities).then_some(now)
    }
}
