//! agg-gui's accessibility vocabulary ([`agg_gui::access`]) as AccessKit's, and
//! AccessKit's requests as agg-gui's actions. Values only, no state.
//!
//! agg-gui's enums can grow; what this module does not know yet is reported as
//! an unknown control, or as an action left out.
//!
//! Not all of it arrives. AccessKit's adapters pass on, of what is mapped here:
//! - `expanded`, the popup kind and `Expand`/`Collapse`: Windows only. So what
//!   opens must also take a `Click`, which macOS and Linux ask for;
//! - position and count: Windows and Linux; level: Windows only;
//! - the shortcut: none of them, so it is also put after the description, which
//!   all of them pass on;
//! - `selected`: all of them, for list and tree items and for tabs (macOS has a
//!   tab as a radio button that is on or off). Windows clicks such an item only
//!   while it is not selected, and a radio button or menu item only while it is
//!   off. For a table's rows Linux only; on Windows such a row could not
//!   even be clicked, so it is left out there;
//! - row and column indexes and the row count: none of them. Rows and cells are
//!   also given as items with a place, which Windows and Linux pass on;
//! - a text, by its runs: all of them, with its selection and the requests to
//!   select. A field of one line also has them as its value; one of many lines
//!   has no value at all, so Windows offers no way to set its text, while macOS
//!   and Linux do. No adapter asks whether `SetValue` is offered before it sends
//!   a text: that a field can't be edited they know from `read_only`, and the
//!   rest agg-gui refuses;
//! - the placeholder: all of them, while the text is empty: as the placeholder
//!   on macOS and Linux, as the help text on Windows;
//! - `live`: all of them, as an announcement of the name, or of a label's text,
//!   when the node appears and when that changes. macOS and Windows also when
//!   it becomes live, Linux not;
//! - a password: AccessKit masks one itself, but only when its characters
//!   differ, so agg-gui's bullets go through as they are.
//!
//! AccessKit has one `SetValue` for numbers and texts, and Windows sets a slider
//! by a string too (its Value pattern). So a string is agg-gui's `SetText` for a
//! node that has a text, and for any other its `SetValue`, if it is a number. A
//! number is always `SetValue`, never made a text.
//!
//! A table is a `Table`, not a `Grid`, though its rows can be selected.
//! AccessKit counts a `Row` as no item of a grid, so a `Grid` would tell macOS
//! that it has no rows, and all platforms that nothing in it is selected. Its
//! cells are `Cell`s, not `GridCell`s: those claim on Windows that each can be
//! selected.

use accesskit::{
    Action, ActionData, ActionRequest, HasPopup, Live, Node, NodeId, Orientation, Rect, Role,
    TextDirection, TextPosition, TextSelection, Toggled, TreeId, TreeInfo, TreeUpdate,
};
use agg_gui::access::{
    AccessAction, AccessActionKind, AccessNode, AccessNodeId, AccessPopup, AccessRole,
    AccessSnapshotNode, AccessTextPosition, AccessTextRun, AccessToggled, AccessUpdate,
};

/// `update` for the platform. `whole` says it holds every node, for a client
/// that has none.
pub(super) fn tree_update(update: &AccessUpdate, whole: bool) -> TreeUpdate {
    let nodes = update.nodes.iter();
    let nodes = nodes.map(|node| (node_id(node.id), placed_node(node)));
    let runs = update.runs.iter();
    let runs = runs.map(|run| (node_id(run.id), run_node(run)));
    TreeUpdate {
        nodes: nodes.chain(runs).collect(),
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
    // AccessKit finds a text's runs among the children of its node.
    let runs = snapshot.text.iter().flat_map(|text| text.runs.iter());
    let children = runs.chain(&snapshot.children);
    node.set_children(children.map(|&id| node_id(id)).collect::<Vec<_>>());
    if let Some((anchor, caret)) = snapshot.text.as_ref().and_then(|text| text.selection) {
        node.set_text_selection(TextSelection {
            anchor: text_position(anchor),
            focus: text_position(caret),
        });
    }
    // AccessKit's items give their place, and their container how many there
    // are: its adapters look for the count above the item, not on it.
    if let Some(count) = snapshot.item_count {
        node.set_size_of_set(count);
        if snapshot.node.role == AccessRole::Table {
            node.set_row_count(count);
        }
    }
    set_bounds(&mut node, snapshot.bounds);
    node
}

fn set_bounds(node: &mut Node, b: agg_gui::Rect) {
    if [b.x, b.y, b.width, b.height].iter().all(|v| v.is_finite()) {
        node.set_bounds(Rect {
            x0: b.x,
            y0: b.y,
            x1: b.x + b.width,
            y1: b.y + b.height,
        });
    }
}

/// A piece of a line of text. agg-gui lays all text out from left to right.
fn run_node(run: &AccessTextRun) -> Node {
    let mut node = Node::new(Role::TextRun);
    let text = &run.text;
    node.set_value(text.value.as_str());
    node.set_character_lengths(text.character_lengths.as_slice());
    node.set_character_positions(text.character_positions.as_slice());
    node.set_character_widths(text.character_widths.as_slice());
    node.set_word_starts(text.word_starts.as_slice());
    node.set_text_direction(TextDirection::LeftToRight);
    if let Some(previous) = run.previous_on_line {
        node.set_previous_on_line(node_id(previous));
    }
    if let Some(next) = run.next_on_line {
        node.set_next_on_line(node_id(next));
    }
    set_bounds(&mut node, run.bounds);
    node
}

fn text_position(position: AccessTextPosition) -> TextPosition {
    TextPosition {
        node: node_id(position.run),
        character_index: position.character,
    }
}

/// What a node says of itself.
pub(super) fn described_node(from: &AccessNode) -> Node {
    described_for(from, cfg!(windows))
}

/// [`described_node`] for Windows, or for the others.
pub(super) fn described_for(from: &AccessNode, windows: bool) -> Node {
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
    if let Some(placeholder) = &from.placeholder {
        node.set_placeholder(placeholder.as_str());
    }
    match (&from.description, &from.shortcut) {
        (Some(description), Some(shortcut)) => {
            node.set_description(format!("{description} ({shortcut})"));
        }
        (Some(only), None) | (None, Some(only)) => node.set_description(only.as_str()),
        (None, None) => {}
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
    if let Some(expanded) = from.expanded {
        node.set_expanded(expanded);
    }
    // AccessKit's Windows adapter does not say it of a row, but takes what says
    // it for something selected, not clicked, and offers neither.
    let selected = from.selected;
    if let Some(selected) = selected.filter(|_| !windows || from.role != AccessRole::Row) {
        node.set_selected(selected);
    }
    if let Some(popup) = from.popup.and_then(popup_kind) {
        node.set_has_popup(popup);
    }
    if let Some(shortcut) = &from.shortcut {
        node.set_keyboard_shortcut(shortcut.as_str());
    }
    if let Some(position) = from.position {
        node.set_position_in_set(position.index);
        match from.role {
            AccessRole::Row => node.set_row_index(position.index),
            AccessRole::Cell | AccessRole::ColumnHeader => node.set_column_index(position.index),
            _ => {}
        }
    }
    // AccessKit counts levels from 0.
    if let Some(level) = from.level.and_then(|level| level.checked_sub(1)) {
        node.set_level(level);
    }
    if from.disabled {
        node.set_disabled();
    }
    if from.read_only {
        node.set_read_only();
    }
    if from.modal {
        node.set_modal();
    }
    if from.vertical {
        node.set_orientation(Orientation::Vertical);
    } else if from.role == AccessRole::Slider {
        node.set_orientation(Orientation::Horizontal);
    }
    // Said either way: a node that does not say is as live as its parent.
    node.set_live(match from.live {
        true => Live::Polite,
        false => Live::Off,
    });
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
        AccessRole::MenuBar => Role::MenuBar,
        AccessRole::Menu => Role::Menu,
        AccessRole::MenuItem => Role::MenuItem,
        AccessRole::MenuItemCheckBox => Role::MenuItemCheckBox,
        AccessRole::MenuItemRadio => Role::MenuItemRadio,
        AccessRole::ComboBox => Role::ComboBox,
        AccessRole::ListBox => Role::ListBox,
        AccessRole::ListBoxOption => Role::ListBoxOption,
        AccessRole::List => Role::List,
        AccessRole::ListItem => Role::ListItem,
        AccessRole::Tree => Role::Tree,
        AccessRole::TreeItem => Role::TreeItem,
        AccessRole::TabList => Role::TabList,
        AccessRole::Tab => Role::Tab,
        AccessRole::TextInput => Role::TextInput,
        AccessRole::MultilineTextInput => Role::MultilineTextInput,
        AccessRole::PasswordInput => Role::PasswordInput,
        AccessRole::SpinButton => Role::SpinButton,
        AccessRole::Table => Role::Table,
        AccessRole::Row => Role::Row,
        AccessRole::Cell => Role::Cell,
        AccessRole::ColumnHeader => Role::ColumnHeader,
        // Not `GenericContainer`, which AccessKit hides from clients: an
        // unknown control takes the keyboard, so they must find it.
        _ => Role::Unknown,
    }
}

fn popup_kind(popup: AccessPopup) -> Option<HasPopup> {
    Some(match popup {
        AccessPopup::Menu => HasPopup::Menu,
        AccessPopup::ListBox => HasPopup::Listbox,
        _ => return None,
    })
}

fn offered_action(kind: AccessActionKind) -> Option<Action> {
    Some(match kind {
        AccessActionKind::Click => Action::Click,
        AccessActionKind::Focus => Action::Focus,
        AccessActionKind::Increment => Action::Increment,
        AccessActionKind::Decrement => Action::Decrement,
        AccessActionKind::SetValue | AccessActionKind::SetText => Action::SetValue,
        AccessActionKind::SetTextSelection => Action::SetTextSelection,
        AccessActionKind::Expand => Action::Expand,
        AccessActionKind::Collapse => Action::Collapse,
        AccessActionKind::ScrollIntoView => Action::ScrollIntoView,
        _ => return None,
    })
}

/// What a client asks for.
#[derive(Debug, PartialEq)]
pub(super) enum Asked {
    Action(AccessAction),
    /// Select in the node's text, between places in the runs the client was
    /// told of.
    Selection {
        anchor: AccessTextPosition,
        caret: AccessTextPosition,
    },
}

/// What `request` asks of which node; `None` for a request agg-gui has no
/// action for, or one about another tree than the window's. `has_text` says
/// whether a node was told of with a text, which decides what a string means.
pub(super) fn asked_action(
    request: &ActionRequest,
    has_text: impl FnOnce(AccessNodeId) -> bool,
) -> Option<(AccessNodeId, Asked)> {
    if request.target_tree != TreeId::ROOT {
        return None;
    }
    let node = AccessNodeId::from_raw(request.target_node.0)?;
    let action = match request.action {
        Action::Click => AccessAction::Click,
        Action::Focus => AccessAction::Focus,
        Action::Increment => AccessAction::Increment,
        Action::Decrement => AccessAction::Decrement,
        Action::Expand => AccessAction::Expand,
        Action::Collapse => AccessAction::Collapse,
        // Where it should come to lie is only a hint.
        Action::ScrollIntoView => AccessAction::ScrollIntoView,
        Action::SetValue => match request.data.as_ref()? {
            ActionData::Value(text) if has_text(node) => AccessAction::SetText(text.to_string()),
            data => {
                let value = match data {
                    ActionData::NumericValue(value) => *value,
                    ActionData::Value(text) => text.trim().parse().ok()?,
                    _ => return None,
                };
                AccessAction::SetValue(Some(value).filter(|value| value.is_finite())?)
            }
        },
        Action::SetTextSelection => {
            let Some(ActionData::SetTextSelection(selection)) = &request.data else {
                return None;
            };
            let asked = Asked::Selection {
                anchor: asked_position(selection.anchor)?,
                caret: asked_position(selection.focus)?,
            };
            return Some((node, asked));
        }
        _ => return None,
    };
    Some((node, Asked::Action(action)))
}

fn asked_position(position: TextPosition) -> Option<AccessTextPosition> {
    Some(AccessTextPosition {
        run: AccessNodeId::from_raw(position.node.0)?,
        character: position.character_index,
    })
}
