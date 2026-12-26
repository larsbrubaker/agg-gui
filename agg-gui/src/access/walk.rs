//! The walk from an [`App`]'s widgets to the nodes reported for them.
//!
//! The root is always the window. Under it, in child order (the reading
//! order; painting's order puts raised siblings last):
//! - a widget that does not describe itself is transparent: what is reported
//!   below it hangs from the nearest reported ancestor. One that takes the
//!   focus is reported all the same, as [`AccessRole::Unknown`], so the focus
//!   always lands on a node. That node carries no text but its app-given name
//!   or tip, because the widget may be a password field;
//! - what is not painted is not reported: hidden subtrees, those under a
//!   widget that `suppresses_paint`, and the children of a widget that clips
//!   them all away (a collapsed container), except those painted over
//!   everything (`defer_paint_to_overlay`), which no clip holds. What is only
//!   scrolled out of view stays, with its unclipped bounds, so a screen reader
//!   can reach it;
//! - while a modal is active, only the deepest widget on the way to it that
//!   describes itself as modal is reported: a combo box open in a dialog
//!   leaves the dialog, and nothing behind it.
//!
//! The focus is the app's, on the widget's active part where it names one.
//! What has the focus inside a widget that folds its children is told as that
//! widget; and one that takes no focus itself can be focused if a widget folded
//! into it can, which then gets it (`App::run_access_action`). A
//! popup takes the keys while the app's focus stays elsewhere, though: a menu
//! bar leaves it on the field being edited. So the active part of the widget
//! `active_modal_path` leads to goes first. `App::run_access_action` moves such
//! a popup's highlight, not the app's focus.
//!
//! `ColorPicker` clips its children away and paints them itself, so its buttons
//! are not reached here: describing it means reporting them as virtual
//! children.
//!
//! Places come from `widget/paint_geometry.rs`, so they agree with painting.

use super::node::{AccessActionKind, AccessNode, AccessNodeId, AccessRole};
use super::stamp::Identity;
use super::text::AccessText;
use super::tree::AccessSnapshotNode;
use crate::geometry::Rect;
use crate::widget::active_modal_path;
use crate::widget::first_focusable_below;
use crate::widget::paint_geometry::{
    children_transform, entered, offset_child, root_transform, screen_aabb,
};
use crate::{App, TransAffine, Widget};

/// One reported node and what it stands for.
pub(super) struct Reported {
    /// The node, its ids unset until [`AccessTree`](super::AccessTree) numbers
    /// the walk's result.
    pub node: AccessSnapshotNode,
    /// Its children's places in [`Walked::nodes`].
    pub children: Vec<usize>,
    pub source: Source,
    pub text: Option<PlacedText>,
}

/// The text a widget told of, not yet made into runs.
pub(super) struct PlacedText {
    pub text: AccessText,
    /// From the widget's space to the root's.
    pub to_screen: TransAffine,
}

/// What a node stands for, by which the next walk's nodes are matched to it.
pub(super) enum Source {
    Window,
    Widget {
        path: Vec<usize>,
        identity: Identity,
        /// `Widget::id()`, never empty.
        id: Option<String>,
    },
    /// Part `key` of the widget at `path`.
    Virtual {
        path: Vec<usize>,
        key: u64,
    },
}

/// The result of a walk: the nodes, parents before children, the window
/// first.
pub(super) struct Walked {
    pub nodes: Vec<Reported>,
    /// The place of the focused node in `nodes`.
    pub focus: usize,
}

/// An id not given yet.
const UNSET: AccessNodeId = AccessNodeId(0);

/// Walk `app`'s tree.
pub(super) fn walk(app: &App, window_title: &str) -> Walked {
    let mut window = AccessNode::new(AccessRole::Window);
    window.name = clean(window_title);
    let mut walker = Walker {
        app,
        path: Vec::new(),
        modal: active_modal_path(app.root()),
        popup_focus: None,
        out: Walked {
            nodes: vec![Reported {
                node: AccessSnapshotNode {
                    id: UNSET,
                    node: window,
                    children: Vec::new(),
                    item_count: None,
                    focusable: false,
                    bounds: app.access_window_bounds(),
                    text: None,
                },
                children: Vec::new(),
                source: Source::Window,
                text: None,
            }],
            focus: 0,
        },
    };
    let root = app.root();
    let mut start = walker.modal.clone().unwrap_or_default();
    start.truncate(deepest_modal(root, &start));
    walker.from(start);
    let mut out = walker.out;
    out.focus = walker.popup_focus.unwrap_or(out.focus);
    count_items(&mut out.nodes);
    out
}

/// Tell each node how many items it holds, going by what its children say:
/// platforms ask the container.
fn count_items(nodes: &mut [Reported]) {
    for place in 0..nodes.len() {
        let children = &nodes[place].children;
        let mut counts = children
            .iter()
            .filter_map(|&at| nodes[at].node.node.position)
            .map(|position| position.count);
        let first = counts.next();
        nodes[place].node.item_count = first.filter(|first| counts.all(|c| c == *first));
    }
}

/// How far down `path` the deepest widget is that describes itself as modal;
/// 0, the root, when none does.
fn deepest_modal(root: &dyn Widget, path: &[usize]) -> usize {
    let mut widget = root;
    let mut deepest = 0;
    for (depth, &index) in path.iter().enumerate() {
        let Some(child) = widget.children().get(index) else {
            break;
        };
        widget = child.as_ref();
        if widget.access_node().is_some_and(|node| node.modal) {
            deepest = depth + 1;
        }
    }
    deepest
}

/// What the ancestors of a widget make of it.
#[derive(Clone, Copy)]
struct Scope<'f> {
    /// The place of the nearest reported ancestor.
    parent: usize,
    /// An ancestor blocks all use of what is below it.
    blocked: bool,
    /// An ancestor clips everything below it away.
    clipped_away: bool,
    /// The rest of the focus path from this widget on; `None` off it.
    focus: Option<&'f [usize]>,
}

struct Walker<'a> {
    app: &'a App,
    /// The path of the widget being visited.
    path: Vec<usize>,
    /// The path of the active modal.
    modal: Option<Vec<usize>>,
    /// The place of the active part of the active modal, once reported.
    popup_focus: Option<usize>,
    out: Walked,
}

impl Walker<'_> {
    /// Report the subtree at `start`, coming down to it from the root for its
    /// place and for what its ancestors make of it.
    fn from(&mut self, start: Vec<usize>) {
        let mut widget = self.app.root();
        let mut on_entry = root_transform(widget);
        let mut blocked = false;
        for &index in &start {
            if widget.suppresses_paint() {
                return;
            }
            blocked |= widget.blocks_child_interaction();
            let children_to_screen = children_transform(widget, &on_entry);
            let Some(child) = widget.children().get(index) else {
                return;
            };
            widget = child.as_ref();
            on_entry = offset_child(widget, &children_to_screen);
        }
        let focus = self
            .app
            .focused_path()
            .and_then(|focus| focus.strip_prefix(start.as_slice()));
        self.path = start;
        let scope = Scope {
            parent: 0,
            blocked,
            clipped_away: false,
            focus,
        };
        self.visit(widget, on_entry, scope);
    }

    fn visit(&mut self, widget: &dyn Widget, on_entry: TransAffine, mut scope: Scope<'_>) {
        if !is_painted(widget) {
            return;
        }
        scope.clipped_away &= !widget.defer_paint_to_overlay();
        if !scope.clipped_away {
            if let Some(node) = describe(widget) {
                let folded = node.children_folded;
                scope.parent = self.report(widget, node, &on_entry, scope);
                if folded {
                    return;
                }
            }
        }
        scope.blocked |= widget.blocks_child_interaction();
        scope.clipped_away |= clips_children_away(widget);
        let focus = scope.focus.and_then(|rest| rest.split_first());
        let children_to_screen = children_transform(widget, &on_entry);
        for (index, child) in widget.children().iter().enumerate() {
            let child = child.as_ref();
            scope.focus = focus.and_then(|(&at, rest)| (at == index).then_some(rest));
            self.path.push(index);
            self.visit(child, offset_child(child, &children_to_screen), scope);
            self.path.pop();
        }
    }

    /// Add `widget`'s node and its virtual children; returns its place.
    fn report(
        &mut self,
        widget: &dyn Widget,
        mut node: AccessNode,
        on_entry: &TransAffine,
        scope: Scope<'_>,
    ) -> usize {
        let to_screen = entered(widget, on_entry);
        let b = widget.bounds();
        node.disabled |= scope.blocked || !widget.is_enabled();
        // As `App` collects the widgets Tab reaches.
        let stand_in = node.children_folded && !widget.is_focusable();
        let focusable = !node.disabled
            && !widget.blocks_child_interaction()
            && (widget.is_focusable() || stand_in && first_focusable_below(widget).is_some());
        node.actions.retain(|a| *a != AccessActionKind::Focus);
        if focusable {
            node.actions.push(AccessActionKind::Focus);
        }
        let parts = Parts {
            to_screen,
            disabled: node.disabled,
            focusable,
            active: node.active_child,
            has_focus: scope.focus.is_some_and(|rest| rest.is_empty() || stand_in),
            in_popup: node.active_child.is_some()
                && self.modal.as_deref() == Some(self.path.as_slice()),
        };
        let source = Source::Widget {
            path: self.path.clone(),
            identity: Identity::of(widget),
            id: widget.id().filter(|id| !id.is_empty()).map(str::to_owned),
        };
        let bounds = Rect::new(0.0, 0.0, b.width, b.height);
        let virtual_children = std::mem::take(&mut node.virtual_children);
        let place = self.push(scope.parent, node, &to_screen, bounds, focusable, source);
        if scope.focus.is_some() {
            self.out.focus = place;
        }
        self.report_parts(place, virtual_children, &parts);
        place
    }

    /// Add the parts a widget draws itself under the node at `parent`.
    fn report_parts(
        &mut self,
        parent: usize,
        children: Vec<super::AccessVirtualChild>,
        parts: &Parts,
    ) {
        for child in children {
            let mut node = child.node;
            node.name = node.name.as_deref().and_then(clean);
            if node.role == AccessRole::Label && node.name.is_none() {
                continue;
            }
            node.disabled |= parts.disabled;
            let is_active = parts.active == Some(child.key);
            let focusable = (parts.focusable || parts.in_popup)
                && !node.disabled
                && (is_active || node.actions.contains(&AccessActionKind::Focus));
            node.actions.retain(|a| *a != AccessActionKind::Focus);
            if focusable {
                node.actions.push(AccessActionKind::Focus);
            }
            let below = std::mem::take(&mut node.virtual_children);
            let source = Source::Virtual {
                path: self.path.clone(),
                key: child.key,
            };
            let place = self.push(
                parent,
                node,
                &parts.to_screen,
                child.bounds,
                focusable,
                source,
            );
            if is_active && parts.has_focus {
                self.out.focus = place;
            }
            if is_active && parts.in_popup {
                self.popup_focus = Some(place);
            }
            self.report_parts(place, below, parts);
        }
    }

    /// Add one node under the node at `parent`, clearing what only steers the
    /// walk, and what a disabled node can't do; returns its place.
    fn push(
        &mut self,
        parent: usize,
        mut node: AccessNode,
        to_screen: &TransAffine,
        local: Rect,
        focusable: bool,
        source: Source,
    ) -> usize {
        let local = node.bounds.take().unwrap_or(local);
        node.description = node.description.as_deref().and_then(clean);
        node.value = node.value.as_deref().and_then(clean);
        node.placeholder = node.placeholder.as_deref().and_then(clean);
        let text = node.text.take();
        // The text is the value, and a password's is nobody's.
        if text.is_some() || node.role == AccessRole::PasswordInput {
            node.value = None;
        }
        if node.read_only || !text.as_ref().is_some_and(|text| !text.partial) {
            node.actions.retain(|a| *a != AccessActionKind::SetText);
        }
        node.children_folded = false;
        node.name_from_descendants = false;
        node.active_child = None;
        if node.disabled {
            node.actions.clear();
        }
        let place = self.out.nodes.len();
        self.out.nodes.push(Reported {
            node: AccessSnapshotNode {
                id: UNSET,
                node,
                children: Vec::new(),
                item_count: None,
                focusable,
                bounds: self.app.access_window_rect(screen_aabb(to_screen, local)),
                text: None,
            },
            children: Vec::new(),
            source,
            text: text.map(|text| PlacedText {
                text,
                to_screen: *to_screen,
            }),
        });
        self.out.nodes[parent].children.push(place);
        place
    }
}

/// What a widget's virtual children take from it.
struct Parts {
    to_screen: TransAffine,
    disabled: bool,
    focusable: bool,
    active: Option<u64>,
    /// The widget has the focus, or one folded into it for which it stands.
    has_focus: bool,
    /// The widget is the active modal and names an active part.
    in_popup: bool,
}

fn is_painted(widget: &dyn Widget) -> bool {
    widget.is_visible() && !widget.suppresses_paint()
}

/// `widget` clips its children to nothing, as a collapsed container does.
fn clips_children_away(widget: &dyn Widget) -> bool {
    let b = widget.bounds();
    let (_, _, w, h) = widget
        .clip_children_rect()
        .unwrap_or((0.0, 0.0, b.width, b.height));
    w <= 0.0 || h <= 0.0
}

/// The node reported for `widget`, its name settled; `None` when it is
/// transparent. A menu asks it too, for the widgets its rows host.
pub(crate) fn describe(widget: &dyn Widget) -> Option<AccessNode> {
    let mut node = match widget.access_node() {
        Some(node) => node,
        None if widget.is_focusable() => AccessNode::new(AccessRole::Unknown),
        None => {
            app_name(widget)?;
            AccessNode::new(AccessRole::Group)
        }
    };
    node.name = name_of(widget, &node);
    (node.role != AccessRole::Label || node.name.is_some()).then_some(node)
}

/// The name the app gave `widget`.
fn app_name(widget: &dyn Widget) -> Option<String> {
    widget.widget_base()?.access_name.as_deref().and_then(clean)
}

/// What `widget`, describing itself as `node`, is called: the app's name for
/// it, its own, the labels below it if it asks for them, its fixed tip
/// (`tooltip_text` can answer for what is under the pointer: a tree view's
/// row).
fn name_of(widget: &dyn Widget, node: &AccessNode) -> Option<String> {
    app_name(widget)
        .or_else(|| node.name.as_deref().and_then(clean))
        .or_else(|| {
            let mut labels = Vec::new();
            if node.name_from_descendants {
                gather_labels(widget, false, &mut labels);
            }
            (!labels.is_empty()).then(|| labels.join(" "))
        })
        .or_else(|| widget.widget_base()?.tooltip.as_deref().and_then(clean))
}

/// Add the names of the painted labels below `widget`, in reading order.
fn gather_labels(widget: &dyn Widget, clipped_away: bool, out: &mut Vec<String>) {
    let clipped_away = clipped_away || clips_children_away(widget);
    for child in widget.children() {
        let child = child.as_ref();
        if !is_painted(child) {
            continue;
        }
        let clipped_away = clipped_away && !child.defer_paint_to_overlay();
        let label = child
            .access_node()
            .filter(|node| !clipped_away && node.role == AccessRole::Label);
        match label {
            Some(node) => out.extend(name_of(child, &node)),
            None => gather_labels(child, clipped_away, out),
        }
    }
}

/// `text` as it is read out: without the private-use characters icon fonts
/// draw their icons with (a screen reader says nonsense for them, or nothing)
/// and trimmed; `None` when nothing is left.
pub(crate) fn clean(text: &str) -> Option<String> {
    let is_icon = |c: char| matches!(c, '\u{E000}'..='\u{F8FF}' | '\u{F0000}'..='\u{FFFFD}' | '\u{100000}'..='\u{10FFFD}');
    let kept: String = text.chars().filter(|c| !is_icon(*c)).collect();
    let kept = kept.trim();
    (!kept.is_empty()).then(|| kept.to_owned())
}
