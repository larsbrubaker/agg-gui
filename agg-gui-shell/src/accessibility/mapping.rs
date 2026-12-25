//! agg-gui's accessibility vocabulary ([`agg_gui::access`]) as AccessKit's, and
//! AccessKit's requests as agg-gui's actions. Values only, no state.
//!
//! agg-gui's enums can grow; what this module does not know yet is reported as
//! an unknown control, or as an action left out.

use accesskit::{
    Action, ActionData, ActionRequest, Node, NodeId, Orientation, Rect, Role, Toggled, TreeId,
    TreeInfo, TreeUpdate,
};
use agg_gui::access::{
    AccessAction, AccessActionKind, AccessNode, AccessNodeId, AccessRole, AccessSnapshotNode,
    AccessToggled, AccessUpdate,
};

/// `update` for the platform. `whole` says it holds every node, for a client
/// that has none.
pub(super) fn tree_update(update: &AccessUpdate, whole: bool) -> TreeUpdate {
    TreeUpdate {
        nodes: update
            .nodes
            .iter()
            .map(|node| (node_id(node.id), placed_node(node)))
            .collect(),
        tree: whole.then(|| TreeInfo {
            toolkit_name: Some("agg-gui".to_owned()),
            ..TreeInfo::new(node_id(update.root))
        }),
        tree_id: TreeId::ROOT,
        focus: node_id(update.focus),
    }
}

fn node_id(id: AccessNodeId) -> NodeId {
    NodeId(id.get())
}

/// A reported node with its place in the tree and on the window. Both sides
/// measure in physical pixels from the window's top-left corner, y down.
fn placed_node(snapshot: &AccessSnapshotNode) -> Node {
    let mut node = described_node(&snapshot.node);
    node.set_children(
        snapshot
            .children
            .iter()
            .map(|&id| node_id(id))
            .collect::<Vec<_>>(),
    );
    let b = snapshot.bounds;
    if [b.x, b.y, b.width, b.height].iter().all(|v| v.is_finite()) {
        node.set_bounds(Rect {
            x0: b.x,
            y0: b.y,
            x1: b.x + b.width,
            y1: b.y + b.height,
        });
    }
    node
}

/// What a node says of itself.
pub(super) fn described_node(from: &AccessNode) -> Node {
    let mut node = Node::new(role(from.role));
    // AccessKit reads the text of a label from its value; every other role is
    // called by its label.
    let (label, value) = match from.role {
        AccessRole::Label => (None, from.name.as_ref().or(from.value.as_ref())),
        _ => (from.name.as_ref(), from.value.as_ref()),
    };
    if let Some(label) = label {
        node.set_label(label.as_str());
    }
    if let Some(value) = value {
        node.set_value(value.as_str());
    }
    if let Some(description) = &from.description {
        node.set_description(description.as_str());
    }
    if let Some(range) = from.range {
        // A platform has no use for an infinite limit, and NaN is no number.
        let finite = |value: f64| value.is_finite().then_some(value);
        if let Some(value) = finite(range.value) {
            node.set_numeric_value(value);
        }
        if let Some(min) = finite(range.min) {
            node.set_min_numeric_value(min);
        }
        if let Some(max) = finite(range.max) {
            node.set_max_numeric_value(max);
        }
        if let Some(step) = range.step.and_then(finite) {
            node.set_numeric_value_step(step);
        }
    }
    // A button that is also toggled is AccessKit's toggle button.
    if let Some(toggled) = from.toggled {
        node.set_toggled(match toggled {
            AccessToggled::Off => Toggled::False,
            AccessToggled::On => Toggled::True,
            AccessToggled::Mixed => Toggled::Mixed,
        });
    }
    if from.disabled {
        node.set_disabled();
    }
    if from.modal {
        node.set_modal();
    }
    if from.vertical {
        node.set_orientation(Orientation::Vertical);
    } else if from.role == AccessRole::Slider {
        node.set_orientation(Orientation::Horizontal);
    }
    for action in from.actions.iter().filter_map(|&kind| offered_action(kind)) {
        node.add_action(action);
    }
    node
}

fn role(role: AccessRole) -> Role {
    match role {
        AccessRole::Window => Role::Window,
        AccessRole::Group => Role::Group,
        AccessRole::Dialog => Role::Dialog,
        AccessRole::Label => Role::Label,
        AccessRole::Button => Role::Button,
        AccessRole::CheckBox => Role::CheckBox,
        AccessRole::Switch => Role::Switch,
        AccessRole::RadioGroup => Role::RadioGroup,
        AccessRole::RadioButton => Role::RadioButton,
        AccessRole::Slider => Role::Slider,
        AccessRole::Link => Role::Link,
        AccessRole::ProgressBar => Role::ProgressIndicator,
        // Not `GenericContainer`, which AccessKit hides from clients: an
        // unknown control takes the keyboard, so they must find it.
        _ => Role::Unknown,
    }
}

fn offered_action(kind: AccessActionKind) -> Option<Action> {
    Some(match kind {
        AccessActionKind::Click => Action::Click,
        AccessActionKind::Focus => Action::Focus,
        AccessActionKind::Increment => Action::Increment,
        AccessActionKind::Decrement => Action::Decrement,
        AccessActionKind::SetValue => Action::SetValue,
        _ => return None,
    })
}

/// What `request` asks of which node; `None` for a request agg-gui has no
/// action for, or one about another tree than the window's.
pub(super) fn asked_action(request: &ActionRequest) -> Option<(AccessNodeId, AccessAction)> {
    if request.target_tree != TreeId::ROOT {
        return None;
    }
    let action = match request.action {
        Action::Click => AccessAction::Click,
        Action::Focus => AccessAction::Focus,
        Action::Increment => AccessAction::Increment,
        Action::Decrement => AccessAction::Decrement,
        Action::SetValue => AccessAction::SetValue(
            match request.data.as_ref()? {
                ActionData::NumericValue(value) => Some(*value),
                ActionData::Value(text) => text.trim().parse().ok(),
                _ => None,
            }
            .filter(|value: &f64| value.is_finite())?,
        ),
        _ => return None,
    };
    Some((AccessNodeId::from_raw(request.target_node.0)?, action))
}
